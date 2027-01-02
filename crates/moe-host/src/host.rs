//! The host's own state and runtime (card #353, ADR 0049 phase 2). No GPUI.
//!
//! `Host` owns what a daemon owns: the sessions, the queues waiting on them and the coordinator
//! notices. It runs its background work and timers on its own executor thread ([`Runtime`]) and
//! tells whoever listens about changes through [`Changes`], instead of `cx.notify`. In the native
//! app the shell holds one `Host` inside the `Moe` entity and reaches it in-process; the views
//! keep only view state. Domains move here one at a time (sessions first).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use futures::channel::mpsc;

use crate::orchestra::notices::Routine;
use crate::pending;
use crate::session::Session;

/// What changed in the host. Coarse on purpose: a listener re-reads what it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Sessions,
    Pending,
    /// A coalesced repaint is due (streaming updates, one per 16 ms).
    Frame,
    /// The GitHub check poll interval elapsed.
    CheckTick,
    /// Background work parked a result in [`Host::done`]; the UI drains it.
    Done,
    /// The actor served the in-process hub: replies or events wait for a client, or a command waits for the shell.
    Hub,
}

/// Fan-out of [`Change`]s to subscribers. Cheap to clone; dead subscribers are dropped on the next send.
#[derive(Clone, Default)]
pub struct Changes {
    subs: Arc<Mutex<Vec<mpsc::UnboundedSender<Change>>>>,
}

impl Changes {
    pub fn subscribe(&self) -> mpsc::UnboundedReceiver<Change> {
        let (tx, rx) = mpsc::unbounded();
        self.subs.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(tx);
        rx
    }

    pub fn notify(&self, change: Change) {
        self.subs.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|tx| tx.unbounded_send(change).is_ok());
    }
}

/// The host's executor: one named thread that runs futures and timers. Dropping it stops the
/// thread (tasks still pending are dropped) and waits for it, so quit does not leave it behind.
pub struct Runtime {
    executor: Arc<smol::Executor<'static>>,
    stop: Option<mpsc::UnboundedSender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Runtime {
    pub fn start() -> Self {
        let executor = Arc::new(smol::Executor::new());
        let (stop, mut stopped) = mpsc::unbounded::<()>();
        let ex = executor.clone();
        let thread = std::thread::Builder::new()
            .name("moe-host".into())
            .spawn(move || {
                use futures::StreamExt as _;
                smol::block_on(ex.run(async move {
                    stopped.next().await;
                }));
            })
            .map_err(|e| tracing::error!(error = %e, "host runtime thread did not start"))
            .ok();
        Self { executor, stop: Some(stop), thread }
    }

    /// The executor itself, for a task that spawns more tasks from off the actor (a connect forwards the holder's events).
    pub fn executor(&self) -> Arc<smol::Executor<'static>> {
        self.executor.clone()
    }

    /// Runs `fut` on the host thread. Dropping the task cancels it; `detach` lets it run on its own.
    pub fn spawn<T: Send + 'static>(&self, fut: impl Future<Output = T> + Send + 'static) -> smol::Task<T> {
        self.executor.spawn(fut)
    }

    /// Runs `f` on the host thread after `delay`.
    pub fn after(&self, delay: Duration, f: impl FnOnce() + Send + 'static) -> smol::Task<()> {
        self.executor.spawn(async move {
            smol::Timer::after(delay).await;
            f();
        })
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.unbounded_send(()).ok();
        }
        if let Some(t) = self.thread.take() {
            t.join().ok();
        }
    }
}

/// What the board draws for a card besides the card itself, read once per board change
/// (not per card per repaint): its open blockers, linked frames and whether the review
/// checked the design.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardMeta {
    pub blockers: Vec<(i64, String)>,
    pub frames: Vec<moe_db::CardFrame>,
    pub design_checked: bool,
    /// The card's move log says it was sent back to building (see `view::sent_back`).
    pub sent_back: bool,
}

/// Did the card's latest move send it back to building from validating or ready (failed
/// gates, a review, a failed integration)? The move log is the signal; the note prefixes
/// Moe writes are only the fallback for a card with no move logged.
pub fn sent_back(events: &[moe_db::CardEvent], note: Option<&str>) -> bool {
    match events.iter().rev().find(|e| e.kind == "move") {
        Some(e) => e.text.starts_with("validating → building") || e.text.starts_with("ready → building"),
        None => note.is_some_and(|n| n.starts_with("gates failed") || n.starts_with("integration failed")),
    }
}

/// A project's orchestrator settings (WIP limit, agent/model picks, base branch).
#[derive(Clone, Default)]
pub struct BoardPrefs {
    pub wip_max: i64,
    pub orch_agent: Option<String>,
    pub orch_model: Option<String>,
    pub worker_agent: Option<String>,
    pub worker_model: Option<String>,
    pub reviewer_agent: Option<String>,
    pub reviewer_model: Option<String>,
    pub base: Option<String>,
}

