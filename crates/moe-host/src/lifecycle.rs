//! The Host's startup and its own ticks (card #509, ADR 0055): the saved sessions, the cuts and the pending queues come back, the
//! transcripts load and the launch probe runs; then the actor keeps the timers that the shell used to drive with `cx.spawn` +
//! `this.update` (the 1 s session tick, the 250 ms plugin tick with the settings refresh and the limits poll). The shell only hears
//! of them by `Change::Frame` / `Change::Done` and reads the snapshot.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use crate::edit::{Place, SessionEdit};
use crate::host::{Change, Host};
use crate::session::PendingMessage;
use crate::settings::Settings;

/// What the launch asks the system about each session, off the actor.
pub struct LaunchProbe {
    /// Keys whose agent still runs under its holder.
    pub alive: HashSet<String>,
    /// Git branch of the working directory, for the rows saved without one.
    pub branches: HashMap<String, String>,
}

/// Keys that get a token at launch: `(key, archived, holder_alive)`, excluding archived sessions and agents still running under a
/// holder started before tokens (they keep the by-key fallback). Sessions whose agent is not running get their token at launch, so a
/// bare key stops proving them (card #287). A session whose holder kept running across the upgrade still has the old `MOE_SESSION`
/// env and no `MOE_TOKEN`: it stays tokenless, and keeps its real role by key, until its next connect mints one and restarts the
/// holder with it.
pub fn startup_token_keys<'a>(rows: &[(&'a str, bool, bool)]) -> Vec<&'a str> {
    rows.iter().filter(|(_, archived, alive)| !archived && !alive).map(|(k, _, _)| *k).collect()
}

/// `(key, cwd, archived, needs_branch)` per session. Also mints the tokens of sessions whose agent is not running (card #287), so they
/// exist before anything reattaches or connects.
fn launch_probe(sessions: &[(String, PathBuf, bool, bool)]) -> LaunchProbe {
    let started = std::time::Instant::now();
    let mut alive = HashSet::new();
    let mut branches = HashMap::new();
    for (key, cwd, _, needs_branch) in sessions {
        if moe_acp::hold::alive(key) {
            alive.insert(key.clone());
        }
        if *needs_branch && let Some(b) = crate::session::git_branch(cwd) {
            branches.insert(key.clone(), b);
        }
    }
    let rows: Vec<(&str, bool, bool)> = sessions.iter().map(|(k, _, archived, _)| (k.as_str(), *archived, alive.contains(k))).collect();
    let keys = startup_token_keys(&rows);
    if let Some(n) = crate::store::with("session tokens at startup", |db| db.ensure_session_tokens(&keys, moe_mcp::new_token)) {
        tracing::info!(minted = n, "session tokens ensured at startup");
    }
    tracing::info!(alive = alive.len(), branches = branches.len(), ms = started.elapsed().as_millis() as u64, "launch probe done");
    LaunchProbe { alive, branches }
}

/// Set by the tests of the shell: the timers do not start, so no test polls the real limits of the account or ticks behind a test's back
/// (the same shape as `actor::PANIC_ON_RENDER_WAIT`). Tests of the Host call the ticks themselves.
pub static NO_TIMERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const SESSION_TICK: Duration = Duration::from_secs(1);
const PLUGIN_TICK: Duration = Duration::from_millis(250);

impl Host {
    /// Launch, whole on the actor: the saved sessions (newest first; they reconnect on the next message), the cuts a limit left, the
    /// pending queues (ADR 0038), then the transcripts of every session that is not archived and the launch probe beside them, and the
    /// timers. The shell finishes the launch (reattach, resume, deliver) when the load lands by `Done`.
    pub fn startup(&mut self) {
        self.restore_saved_sessions();
        self.restore_saved_cuts();
        self.restore_pending();
        self.load_transcripts_at_launch();
        self.start_timers();
    }

