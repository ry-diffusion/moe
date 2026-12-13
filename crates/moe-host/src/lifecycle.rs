//! The Host's startup and its own ticks (card #509, ADR 0055): the saved sessions, the cuts and the pending queues come back, the
//! transcripts load and the launch probe runs; then the actor keeps the timers that the shell used to drive with `cx.spawn` +
//! `this.update` (the 1 s session tick, the 250 ms plugin tick with the settings refresh and the limits poll). The shell only hears
//! of them by `Change::Frame` / `Change::Done` and reads the snapshot.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use crate::host::{Change, Host};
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
        self.sessions = saved;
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
    /// the shell. The commands are taken from the plugins, so a tick applied again finds nothing to send. A daemon with the setting
    /// `daemon-done-effects` at 0 parks the sends too, as it did before.
    pub fn plugin_tick_effects(&mut self) {
        let mut tick = self.plugin_tick();
        let on_host = self.done_effects_on();
        let commands = std::mem::take(&mut tick.commands);
        for c in commands {
            match c {
                moe_plugins::Command::Send { session, .. } if !self.plugin_send_ok(session) => {
                    tracing::warn!(session, "plugin send dropped: no such idle session");
                }
                moe_plugins::Command::Send { session, text } if on_host => self.send_prompt(session, text, vec![], vec![], None),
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
    h.perm_rules = crate::perm::load_rules();
    h.watchers = crate::check_watches::load();
    h.keep_awake_mode = s.keep_awake.unwrap_or_default();
    h.sleeps = crate::store::read("load sleeps", |db| db.setting("sleeps")).flatten().map_or_default(|t| moe_core::sleep::Sleeps::from_json(&t));
    h.limit_mode = moe_core::sleep::LimitMode::from_code(s.limit_mode.as_deref());
    h.auto_continue = s.auto_continue.unwrap_or(false);
    h.idle_compaction_enabled = crate::session::idle_compaction_enabled();
    h.agent_profiles = crate::accounts::load_profiles();
    h.project_names = s.names.clone();
    h.custom_icons = s.icons.clone();
    h.projects.clone_from(&s.projects);
    h.cards_by_id = std::sync::Arc::new(boot.cards.iter().map(|c| (c.id, c.clone())).collect());
    h.cards_sorted = std::sync::Arc::new(crate::board::sorted_cards(boot.cards.iter().cloned()));
    h.card_meta = std::sync::Arc::new(boot.meta);
    h.council_cache = std::sync::Arc::new(boot.council);
    h
}

/// What a quit writes, the one routine of the app's quit and of the daemon's SIGTERM (card #487): every changed session to the writer, then
/// wait for it (bounded at 30 s by `store::flush`). The mailbox is FIFO, so what was posted before the quit is saved too.
pub fn quit_save(host: &crate::actor::HostHandle) -> (crate::store::QuitStats, Duration) {
    let started = std::time::Instant::now();
    let stats = futures::executor::block_on(host.call_async("quit_save", |h| h.save_all())).unwrap_or_default();
    crate::store::flush();
    (stats, started.elapsed())
}