/// The host's state: sessions, cards, plugins and permissions, profiles and project settings. More domains join it as they move (card #353).
pub struct Host {
    pub sessions: crate::kept::Sessions,
    /// Whether the `present_files` tool answers (card #699): off when `MOE_NO_PRESENT_FILES` is set at start. Nothing is saved for it.
    pub present_files_on: bool,
    /// The session the UI shows. The host keeps it because commands default to it.
    pub current: Option<u64>,
    /// Which shell pick `current` holds (card #510): published in the snapshot so the shell knows when its post landed.
    pub current_token: u64,
    /// The next session id, shared with the handle (card #538): the shell reserves an id without waiting for the actor.
    pub next_id: Arc<std::sync::atomic::AtomicU64>,
    /// [moe] notes waiting for a busy coordinator, per coordinator session.
    pub coord_queue: HashMap<u64, Vec<String>>,
    /// The events taken per session on its current connection, and the turn results waiting for the last of them (card #650).
    pub turn_wait: crate::turn_wait::TurnWait,
    pub helpers: crate::helper::Helpers,
    pub members: crate::member::Members,
    /// The reviewers asked once more for their verdict (MOE-1591).
    pub review_asked: crate::review::Asked,
    pub waited: crate::run_task::host::Waited,
    /// The loop guard of messages between sessions (card #560): the Host decides, so the desktop and the daemon block the same loop.
    pub loop_guard: moe_core::loopguard::LoopGuard,
    /// Routine notes held back for a digest (when the first one arrived, the notes), per coordinator (card #214).
    pub coord_later: HashMap<u64, (Instant, Vec<Routine>)>,
    /// The last `pending_queues` text written (ADR 0038), to skip identical writes.
    /// The last staged snapshot was empty (the write itself is deduplicated on moe-io).
    pub pending_empty: bool,
    /// The settings key this Host saves its queues under: `pending_queues` in the app, one per scenario in a test (card #706).
    pending_key: String,
    /// The settings key this Host saves its permission rules under: `perm_rules` in the app, one per scenario in a test (card #713).
    pub(crate) perm_key: String,
    /// Automatic "continue" after a transient turn failure (card #458). Off until validated: setting `auto_continue`.
    pub auto_continue: bool,
    /// Per session id: the pending automatic continue and the tries of the last hour (stored in `pending_queues`).
    pub retries: HashMap<u64, crate::retry_host::RetryState>,
    /// When the retry pass last ran, to tell "the Mac just woke" from "a normal tick".
    pub retry_last_pass: i64,
    /// A reachability probe for the due continues is running (shell only).
    pub retry_probing: bool,
    /// How the agent shows its thinking (`summarized`, `highlights`, `omitted`): the setting `thinking_display`, read by every connect (card #514).
    pub thinking_display: String,
    /// The model lists found for Codex and Antigravity (and the live ones of a connected agent): feed the picker through the snapshot (card #514).
    pub discovered_models: HashMap<moe_acp::AgentKind, Vec<crate::session::ModelOpt>>,
    /// The language the Host writes in (the connect hint, the migration handoff), one instance recreated when the setting changes (card #514).
    pub i18n: moe_i18n::I18n,
    /// The actor's own mailbox, set when the actor starts: background work (a timer, a probe) posts its result back through it.
    pub mailbox: Option<crate::actor::HostHandle>,
    // ---- cards (card #449, stage 2) ----
    /// Cached board cards by id (refreshed on startup and board changes) for `#<id>` hover previews.
    pub cards_by_id: Arc<HashMap<i64, moe_db::Card>>,
    /// Persona of the worker on each card (name, character line, lesson count); refreshed with the board.
    pub personas_by_card: Arc<HashMap<i64, crate::orchestra::personas::PersonaView>>,
    /// The same cards, urgent first then oldest first, sorted once when the cache is built (pollers read it every 500 ms).
    pub cards_sorted: Arc<Vec<moe_db::Card>>,
    /// What a session Moe starts on its own begins with: the agent, level and permission mode the user last picked (card #533).
    pub new_session: crate::orchestra::spawn::NewSessionDefaults,
    /// Per card, rebuilt with the cache: (sent back to building, a reviewer is open). Feeds the sidebar badges.
    pub card_flags: Arc<HashMap<i64, (bool, bool)>>,
    /// Per card, rebuilt with the cache: blockers, frames and design check the board draws (no DB read per repaint).
    pub card_meta: Arc<HashMap<i64, CardMeta>>,
    /// Council decisions per project key, rebuilt with the cache.
    pub council_cache: Arc<HashMap<String, Vec<moe_db::CouncilDecision>>>,
    /// A board snapshot is being read on moe-io (ordered after every queued write); `board_again` asks for one more.
    pub board_inflight: bool,
    pub board_again: bool,
    /// A heartbeat + expiry job is queued on moe-io (the tick does not stack another behind it).
    pub lease_tick_inflight: bool,
    /// Bumped by every in-place edit of the cards cache, so a snapshot read before the edit is not applied over it.
    pub card_edits: u64,
    /// A card is being merged (merges are serial).
    pub integrating: Option<i64>,
    /// The boards on GitHub (ADR 0146).
    pub github: crate::github_sync::GithubSync,
    /// The batch being integrated (card #971, ADR 0126); `integrating` holds the merge lock for its whole chain.
    pub batch: Option<crate::orchestra::batch::BatchRun>,
    /// ADR commits waiting for the integrate to release the checkout (project, card, commit).
    pub adr_deferred: Vec<(PathBuf, Option<i64>, crate::orchestra::AdrCommit)>,
    /// Autopilot's state, the consequences gate and the council (orchestra/*).
    pub autopilot: crate::orchestra::state::Autopilot,
    pub consequences: crate::orchestra::state::Consequences,
    pub council: crate::orchestra::state::Council,
    /// The Terminal tabs of the sessions, shared with the window (card MOE-1105).
    pub terminals: crate::terminals::Terminals,
    /// Main session → its side chat, the same for the window and the clients.
    pub sides: Arc<std::sync::Mutex<HashMap<u64, u64>>>,
    /// The task manager's sampler (a processor share is the change since the last look) and the sizes already read, for its commands.
    pub meter: Arc<crate::client_panels::Meter>,
    /// The setting `feat_blast_radius`, shared with the window, which saves it with its own (card MOE-1105).
    pub blast_radius: Arc<std::sync::atomic::AtomicBool>,
    // ---- plugins and permissions (card #449, stage 3) ----
    /// The plugin host (wasm components on their own thread, ADR 0005).
    pub plugins: moe_plugins::Host,
    /// The conversation the plugins were last told is open.
    pub plugin_focus: Option<u64>,
    /// Plugin name → on/off over the plugin's default, and what the user approved when enabling it (ADR 0015).
    pub plugin_overrides: BTreeMap<String, bool>,
    pub plugin_approved: BTreeMap<String, Vec<String>>,
    pub plugin_version: u64,
    pub plugin_cards_version: u64,
    /// Persistent permission rules, global and per project (card #66).
    pub perm_rules: Vec<moe_core::permrules::PermRule>,
    // ---- profiles, limits and project settings (card #449, stage 3) ----
    /// Extra isolated agent account profiles (`CLAUDE_CONFIG_DIR` / `CODEX_HOME`, ADR 0018).
    pub agent_profiles: Vec<crate::accounts::AgentProfile>,
    /// The user's bots (card #616, the setting `bots`); the built-in ones are in code (`bots::all`).
    pub bots: Vec<crate::bots::Bot>,
    /// The hidden sessions that answer for a bot in a conversation.
    pub bot_helpers: Vec<crate::bot_reply::BotHelper>,
    /// The "@Project" requests of group chats that wait on a project's orchestrator (card #669, `chat_ask.rs`).
    pub chat_asks: Vec<crate::chat_ask::ChatAsk>,
    /// How many items of a chat a project's orchestrator was told about, by (chat, participant id).
    pub chat_seen: std::collections::HashMap<(u64, String), usize>,
    /// The key of the Hub's session and how much of it the person saw (ADR 0198); empty until [`Host::ensure_hub`].
    pub hub_key: String,
    pub hub_seen: usize,
    pub hub_joined: std::collections::BTreeSet<i64>,
    /// Hand-overs between bots since the user's last message, by conversation (`bot_reply::MAX_HOPS`).
    pub bot_hops: std::collections::HashMap<u64, u8>,
    /// Usage limits keyed by `(agent, profile_id)` (`None` = default CLI profile).
    pub profile_limits: HashMap<(moe_acp::AgentKind, Option<String>), crate::limits::PlanLimits>,
    pub limits_fetched: Option<Instant>,
    /// A settings refresh is running on moe-io-read / when the last one was started.
    pub settings_inflight: bool,
    /// The Host's own timers run (card #509); the last session tick saw work, so one more repaint ends the clocks.
    pub timers_started: bool,
    pub ticked_more: bool,
    pub settings_refreshed: Instant,
    pub limits_in_flight: bool,
    /// Whether idle compaction is on (Claude's settings and the environment): read at launch, refreshed by every limits poll (card #563).
    /// The minute pass of the daemon uses it; the window keeps a mirror for its composer.
    pub idle_compaction_enabled: bool,
    /// The user's display names and icons for projects (Editar projeto).
    pub project_names: BTreeMap<String, String>,
    /// Assign unplaced projects by parent while the group column is enabled.
    pub(crate) group_new_projects: bool,
    /// How the sidebar groups and orders the projects (card #735); saved in the settings, shown to every client.
    pub sidebar_layout: moe_core::sidebar_layout::SidebarLayout,
    pub custom_icons: BTreeMap<String, String>,
    /// Project folders, like Claude Desktop's projects; sessions group under them by cwd (card #453).
    pub projects: Vec<PathBuf>,
    /// The app's and the plugins' notices, newest first, as the clients read them (card #1124, `client_write.rs`).
    pub notices: Vec<moe_proto::Notice>,
    /// Uploaded images kept until a `Send` picks them up (card #453).
    pub blob_stash: Vec<moe_core::Img>,
    /// Uploaded files kept until a `Send` names them (card #728).
    pub file_stash: Vec<crate::write::Upload>,
    /// When the last presented-file blobs were served (card #727, ADR 0102): the window that caps how many a client may ask for.
    pub file_blob_window: std::sync::Mutex<std::collections::VecDeque<std::time::Instant>>,
    /// Worktrees found per project (`git worktree list`), main checkout excluded.
    pub worktrees: HashMap<PathBuf, Vec<crate::projects::Worktree>>,
    /// Discovered icon per project (`None` while it is being looked up or when there is none).
    pub project_icons: HashMap<PathBuf, Option<PathBuf>>,
    /// What [`Host::discover_icons`]'s thread found and the Host has not taken in.
    pub(crate) icons_found: std::sync::Arc<std::sync::Mutex<Vec<(PathBuf, Option<PathBuf>)>>>,
    /// The logos that were sent to a client, by file.
    pub(crate) logos: std::sync::Mutex<HashMap<PathBuf, crate::projects::Logo>>,
    /// Per-project orchestrator settings read from SQLite (version of the board it was read at, when, the values).
    // ---- sleeps, keep-awake and check watches (card #449, stage 3) ----
    /// Agents asleep on a plan limit and until when (card #151); persisted in the db.
    pub sleeps: moe_core::sleep::Sleeps,
    pub limit_mode: moe_core::sleep::LimitMode,
    /// Sleeping agents whose limits are being checked before they wake.
    pub sleep_probing: std::collections::BTreeSet<String>,
    /// The one-shot wake timer (card #854): the reset it waits for, and the task (dropping it cancels).
    pub sleep_timer: Option<(i64, smol::Task<()>)>,
    /// When each sleeping key was first seen asleep in this run (guard for the free-quota wake).
    pub sleep_started: BTreeMap<String, i64>,
    /// Keeps the computer awake while sessions run (`caffeinate` on macOS, execution state on Windows).
    pub keep_awake: Option<crate::platform::KeepAwake>,
    pub keep_awake_mode: crate::keep_awake::KeepAwakeMode,
    /// When the working count last dropped to zero (the guard is held 2 min past it).
    pub keep_awake_quiet_since: Option<Instant>,
    /// Working count at the last evaluation, for the menu line.
    pub keep_awake_count: usize,
    /// The last `KeepAwake::start` failed: warn once, not on every tick.
    pub keep_awake_failed: bool,
    /// The closed-lid-on-battery warning (card #459): what it remembers, the asked-for sleep probe, and the
    /// warning waiting for the shell to show it.
    pub lid: crate::keep_awake::LidWatch,
    pub lid_probe: Option<std::sync::mpsc::Receiver<bool>>,
    pub lid_warning: bool,
    /// GitHub check runs being watched for a session (ADR 0022).
    pub watchers: Vec<crate::watchers::Watcher>,
    pub runtime: Runtime,
    pub changes: Changes,
    /// Results of background work waiting for the UI to apply them (see `work.rs`).
    pub done: Arc<Mutex<crate::work::Done>>,
    /// Finished workers and reviewers archive themselves (the setting `auto_archive`): the shell posts it when it changes and with every
    /// minute pass, so a turn that ends with no window decides with the same value (card #534).
    pub auto_archive: bool,
    /// The daemon has no window and no person watching: Autopilot starts workers there only for a project that turned it on by name
    /// (the stored setting is `1`), never by the default a live orchestrator gives it in the app (card #559, ADR 0062).
    pub headless: bool,
    /// Nobody else closes the tabs of ended runs: no window, or one that only knows the protocol (ADR 0177).
    pub closes_tabs: bool,
    /// The lease epoch each expired card was last told to the coordinator and the plugins at (card #562): the same expiry applied twice
    /// is a no-op, so a notice is never sent twice.
    pub expiry_told: std::collections::HashMap<i64, i64>,
    /// The conversations that go to another computer (MOE-1610).
    pub moving: crate::moving::State,
    /// The launch resume ran (card #562): once per Host, so the app and the daemon never resume a card twice.
    pub resumed_at_launch: bool,
    /// The workers whose brief the launch resume sent again (card #562): what a test, or a log reader, checks for #558.
    pub launch_resumed_workers: Vec<u64>,
    /// Tests only (`test-support`): the command the connect runs instead of an agent under a holder, so the real connect talks to a fake
    /// agent (card #534). Never present in a release build.
    #[cfg(any(test, feature = "test-support"))]
    pub agent_command: Option<AgentCommand>,
}