    /// The sessions of earlier launches, from the database.
    pub fn restore_saved_sessions(&mut self) {
        let ids = self.next_id.clone();
        let saved = crate::store::load_rows(|| ids.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        self.sessions = saved.into();
    }

    /// Loads the transcripts of every session that is not archived (archived ones load when opened); the launch probe runs beside the read.
    pub fn load_transcripts_at_launch(&mut self) {
        let keys: Vec<String> = self.sessions.iter().filter(|s| !s.archived && !s.transcript_loaded).map(|s| s.key.clone()).collect();
        let probe_for: Vec<(String, PathBuf, bool, bool)> = self.sessions.iter().map(|s| (s.key.clone(), s.cwd.clone(), s.archived, s.branch_name.is_none())).collect();
        self.mark_loading(&keys);
        self.load_transcripts_bg("load transcripts", keys, Some(move || launch_probe(&probe_for)));
    }

    /// The 1 s tick: a wake whose closing result never came and has been silent for 10 minutes ends. True while any session still works.
    pub fn tick_sessions(&mut self) -> bool {
        let mut more = false;
        for s in &mut self.sessions {
            if s.t.awake.is_some() && s.last_activity.elapsed().is_ok_and(|d| d > Duration::from_secs(600)) {
                tracing::warn!(sid = s.id, "agent awake with no output for 10 min; treating its work as ended");
                s.t.awake = None;
            }
            more |= s.working();
        }
        more
    }

    /// Starts the Host's own timers, once. Each one re-arms itself from the message it posts, so a slow actor never piles ticks up.
    pub fn start_timers(&mut self) {
        if NO_TIMERS.load(std::sync::atomic::Ordering::Relaxed) || std::mem::replace(&mut self.timers_started, true) {
            return;
        }
        self.arm_session_tick();
        self.arm_plugin_tick();
    }

    fn arm_session_tick(&self) {
        let Some(me) = self.mailbox.clone() else { return };
        self.runtime.after(SESSION_TICK, move || me.post_named("session_tick", Host::session_tick)).detach();
    }

    /// One session tick: repaints the elapsed times while something works (and once more when it stops).
    fn session_tick(&mut self) {
        crate::store::release_pictures(&mut self.sessions);
        let more = self.tick_sessions();
        let was = std::mem::replace(&mut self.ticked_more, more);
        if more || was {
            self.changes.notify(Change::Frame);
        }
        self.arm_session_tick();
    }

    fn arm_plugin_tick(&self) {
        let Some(me) = self.mailbox.clone() else { return };
        self.runtime.after(PLUGIN_TICK, move || me.post_named("plugin_timer", Host::plugin_timer)).detach();
    }

    /// One plugin tick: applies what plugins asked for on the Host (card #562) and parks for the shell only what a window runs; refreshes
    /// the settings cache when it is stale and polls the limits when due.
    fn plugin_timer(&mut self) {
        self.plugin_tick_effects();
        if self.settings_refreshed.elapsed() >= crate::store::SETTING_TTL {
            self.refresh_settings();
        }
        self.poll_limits_if_due();
        self.arm_plugin_tick();
    }

    /// The effects of one plugin tick (card #562, ADR 0067): a plugin's `send` goes out to its idle session on the Host, the same for the
    /// app and the daemon; the commands a window runs (clipboard, open, a plugin view) and the repaint and card-reload flags are parked for
    /// the shell. The commands are taken from the plugins, so a tick applied again finds nothing to send.
    pub fn plugin_tick_effects(&mut self) {
        let mut tick = self.plugin_tick();
        let commands = std::mem::take(&mut tick.commands);
        for c in commands {
            match c {
                moe_plugins::Command::Send { session, .. } if self.session(session).is_none() => {
                    tracing::warn!(session, "plugin send dropped: no such session");
                }
                // The person pressed a button for it: with the agent at work it waits its turn, as what they write does.
                moe_plugins::Command::Send { session, text } if !self.plugin_send_ok(session) => {
                    let message = PendingMessage::new(text, vec![], None);
                    self.edit(session, SessionEdit::Enqueue { message, place: Place::Back });
                    self.persist_pending();
                }
                moe_plugins::Command::Send { session, text } => self.send_prompt(session, text, vec![], vec![], None),
                other => tick.commands.push(other),
            }
        }
        if !tick.commands.is_empty() || tick.repaint || tick.reload_cards {
            self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).plugin_ticks.push(tick);
            self.changes.notify(Change::Done);
        }
    }

    /// Starts a settings refresh unless one is in flight; true when the read was started.
    pub fn refresh_settings(&mut self) -> bool {
        if self.settings_inflight {
            return false;
        }
        self.settings_inflight = true;
        self.settings_refreshed = std::time::Instant::now();
        self.load_settings_bg(crate::store::settings_generation());
        true
    }
}