/// A program the connect starts in place of the agent (tests only, see [`Host::agent_command`]).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug)]
pub struct AgentCommand {
    pub bin: String,
    pub args: Vec<String>,
}

impl Default for Host {
    fn default() -> Self {
        Self::new()
    }
}

impl Host {
    /// A host with no plugins loaded (tests, and before the shell hands over the real one).
    pub fn new() -> Self {
        let nowhere = std::path::Path::new("/nonexistent/moe-host-no-plugins");
        Self::with_plugins(moe_plugins::Host::start(nowhere, nowhere, &BTreeMap::new(), &BTreeMap::new(), "en"))
    }

    pub fn with_plugins(plugins: moe_plugins::Host) -> Self {
        Self {
            sessions: crate::kept::Sessions::default(),
            present_files_on: !std::env::var_os("MOE_NO_PRESENT_FILES").is_some_and(|v| !v.is_empty() && v != "0"),
            current: None,
            current_token: 0,
            next_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            coord_queue: HashMap::new(),
            turn_wait: crate::turn_wait::TurnWait::default(),
            helpers: crate::helper::Helpers::default(),
            members: crate::member::Members::default(),
            review_asked: crate::review::Asked::default(),
            waited: crate::run_task::host::Waited::default(),
            loop_guard: moe_core::loopguard::LoopGuard::default(),
            coord_later: HashMap::new(),
            pending_empty: false,
            pending_key: crate::store::pending_key(),
            perm_key: crate::perm::rules_key(),
            auto_continue: false,
            retries: HashMap::new(),
            retry_last_pass: 0,
            retry_probing: false,
            thinking_display: "summarized".into(),
            discovered_models: HashMap::new(),
            i18n: moe_i18n::I18n::new(moe_i18n::Lang::En),
            mailbox: None,
            cards_by_id: Arc::default(),
            personas_by_card: Arc::default(),
            cards_sorted: Arc::default(),
            new_session: crate::orchestra::spawn::NewSessionDefaults::default(),
            card_flags: Arc::default(),
            card_meta: Arc::default(),
            council_cache: Arc::default(),
            board_inflight: false,
            board_again: false,
            lease_tick_inflight: false,
            card_edits: 0,
            integrating: None,
            github: crate::github_sync::GithubSync::default(),
            batch: None,
            adr_deferred: Vec::new(),
            autopilot: crate::orchestra::state::Autopilot::default(),
            consequences: crate::orchestra::state::Consequences::default(),
            council: crate::orchestra::state::Council::default(),
            terminals: crate::terminals::Terminals::default(),
            sides: Arc::default(),
            meter: Arc::default(),
            blast_radius: Arc::new(true.into()),
            plugins,
            plugin_focus: None,
            plugin_overrides: BTreeMap::new(),
            plugin_approved: BTreeMap::new(),
            plugin_version: 0,
            plugin_cards_version: 0,
            perm_rules: Vec::new(),
            agent_profiles: Vec::new(),
            bots: Vec::new(),
            bot_helpers: Vec::new(),
            chat_asks: Vec::new(),
            chat_seen: std::collections::HashMap::new(),
            hub_key: String::new(),
            hub_seen: 0,
            hub_joined: std::collections::BTreeSet::new(),
            bot_hops: std::collections::HashMap::new(),
            profile_limits: HashMap::new(),
            limits_fetched: None,
            settings_inflight: false,
            timers_started: false,
            ticked_more: false,
            settings_refreshed: Instant::now(),
            limits_in_flight: false,
            idle_compaction_enabled: false,
            project_names: BTreeMap::new(),
            group_new_projects: false,
            sidebar_layout: moe_core::sidebar_layout::SidebarLayout::default(),
            custom_icons: BTreeMap::new(),
            projects: Vec::new(),
            blob_stash: Vec::new(),
            file_stash: Vec::new(),
            file_blob_window: std::sync::Mutex::default(),
            worktrees: HashMap::new(),
            project_icons: HashMap::new(),
            icons_found: std::sync::Arc::default(),
            logos: std::sync::Mutex::default(),
            sleeps: moe_core::sleep::Sleeps::default(),
            limit_mode: moe_core::sleep::LimitMode::default(),
            sleep_probing: std::collections::BTreeSet::new(),
            sleep_timer: None,
            sleep_started: BTreeMap::new(),
            keep_awake: None,
            keep_awake_mode: crate::keep_awake::KeepAwakeMode::default(),
            keep_awake_quiet_since: None,
            keep_awake_count: 0,
            keep_awake_failed: false,
            lid: crate::keep_awake::LidWatch::default(),
            lid_probe: None,
            lid_warning: false,
            watchers: Vec::new(),
            runtime: Runtime::start(),
            changes: Changes::default(),
            done: Arc::default(),
            auto_archive: true,
            headless: false,
            closes_tabs: false,
            notices: vec![],
            expiry_told: std::collections::HashMap::new(),
            moving: crate::moving::State::default(),
            resumed_at_launch: false,
            launch_resumed_workers: Vec::new(),
            #[cfg(any(test, feature = "test-support"))]
            agent_command: None,
        }
    }

    pub fn session(&self, id: u64) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id).map(|s| &**s)
    }

    pub fn session_mut(&mut self, id: u64) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|s| s.id == id).map(|s| &mut **s)
    }

    /// Writes the queued messages and coordinator notices when they changed (ADR 0038). Call it
    /// after the queues change, and after a delivery: a crash mid-delivery keeps the old rows.
    pub fn persist_pending(&mut self) {
        let key_of = |sessions: &crate::kept::Sessions, id: u64| sessions.iter().find(|s| s.id == id).map(|s| s.key.clone());
        let mut staged = pending::Staged::default();
        let snap = &mut staged.rest;
        for s in self.sessions.iter().filter(|s| !s.queued.is_empty()) {
            staged.queued.insert(s.key.clone(), s.queued.iter().map(pending::StagedMessage::of).collect());
        }
        for s in self.sessions.iter().filter(|s| !s.queue.is_empty()) {
            snap.prompts.insert(s.key.clone(), s.queue.iter().cloned().collect());
        }
        for (id, notes) in self.coord_queue.iter().filter(|(_, n)| !n.is_empty()) {
            if let Some(k) = key_of(&self.sessions, *id) {
                snap.coord_queue.insert(k, notes.clone());
            }
        }
        for (id, (_, items)) in self.coord_later.iter().filter(|(_, (_, i))| !i.is_empty()) {
            if let Some(k) = key_of(&self.sessions, *id) {
                snap.coord_later.insert(k, pending::store_routines(items));
            }
        }
        for (id, r) in &self.retries {
            if let (Some(k), Some(stored)) = (key_of(&self.sessions, *id), r.to_stored(crate::retry_host::now_secs())) {
                snap.retries.insert(k, stored);
            }
        }
        // Nothing queued before and nothing now: no op. Otherwise moe-io serializes, skips an unchanged text and
        // writes, in the order the calls were made, so the last snapshot always wins (card #504).
        let empty = staged.is_empty();
        if empty && self.pending_empty {
            return;
        }
        self.pending_empty = empty;
        crate::store::save_pending(&self.pending_key, staged);
        self.changes.notify(Change::Pending);
    }

    /// Puts back what a previous run left pending (once, after the sessions load). The digest
    /// held for the timer is folded into the coordinator's queue once, so it is not sent twice.
    pub fn restore_pending(&mut self) {
        let snap = crate::store::load_pending_of(&self.pending_key);
        crate::store::note_pending_saved(&self.pending_key, snap.to_json());
        self.pending_empty = snap.is_empty();
        apply_pending(&snap, &mut self.sessions, &mut self.coord_queue);
        self.restore_retries(&snap);
    }
}