/// The Host as a launch builds it (card #487): the settings, the permission rules, the agent accounts and the board's first read, in the
/// state the actor starts from. The desktop's `Moe::new` and the daemon call this one function, so they cannot drift. The store's
/// settings must be prefilled (`store::prefill_settings`) before `settings` is loaded.
pub fn boot_host(s: &Settings, lang: moe_i18n::Lang, plugins: moe_plugins::Host, boot: crate::board::BoardSnapshot) -> Host {
    let mut h = Host::with_plugins(plugins);
    h.thinking_display = s.thinking_display.clone().unwrap_or_else(|| "summarized".into());
    h.set_lang(lang);
    h.plugin_overrides = s.plugins.clone();
    h.plugin_approved = s.plugin_approved.clone();
    h.perm_rules = crate::perm::load_rules_of(&h.perm_key);
    h.watchers = crate::check_watches::load();
    h.keep_awake_mode = s.keep_awake.unwrap_or_default();
    h.sleeps = crate::store::read("load sleeps", |db| db.setting("sleeps")).flatten().map_or_default(|t| moe_core::sleep::Sleeps::from_json(&t));
    h.limit_mode = moe_core::sleep::LimitMode::from_code(s.limit_mode.as_deref());
    h.blast_radius = std::sync::Arc::new(s.feat_blast_radius.unwrap_or(true).into());
    h.auto_continue = s.auto_continue.unwrap_or(false);
    h.idle_compaction_enabled = crate::session::idle_compaction_enabled();
    h.agent_profiles = crate::accounts::load_profiles();
    h.bots = crate::bots::load();
    h.project_names = s.names.clone();
    h.sidebar_layout = s.sidebar_layout.clone();
    h.custom_icons = s.icons.clone();
    h.projects.clone_from(&s.projects);
    h.set_group_column(s.group_column.unwrap_or(false));
    h.cards_by_id = std::sync::Arc::new(boot.cards.iter().map(|c| (c.id, c.clone())).collect());
    h.cards_sorted = std::sync::Arc::new(crate::board::sorted_cards(boot.cards.iter().cloned()));
    h.card_meta = std::sync::Arc::new(boot.meta);
    h.council_cache = std::sync::Arc::new(boot.council);
    h
}

/// How long a quit waits for the actor to run its save before it saves the published snapshot itself.
pub const QUIT_ACTOR_BUDGET: Duration = Duration::from_millis(1500);
/// A quit slower than this is logged as a warning: the budget of ADR 0055 is under half a second.
pub const QUIT_SLOW: Duration = Duration::from_millis(500);

/// How a quit save was done, for the log and the tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitPath {
    /// The actor ran the save, in order with everything posted before it.
    Actor,
    /// The actor did not answer within the budget (stuck, gone): the sessions of its last snapshot were saved from the caller's thread.
    Fallback,
}

/// What a quit writes, the one routine of the app's quit and of the daemon's SIGTERM (card #487, #506): every changed session to the
/// writer, then wait for it (bounded at 30 s by `store::flush`). The save is a message to the actor, so what was posted before the quit
/// is saved too (the mailbox is FIFO). If the actor does not run it within [`QUIT_ACTOR_BUDGET`] the caller saves the actor's last
/// published snapshot itself (the transcripts share their blocks, ADR 0060, so it is a copy of pointers) and logs a warning: a slow
/// save is visible, never silent, and a stuck actor does not stop the quit from keeping the data.
pub fn quit_save(host: &crate::actor::HostHandle) -> (crate::store::QuitStats, Duration) {
    let (stats, took, _) = quit_save_within(host, QUIT_ACTOR_BUDGET);
    (stats, took)
}

/// [`quit_save`] with the actor budget given, and the path taken returned.
pub fn quit_save_within(host: &crate::actor::HostHandle, budget: Duration) -> (crate::store::QuitStats, Duration, QuitPath) {
    let started = std::time::Instant::now();
    let (tx, rx) = std::sync::mpsc::channel();
    host.post_named("quit_save", move |h| {
        tx.send(h.save_all()).ok();
    });
    let (stats, path) = if let Ok(stats) = rx.recv_timeout(budget) {
        (stats, QuitPath::Actor)
    } else {
        tracing::warn!(budget_ms = u64::try_from(budget.as_millis()).unwrap_or(u64::MAX), "quit: the host actor did not run the save in time; saving its last snapshot from this thread");
        (save_snapshot(&host.snapshot()), QuitPath::Fallback)
    };

    crate::store::flush();
    let took = started.elapsed();
    if took > QUIT_SLOW {
        tracing::warn!(ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX), ?path, ?stats, "quit save was slower than 0.5 s");
    }
    (stats, took, path)
}