/// Puts a stored snapshot back on the sessions. A digest becomes one note at the end of the
/// coordinator's queue (no timer is re-armed, so it is not sent twice).
pub fn apply_pending(snap: &pending::Snapshot, sessions: &mut crate::kept::Sessions, coord_queue: &mut HashMap<u64, Vec<String>>) {
    if snap.is_empty() {
        return;
    }
    let id_of = |sessions: &crate::kept::Sessions, key: &str| sessions.iter().find(|s| s.key == key).map(|s| s.id);
    for (key, msgs) in &snap.queued {
        if let Some(s) = sessions.iter_mut().find(|s| &s.key == key) {
            s.queued = msgs.iter().map(pending::load_message).collect();
        } else {
            tracing::warn!(key, n = msgs.len(), "pending messages for a session that no longer exists; dropped");
        }
    }
    for (key, blocks) in &snap.prompts {
        if let Some(s) = sessions.iter_mut().find(|s| &s.key == key) {
            s.queue = blocks.iter().cloned().collect();
        }
    }
    for (key, notes) in &snap.coord_queue {
        if let Some(id) = id_of(sessions, key) {
            // Copies already stored (card #694) collapse to the first one, in order.
            let q = coord_queue.entry(id).or_default();
            for n in notes {
                if !q.contains(n) {
                    q.push(n.clone());
                }
            }
        } else {
            tracing::warn!(key, "pending coordinator notices for a session that no longer exists; dropped");
        }
    }
    for (key, items) in &snap.coord_later {
        if let Some(id) = id_of(sessions, key) {
            let digest = crate::orchestra::notices::digest(&pending::load_routines(items));
            coord_queue.entry(id).or_default().push(digest);
        } else {
            tracing::warn!(key, "pending digest for a session that no longer exists; dropped");
        }
    }
    tracing::info!(queued = snap.queued.len(), notices = snap.coord_queue.len(), digests = snap.coord_later.len(), "pending queues restored");
}

impl moe_proto::SessionsRead for Host {
    fn get(&self, id: u64) -> Option<&dyn moe_proto::SessionRead> {
        self.session(id).map(|s| s as &dyn moe_proto::SessionRead)
    }

    fn by_key(&self, key: &str) -> Option<&dyn moe_proto::SessionRead> {
        self.sessions.iter().find(|s| s.key == key).map(|s| &**s as &dyn moe_proto::SessionRead)
    }

    fn all(&self) -> Box<dyn Iterator<Item = &dyn moe_proto::SessionRead> + '_> {
        Box::new(self.sessions.iter().map(|s| &**s as &dyn moe_proto::SessionRead))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use moe_acp::AgentKind;
    use moe_core::Level;

    fn session(id: u64, key: &str) -> Session {
        let mut s = Session::new(id, AgentKind::Claude, std::path::PathBuf::from("/tmp"), Level::default());
        s.key = key.into();
        s
    }

    // The store is one in-memory database per process (never the real moe.db), so tests that
    // write `pending_queues` run one at a time.
    pub(crate) static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    /// Card #694: copies of one notice already stored in `pending_queues` collapse to one when the queues load.
    #[test]
    fn stored_duplicate_notices_collapse_on_load() {
        let mut snap = pending::Snapshot::default();
        snap.coord_queue.insert("coord".into(), vec!["x".into(), "y".into(), "x".into(), "x".into()]);
        let mut sessions = vec![session(2, "coord")].into();
        let mut q = HashMap::new();
        apply_pending(&snap, &mut sessions, &mut q);
        assert_eq!(q[&2], vec!["x", "y"]);
    }

    /// Handoff test (card #353): what the owner of `pending_queues` saves, a fresh owner reloads and gets the same.
    #[test]
    fn pending_queues_save_reload_compare() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::store::with("test: no pending backup", |db| db.set_setting("pending_backup", "test"));
        let mut a = Host::new();
        a.sessions = vec![session(1, "worker"), session(2, "coord")].into();
        a.sessions[0].queued = ["one", "two", "three"].iter().map(|t| crate::session::PendingMessage::new((*t).into(), vec![], (*t == "two").then_some("note"))).collect();
        a.sessions[0].queue = [vec![serde_json::json!({"type":"text","text":"p"})]].into_iter().collect();
        a.coord_queue.insert(2, vec!["n1".into(), "n2".into()]);
        a.coord_later.insert(2, (Instant::now(), vec![Routine { key: "1".into(), line: "#1 → done".into() }]));
        a.persist_pending();
        crate::store::flush();
        let saved = pending::Snapshot::from_json(&crate::store::pending_json());