/// How long a quit that the system asked for (a Quit `AppleEvent` from loginwindow or the Dock, a stop signal) may take in all before the
/// process goes on and dies: the actor budget plus a bounded writer flush, never the 30 s of [`crate::store::flush`] (card #671).
pub const QUIT_EXTERNAL_BOUND: Duration = Duration::from_secs(5);

/// [`quit_save`] for a quit the app does not drive itself (`AppKit`'s `terminate:`, a signal), with the reason logged and the wait bounded at `bound`: the
/// save runs on its own thread and, past the bound, the caller gives up on waiting (the thread keeps writing) so a shutdown never hangs
/// on a stuck store. Returns `None` on timeout. Card #671: `loginwindow`'s logout sweep quit Moe through `AppKit`'s `terminate:`, which
/// never reached the Quit action, so nothing was saved and nothing was logged.
pub fn quit_save_bounded(host: &crate::actor::HostHandle, why: &str, bound: Duration) -> Option<(crate::store::QuitStats, Duration)> {
    tracing::warn!(why, bound_ms = u64::try_from(bound.as_millis()).unwrap_or(u64::MAX), "quit: saving before the process ends");
    let (tx, rx) = std::sync::mpsc::channel();
    let host = host.clone();
    let spawned = std::thread::Builder::new().name("moe-quit-save".into()).spawn(move || {
        tx.send(quit_save(&host)).ok();
    });
    if let Err(e) = spawned {
        tracing::error!(why, error = %e, "quit save thread did not start");
        return None;
    }
    if let Ok((stats, took)) = rx.recv_timeout(bound) {
        tracing::info!(why, ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX), ?stats, "quit save done");
        Some((stats, took))
    } else {
        tracing::error!(why, bound_ms = u64::try_from(bound.as_millis()).unwrap_or(u64::MAX), "quit save did not finish in time; exiting without waiting for it");
        None
    }
}

/// The name of a termination signal, for the log.
#[must_use]
pub fn signal_name(sig: i32) -> &'static str {
    match sig {
        1 => "SIGHUP",
        2 => "SIGINT",
        15 => "SIGTERM",
        _ => "signal",
    }
}

/// Unix: SIGTERM, SIGINT and SIGHUP stop the app like a Cmd+Q does (card #671). Their default action kills the process unsaved and unlogged.
/// A thread reads them: it logs which one arrived, runs [`quit_save_bounded`], then calls `exit(128 + signal)`. Agents keep running under
/// their holders (ADR 0003). `exit` is a parameter so a test can observe it instead of dying.
#[cfg(unix)]
pub fn watch_stop_signals(host: crate::actor::HostHandle, exit: impl Fn(i32) + Send + 'static) -> std::io::Result<()> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGINT, SIGHUP])?;
    std::thread::Builder::new().name("moe-stop-signals".into()).spawn(move || {
        if let Some(sig) = signals.forever().next() {
            tracing::warn!(signal = sig, name = signal_name(sig), "stop signal received: quitting like Cmd+Q");
            quit_save_bounded(&host, signal_name(sig), QUIT_EXTERNAL_BOUND);
            exit(128 + sig);
        }
    })?;
    Ok(())
}

/// The sessions of a published snapshot to the writer, as [`Host::save_all`] does for the live ones.
pub fn save_snapshot(snap: &crate::actor::Snapshot) -> crate::store::QuitStats {
    let parents: Vec<Option<String>> = snap.sessions.iter().map(|s| s.parent.and_then(|p| snap.sessions.iter().find(|q| q.id == p)).map(|p| p.key.clone())).collect();
    let list: Vec<(&crate::session::Session, Option<&str>)> = snap.sessions.iter().zip(&parents).map(|(s, p)| (&**s, p.as_deref())).collect();
    crate::store::save_dirty(&list)
}