        // A restart: a new owner with the same sessions (ids differ, keys match) and nothing queued.
        let mut b = Host::new();
        b.sessions = vec![session(10, "worker"), session(20, "coord")].into();
        b.restore_pending();
        let q: Vec<_> = b.sessions[0].queued.iter().map(|m| (m.text.as_str(), m.system.as_deref())).collect();
        assert_eq!(q, [("one", None), ("two", Some("note")), ("three", None)]);
        assert_eq!(b.sessions[0].queue.len(), 1);
        let notes = &b.coord_queue[&20];
        assert_eq!(&notes[..2], ["n1", "n2"]);
        assert!(notes[2].contains("#1"), "the digest is folded into the notices: {notes:?}");
        // The reloaded owner saves back the same queued messages, prompts and notices (the digest is now a notice).
        b.persist_pending();
        crate::store::flush();
        let again = pending::Snapshot::from_json(&crate::store::pending_json());
        assert_eq!(again.queued, saved.queued);
        assert_eq!(again.prompts, saved.prompts);
        assert_eq!(again.coord_queue["coord"].len(), 3);
        // Nothing queued anywhere writes an empty snapshot, not a stale one.
        b.sessions.iter_mut().for_each(|s| {
            s.queued.clear();
            s.queue.clear();
        });
        b.coord_queue.clear();
        b.persist_pending();
        crate::store::flush();
        assert!(pending::Snapshot::from_json(&crate::store::pending_json()).is_empty());
    }

    /// Card #706, the cause of the flaky `actions_keep_the_order_they_were_made_in`: the test store is one database per process, and
    /// `pending_queues` is one row in it. A Host saves its whole snapshot, so a second Host in the same binary that saves after the
    /// first (a leftover of an earlier scenario, say) replaces the first one's queue, and a read of the row no longer finds it.
    #[test]
    fn two_hosts_on_one_key_overwrite_each_other_and_scenario_keys_keep_them_apart() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::store::with("test: no pending backup", |db| db.set_setting("pending_backup", "test"));
        let queue_of = |key: &str, text: &str| {
            let mut h = Host::new();
            h.sessions = vec![session(1, key)].into();
            h.sessions[0].queued.push(crate::session::PendingMessage::new(text.into(), vec![], None));
            h
        };
        let default_key = crate::store::pending_key();
        assert_eq!(default_key, "pending_queues", "no scenario: production's key");

        // Same key (what production has: one owner). The later save replaces the earlier: the queue "mine" is gone.
        let mut mine = queue_of("mine", "m0");
        let mut other = queue_of("other", "o0");
        mine.persist_pending();
        crate::store::flush();
        assert!(crate::store::load_pending_of(&default_key).queued.contains_key("mine"));
        other.persist_pending();
        crate::store::flush();
        let stored = crate::store::load_pending_of(&default_key);
        assert!(!stored.queued.contains_key("mine"), "the other Host's snapshot replaced it: one row for every Host");
        assert!(stored.queued.contains_key("other"));

        // A Host of another scenario has a row of its own, so the same two saves leave both queues where they were saved.
        let mut mine = queue_of("mine", "m0");
        mine.pending_key = "pending_queues#mine".into();
        let mut other = queue_of("other", "o0");
        other.pending_key = "pending_queues#other".into();
        mine.persist_pending();
        other.persist_pending();
        crate::store::flush();
        assert_eq!(crate::store::load_pending_of("pending_queues#mine").queued.keys().collect::<Vec<_>>(), ["mine"]);
        assert_eq!(crate::store::load_pending_of("pending_queues#other").queued.keys().collect::<Vec<_>>(), ["other"]);
        // Emptying one scenario's queue is not the other's business, and the dedupe is per key too.
        other.sessions[0].queued.clear();
        other.persist_pending();
        crate::store::flush();
        assert!(crate::store::load_pending_of("pending_queues#other").is_empty());
        assert!(crate::store::load_pending_of("pending_queues#mine").queued.contains_key("mine"));
        mine.sessions[0].queued.clear();
        mine.persist_pending();
        other.persist_pending();
        crate::store::flush();
    }

    /// Card #504: the save is off the UI thread, and of two back-to-back saves the second is what the database holds.
    #[test]
    fn pending_saves_run_on_moe_io_and_the_last_one_wins() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::store::with("test: no pending backup", |db| db.set_setting("pending_backup", "test"));
        let mut h = Host::new();
        h.sessions = vec![session(1, "w")].into();
        let big = moe_core::Img::new("image/png", vec![7u8; 8 << 20]);
        h.sessions[0].queued.push(crate::session::PendingMessage::new("first".into(), vec![big.clone(), big], None));
        let t = Instant::now();
        h.persist_pending();
        let ui = t.elapsed();
        assert!(ui < Duration::from_millis(50), "the UI thread only stages: {ui:?}");
        // A second save right behind the first, before the first finished.
        h.sessions[0].queued = vec![crate::session::PendingMessage::new("second".into(), vec![], None)];
        h.persist_pending();
        crate::store::flush();
        let stored = pending::Snapshot::from_json(&crate::store::pending_json());
        let texts: Vec<_> = stored.queued["w"].iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["second"]);
        // Emptying wins over both.
        h.sessions[0].queued.clear();
        h.persist_pending();
        crate::store::flush();
        assert!(pending::Snapshot::from_json(&crate::store::pending_json()).is_empty());
    }

    /// Notices the agent had read came back at each restart, one turn for each (2026-12-31).
    #[test]
    fn a_message_the_agent_read_in_its_turn_does_not_come_back_after_a_restart() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::store::with("test: no pending backup", |db| db.set_setting("pending_backup", "test"));
        let mut h = Host::new();
        h.sessions = vec![session(1, "w")].into();
        for text in ["lida", "espera"] {
            h.sessions[0].queued.push(crate::session::PendingMessage::new(text.into(), vec![], Some("note")));
        }
        h.sessions[0].queued[0].steering = true;
        h.persist_pending();
        let (mid, generation) = (h.sessions[0].queued[0].id, h.sessions[0].connection.advance());
        let read = serde_json::json!({"update": {"sessionUpdate": "_moe_steer_taken", "messageId": mid}});
        h.take_event(1, generation, moe_acp::Event::Update(read), moe_i18n::Lang::En).unwrap();
        crate::store::flush();
        let stored = pending::Snapshot::from_json(&crate::store::pending_json());
        assert_eq!(stored.queued["w"].iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["espera"]);
    }

    /// Handoff test (card #449): lease and epoch writes are awaited check-and-sets on moe-io (#314). What one owner
    /// writes (lease, heartbeat, fenced move, expiry), a fresh owner reloads and reads back identical.
    #[test]
    fn leases_save_reload_compare() {
        use std::time::Duration as D;
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let ttl = D::from_secs(600);
        let new = moe_db::NewCard { project: "/tmp/leases-test".into(), title: "lease handoff".into(), ..Default::default() };
        let id = smol::block_on(crate::store::call("test: add card", move |db| db.add_card(&new))).expect("card added");
        // Leased: epoch 1 (bumped from 0), held by the worker, the inbox card moves to building.
        let epoch = smol::block_on(crate::store::call("test: lease", move |db| db.lease(id, "worker-1", Some("moe/card"), None, ttl))).expect("leased");
        // Reload with a read connection (a fresh owner after a restart sees what the writer saved).
        crate::store::flush();
        let saved = crate::store::read("test: card", |db| db.card(id)).expect("card reloaded");
        assert_eq!((saved.lease_epoch, saved.session_key.as_deref(), saved.lane.as_str()), (epoch, Some("worker-1"), "building"));
        assert!(saved.lease_until.is_some_and(|u| u > moe_db::now()));
        // A heartbeat with the current epoch renews; a stale epoch is refused and changes nothing.
        assert_eq!(smol::block_on(crate::store::call("test: beat", move |db| db.heartbeat(id, epoch, ttl))), Some(true));
        assert_eq!(smol::block_on(crate::store::call("test: stale beat", move |db| db.heartbeat(id, epoch - 1, ttl))), Some(false));
        let again = crate::store::read("test: card", |db| db.card(id)).expect("card reloaded");
        assert_eq!((again.lease_epoch, again.session_key.clone()), (epoch, Some("worker-1".to_string())));
        // A second owner leasing bumps the epoch: the first worker's move is fenced, the new one's passes.
        let epoch2 = smol::block_on(crate::store::call("test: relet", move |db| db.lease(id, "worker-2", None, None, ttl))).expect("leased again");
        assert_eq!(epoch2, epoch + 1);
        let old = smol::block_on(crate::store::call("test: old move", move |db| db.move_card(id, "validating", Some(epoch), None)));
        assert!(old.is_none(), "the stale epoch is fenced");
        let moved = smol::block_on(crate::store::call("test: move", move |db| db.move_card(id, "validating", Some(epoch2), Some("done")))).expect("moved");
        assert_eq!((moved.lane.as_str(), moved.lease_epoch), ("validating", epoch2));
        // Expiry: a lease past its time goes back to the inbox with the epoch bumped, and reloads that way.
        let id2 = smol::block_on(crate::store::call("test: add card", move |db| db.add_card(&moe_db::NewCard { project: "/tmp/leases-test".into(), title: "expiring".into(), ..Default::default() }))).expect("card added");
        let e = smol::block_on(crate::store::call("test: lease", move |db| db.lease(id2, "worker-3", None, None, ttl))).expect("leased");
        let expired = smol::block_on(crate::store::call("test: expire", move |db| db.expire_leases(moe_db::now() + 10_000))).expect("expired");
        assert!(expired.contains(&id2));
        crate::store::flush();
        let c = crate::store::read("test: card", |db| db.card(id2)).expect("card reloaded");
        assert_eq!((c.lane.as_str(), c.lease_epoch, c.session_key, c.lease_until), ("inbox", e + 1, None, None));
    }

    /// The host builds and runs with no gpui `App`: a task on its executor, a timer and a change notification.
    #[test]
    fn host_runs_without_gpui() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::store::with("test: no pending backup", |db| db.set_setting("pending_backup", "test"));
        let mut host = Host::new();
        let mut changes = host.changes.subscribe();
        let (tx, rx) = std::sync::mpsc::channel();
        let tx2 = tx.clone();
        host.runtime.spawn(async move { tx.send("task").ok() }).detach();
        host.runtime.after(Duration::from_millis(20), move || {
            tx2.send("timer").ok();
        })
        .detach();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok("task"));
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok("timer"));
        // Driving state: a session queues a message, persisting tells the subscriber.
        host.sessions.push(session(1, "k"));
        host.sessions[0].queued.push(crate::session::PendingMessage::new("hi".into(), vec![], None));
        host.persist_pending();
        assert_eq!(changes.try_recv().ok(), Some(Change::Pending));
        assert_eq!(host.session(1).map(|s| s.queued.len()), Some(1));
        // A cancelled timer never fires, and dropping the host joins its thread.
        let (tx3, rx3) = std::sync::mpsc::channel();
        drop(host.runtime.after(Duration::from_millis(10), move || {
            tx3.send(()).ok();
        }));
        drop(host);
        assert!(rx3.recv_timeout(Duration::from_millis(100)).is_err());
    }
}
