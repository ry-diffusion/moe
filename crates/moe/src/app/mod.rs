//! Moe's state and behaviour: sessions, sending prompts, folding agent events, the
//! orchestrator's follow-ups, Backboard sync and the sessions MCP.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui::{AppContext as _, Context, Entity, FocusHandle, ListState, Subscription, Window, actions};
use gpui::component::input::{InputEvent, TextareaState};
use gpui::component::WindowExt as _;
use moe_acp::AgentKind;
use moe_core::{Img, Level};
use moe_i18n::{I18n, Lang};

use crate::session::Session;
use crate::settings::Settings;

mod cache;
mod checks;
mod connect;
mod load;
mod mcp;
mod migrate;
pub(crate) mod perm;
pub mod plugins;
mod projects;
mod queue;
mod read;
mod send;
mod sessions;
mod settings;
mod settings_write;
mod sleep;
mod board_write;
mod write;
#[cfg(test)]
pub(crate) mod characterization;
#[cfg(test)]
mod host_sessions;

use send::auto_answer;

pub use plugins::*;
pub use projects::*;
pub use sessions::*;

actions!(moe, [NewSession, NewProject, Stop, ToggleSidebar, ToggleInspector, ToggleLang, OpenFolder, AttachImage, CopyLast, OpenSettings, Quit, Hide, HideOthers, ShowAll, FocusComposer, GoBack, GoForward, RenameSession, ForkSession, ArchiveSession, DeleteSession, Minimize, Zoom, OpenLogs, OpenPluginsDir, OpenBoard, RestartMoe, ShowTerminal, ShowBrowser, ShowSide, ShowChanges, ShowDesign, ShowResources, ToggleSideArea, AskUp, AskDown, AskEnter, AskSubmit, ClearSelection, FindInChat, FindNext, FindPrev, CloseFind]);

/// Picks option N (0-based) of the question card on screen; N = option count is "Other".
#[derive(Clone, gpui::Action, PartialEq, Eq)]
#[action(namespace = moe, no_json)]
pub struct AskPick(pub usize);

/// How much of the work the chat shows (Claude's "transcript view").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranscriptView {
    Normal,
    /// Thinking stays open.
    Thinking,
    /// Thinking and every step group stay open.
    Verbose,
}

/// A git worktree of a project: its folder and branch.
#[derive(Clone, Debug, PartialEq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
}

pub struct Moe {
    pub i18n: I18n,
    pub sessions: Vec<Session>,
    pub current: Option<u64>,
    pub(crate) check_watches: Vec<crate::checks::Watch>,
    next_id: u64,
    pub composer: Entity<TextareaState>,
    pub attachments: Vec<Img>,
    /// Design frames/layers dragged into the composer (`design_ref.rs`).
    pub design_refs: crate::design_ref::Refs,
    pub agent: AgentKind,
    pub cwd: PathBuf,
    pub level: Level,
    pub sidebar_open: bool,
    pub sidebar_anim: u64,
    /// Project folders, like Claude Desktop's projects; sessions group under them by cwd.
    pub projects: Vec<PathBuf>,
    pub collapsed: HashSet<PathBuf>,
    /// Worktrees found per project (`git worktree list`), main checkout excluded.
    pub worktrees: HashMap<PathBuf, Vec<Worktree>>,
    /// Projects whose discovered worktrees are expanded.
    pub show_worktrees: HashSet<PathBuf>,
    /// Sidebar rows with hover-only actions: last hover state per (kind, id). Absent = never hovered (no slide on first paint).
    pub row_hover: HashMap<(&'static str, u64), bool>,
    pub inspector_open: bool,
    pub inspector_anim: u64,
    /// Show thinking expanded (Claude's "thinking" transcript view), not just while streaming.
    pub thinking_expanded: bool,
    /// macOS notifications and the Dock badge.
    pub notifications: bool,
    /// ntfy topic URL for phone pushes (secret, never logged); `None` = off.
    pub push_url: Option<String>,
    /// Claude's --thinking-display: summarized, highlights or omitted.
    pub thinking_display: String,
    /// Permission mode for the next new session.
    pub new_perm_mode: String,
    /// Model/effort picked before the next session exists.
    pub new_model: Option<String>,
    pub new_effort: Option<String>,
    /// Models discovered per agent (from local caches, `agy models`, or live ACP sessions).
    pub discovered_models: HashMap<AgentKind, Vec<crate::session::ModelOpt>>,
    /// Startup screen until plugins are ready.
    pub booting: bool,
    pub boot_started: Instant,
    /// Back/forward through visited sessions.
    nav: Vec<u64>,
    nav_pos: usize,
    pub view_mode: TranscriptView,
    /// Session whose title is being edited, and its input.
    pub renaming: Option<u64>,
    pub rename_input: Entity<gpui::component::input::InputState>,
    /// `AskUserQuestion`'s "Other" field (one question card waits at a time); its text lives per question in the item.
    pub ask_other: Entity<gpui::component::input::InputState>,
    /// The question card's focus, for its keys (1-9, ↑/↓, Enter, ⌘Enter).
    pub ask_focus: FocusHandle,
    /// Session whose new question card takes focus on the next render, if the composer is empty.
    pub ask_autofocus: Option<u64>,
    /// Keeps the computer awake while sessions run (`caffeinate` on macOS, execution state on Windows).
    pub keep_awake: Option<crate::platform::KeepAwake>,
    pub keep_awake_mode: crate::keep_awake::KeepAwakeMode,
    /// When the working count last dropped to zero (the guard is held 2 min past it).
    pub keep_awake_quiet_since: Option<std::time::Instant>,
    /// Working count at the last evaluation, for the menu line.
    pub keep_awake_count: usize,
    /// The last `KeepAwake::start` failed: warn once, not on every tick.
    pub keep_awake_failed: bool,
    pub show_archived: bool,
    /// Pages of 50 archived rows built in the sidebar (#326).
    pub archived_pages: usize,
    /// Scroll `max_offset` seen when the last archived page was loaded (guards against stale layout).
    pub archived_load_guard: f32,
    /// Search box at the top of the archived section, and its cached hits (#326).
    pub archived_search: Entity<gpui::component::input::InputState>,
    pub arch_search: crate::search::SbSearch,
    /// Scroll position of the sidebar's project list: lazy-loads the next archived page near the end.
    pub projects_scroll: gpui::ScrollHandle,
    /// git changes per folder: (added, removed, files).
    pub git_changes: HashMap<PathBuf, (u64, u64, usize)>,
    /// Virtualized transcript: one list row per item / tool run, plus a footer row.
    pub list: ListState,
    /// What the list was last reset for (session, thinking expanded, view mode).
    pub list_key: Option<(u64, bool, TranscriptView)>,
    /// The chat follows new output (mirrors the list's tail-follow). Scrolling up drops it (so a
    /// running turn never pulls the user back down); reaching the bottom again, sending or
    /// switching session brings it back.
    pub follow: bool,
    /// Expanded cards: (session id, item index).
    pub open: HashSet<(u64, usize)>,
    pub plugins: moe_plugins::Host,
    pub plugin_overrides: BTreeMap<String, bool>,
    plugin_approved: BTreeMap<String, Vec<String>>,
    plugin_version: u64,
    plugin_cards_version: u64,
    pub(crate) toasts: crate::toast::Toasts,
    /// Texture per image address. The `Arc<[u8]>` is kept so the address can't be reused while cached.
    textures: HashMap<usize, (Arc<[u8]>, Arc<gpui::Image>)>,
    /// Per-project orchestrator settings read from SQLite; see `cache::BoardPrefs`.
    board_prefs: std::cell::RefCell<HashMap<PathBuf, (u64, Instant, cache::BoardPrefs)>>,
    /// Inspector "Review" totals per session, keyed by a cheap transcript fingerprint.
    review_cache: std::cell::RefCell<HashMap<u64, (cache::ReviewKey, std::rc::Rc<Vec<(String, usize, usize)>>)>>,
    segments_cache: HashMap<(u64, usize), (usize, Arc<Vec<moe_core::Segment>>)>,
    /// Persistent permission rules, global and per project (card #66).
    pub perm_rules: Vec<moe_core::permrules::PermRule>,
    composer_empty: bool,
    notify_scheduled: bool,
    pub selected_sessions: HashSet<u64>,
    pub last_selected_session: Option<u64>,
    ticking: bool,
    pub focus: FocusHandle,
    _subs: Vec<Subscription>,
    /// The project whose kanban board fills the main area (orchestrator mode).
    pub board: Option<PathBuf>,
    pub board_version: u64,
    /// The in-process protocol host (ADR 0049, phase 1.3): clients attach to it, the places that change cards record into it.
    pub hub: crate::client::Hub,
    /// The board view's client and the mirror its events keep. Built on first use.
    board_client: Option<(crate::client::Transport, crate::client::BoardMirror)>,
    /// The session follower and the mirror its events keep (ADR 0049, phase 1.6). Built on first use, only with `MOE_HOST_SESSIONS`.
    session_client: Option<(crate::client::Transport, crate::client::SessionMirror)>,
    /// The client the composer and the permission buttons issue commands through.
    ui_client: Option<crate::client::Transport>,
    /// Images uploaded (or attached in the composer) that a `Send` has not picked up yet.
    blob_stash: Vec<moe_core::Img>,
    /// Cards whose linked frame moved past its linked fingerprint: the frame to compare (doc, frame).
    pub design_changed: std::collections::HashMap<i64, (String, i64)>,
    /// The "Link design" popup: the card being linked and what the design tool offered (ADR 0028).
    pub design_pick: Option<(i64, Result<Vec<crate::design_link::PickItem>, String>)>,
    pub board_lanes_scroll: gpui::ScrollHandle,
    /// Cached board cards by id (refreshed on startup and board changes) for `#<id>` hover previews.
    pub cards_by_id: Arc<HashMap<i64, moe_db::Card>>,
    /// Persona of the worker on each card (name, character line, lesson count); refreshed with the board.
    pub personas_by_card: Arc<HashMap<i64, crate::orchestra::personas::PersonaView>>,
    /// The same cards, urgent first then oldest first, sorted once when the cache is built (pollers read it every 500 ms).
    pub cards_sorted: Arc<Vec<moe_db::Card>>,
    /// Per card, rebuilt with the cache: (sent back to building, a reviewer is open). Feeds the sidebar badges.
    pub card_flags: Arc<HashMap<i64, (bool, bool)>>,
    /// Per card, rebuilt with the cache: blockers, frames and design check the board draws (no DB read per repaint).
    pub card_meta: Arc<HashMap<i64, CardMeta>>,
    /// Council decisions per project key, rebuilt with the cache.
    pub council_cache: Arc<HashMap<String, Vec<moe_db::CouncilDecision>>>,
    /// Extra isolated agent account profiles (`CLAUDE_CONFIG_DIR` / `CODEX_HOME`, ADR 0018).
    pub agent_profiles: Vec<crate::accounts::AgentProfile>,
    /// Usage limits keyed by `(agent, profile_id)` (`None` = default CLI profile).
    pub profile_limits: HashMap<(AgentKind, Option<String>), crate::limits::PlanLimits>,
    limits_fetched: Option<Instant>,
    /// A settings refresh is running on moe-io-read / when the last one was started.
    settings_inflight: bool,
    /// A board snapshot is being read on moe-io (ordered after every queued write); `board_again` asks for one more.
    pub(crate) board_inflight: bool,
    pub(crate) board_again: bool,
    /// A heartbeat + expiry job is queued on moe-io (the tick does not stack another behind it).
    pub(crate) lease_tick_inflight: bool,
    /// Bumped by every in-place edit of the cards cache, so a snapshot read before the edit is not applied over it.
    pub(crate) card_edits: u64,
    settings_refreshed: Instant,
    limits_in_flight: bool,
    /// [moe] notes waiting for a busy coordinator, per coordinator session.
    pub coord_queue: HashMap<u64, Vec<String>>,
    /// Routine notes held back for a digest (when the first one arrived, the notes), per coordinator (card #214).
    pub coord_later: HashMap<u64, (Instant, Vec<crate::orchestra::notices::Routine>)>,
    /// The last `pending_queues` text written (ADR 0038), to skip identical writes.
    pub(crate) pending_saved: String,
    /// The launch load of transcripts finished and the sessions were reattached (card #285).
    pub(crate) launched: bool,
    /// Repeated identical messages between two sessions (card #160).
    pub loop_guard: moe_core::loopguard::LoopGuard,
    /// A card is being merged (merges are serial).
    pub integrating: Option<i64>,
    /// ADR commits waiting for the integrate to release the checkout (project, card, commit).
    pub(crate) adr_deferred: Vec<(std::path::PathBuf, Option<i64>, crate::orchestra::AdrCommit)>,
    /// Autopilot's state (orchestra/autopilot.rs).
    pub autopilot: crate::orchestra::Autopilot,
    /// Consequences reports in flight and which are expanded (orchestra/consequences.rs).
    pub consequences: crate::orchestra::Consequences,
    pub council: crate::orchestra::Council,
    /// The composer starts with "/": the command list is showing.
    pub slash_open: bool,
    /// The highlighted row of that list.
    pub slash_sel: usize,
    /// Files of a folder for the "@" list, and when they were read (mention.rs); folders being read now.
    pub mention_cache: HashMap<PathBuf, (std::time::Instant, Arc<Vec<String>>)>,
    pub mention_loading: std::collections::HashSet<PathBuf>,
    /// The composer placeholder now applied (the suggestion or the default hint).
    pub placeholder: String,
    /// Each session's tile layout (chat + panes), and the side column's last size.
    pub layouts: HashMap<u64, crate::tiles::Layout>,
    pub pane_flex: f32,
    pub panels: crate::panels::Panels,
    /// Each project's icon file (discovered like Orca, remote ones cached on disk).
    pub project_icons: HashMap<PathBuf, Option<PathBuf>>,
    /// The user's display names and icons for projects (Editar projeto).
    pub project_names: BTreeMap<String, String>,
    pub custom_icons: BTreeMap<String, String>,
    /// Cached from `~/.claude/settings.json` (`idleCompaction` / `autoCompactEnabled`, defaults true).
    pub idle_compaction_enabled: bool,
    /// Sidebar conversation search input (filters active + archived sessions by title & content).
    pub sidebar_search: Entity<gpui::component::input::InputState>,
    /// In-chat ⌘F search bar state (#68).
    pub chat_find_open: bool,
    /// Cached sidebar search hits for `sb_search.query` (#284); recomputed only when the query changes.
    pub sb_search: crate::search::SbSearch,
    pub chat_find: Entity<gpui::component::input::InputState>,
    pub chat_find_matches: Vec<usize>,
    pub chat_find_idx: usize,
    pub feat_blast_radius: bool,
    pub start_figcraft: bool,
    /// Finished workers/reviewers archive themselves and come back when needed.
    pub auto_archive: bool,
    /// Show the title bar's "Slow I/O" warning when the database is slow (card #302).
    pub io_warning: bool,
    /// Whether that warning is showing now (set on the plugin tick from `iostats`).
    pub io_slow: bool,
    /// Design tab thumbnail height; None = the default.
    pub design_thumb_h: Option<f32>,
    /// Bumped on each thumbnail resize; the delayed save only runs for the latest.
    pub design_thumb_gen: u64,
    /// Agents asleep on a plan limit and until when (card #151); persisted in the db.
    pub sleeps: moe_core::sleep::Sleeps,
    pub limit_mode: moe_core::sleep::LimitMode,
    /// Appearance setting: "system", "light" or "dark".
    pub appearance: String,
    /// Sleeping agents whose limits are being checked before they wake.
    pub sleep_probing: std::collections::BTreeSet<String>,
    /// When each sleeping key was first seen asleep in this run (guard for the free-quota wake).
    pub sleep_started: std::collections::BTreeMap<String, i64>,
}

/// How the main thread answers a sessions-MCP call: now, or after work done off it.
pub enum McpStep {
    /// The reply is ready.
    Now(Result<String, String>),
    /// Slow reads (git, `df`, files) to run on the background executor. They return the closure that
    /// finishes the call back on the main thread; the reply goes out when it returns, so the caller
    /// simply waits a little longer for it.
    Background(Box<dyn FnOnce() -> McpFinish + Send>),
    /// Like `Background`, but the main-thread half only starts the work (an awaited write on moe-io) and hands
    /// back the receiver of the reply, which goes out when that work completes.
    Later(Box<dyn FnOnce() -> McpStart + Send>),
}

/// The main-thread half of a [`McpStep::Later`] call.
pub type McpStart = Box<dyn FnOnce(&mut Moe, &mut gpui::Context<Moe>) -> Result<futures::channel::oneshot::Receiver<Result<String, String>>, String> + Send>;

/// The main-thread half of a [`McpStep::Background`] call.
pub type McpFinish = Box<dyn FnOnce(&mut Moe, &mut gpui::Context<Moe>) -> Result<String, String> + Send>;

/// What a sessions-MCP call wants from the UI thread.
pub struct McpCall {
    pub req: moe_mcp::Request,
    pub reply: moe_mcp::Reply,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QueueAction {
    Edit,
    TakeBack,
    SendNow,
    Remove,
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

/// Everything one board change reads from the database, in one read-only pass:
/// the cards (urgent first, oldest first) and the batched per-card data.
#[derive(Default)]
pub struct BoardSnapshot {
    pub cards: Vec<moe_db::Card>,
    pub meta: HashMap<i64, CardMeta>,
    /// Council decisions per project key (newest first), for the board's FSD menu.
    pub council: HashMap<String, Vec<moe_db::CouncilDecision>>,
    /// Stored report revisions of the inbox and ready cards, for the consequences check of this change.
    pub revs: crate::orchestra::Revs,
    /// The persona working each card (ADR 0046), for worker rows and footers.
    pub personas: HashMap<i64, crate::orchestra::personas::PersonaView>,
}

/// One `cards` read plus three `IN` queries (events, frames, blockers) and one query per project with council decisions.
pub(super) fn load_board_snapshot() -> BoardSnapshot {
    crate::store::read("board snapshot", build_board_snapshot).unwrap_or_default()
}

/// The limits recorded for `(agent, profile_id)`; `None` profile = the default CLI account.
fn pick_limits<'a>(
    map: &'a HashMap<(AgentKind, Option<String>), crate::limits::PlanLimits>,
    agent: AgentKind,
    profile_id: Option<&str>,
) -> Option<&'a crate::limits::PlanLimits> {
    map.get(&(agent, profile_id.map(str::to_string)))
}

pub(crate) fn build_board_snapshot(db: &moe_db::Db) -> Result<BoardSnapshot, moe_db::DbError> {
    {
        let cards = db.cards(None)?;
        let ids: Vec<i64> = cards.iter().map(|c| c.id).collect();
        // Read only what the board draws (the briefs and notes in the log are kilobytes each):
        // design matches (tiny rows, matched by prefix in SQL) for the lanes that show them, and the
        // move log only for building cards, where `sent_back` reads it. Done cards load no events.
        let shown: Vec<i64> = cards.iter().filter(|c| c.lane != "inbox").map(|c| c.id).collect();
        let building: Vec<i64> = cards.iter().filter(|c| c.lane == "building").map(|c| c.id).collect();
        let mut matches = db.events_of_kind(&shown, "decision", Some(crate::design_link::MATCH))?;
        let mut moves = db.events_of_kind(&building, "move", None)?;
        let (mut frames, mut blockers) = (db.card_frames_for(&ids)?, db.open_blockers_for(&ids)?);
        let meta = cards
            .iter()
            .map(|c| {
                let matched = matches.remove(&c.id).unwrap_or_default();
                let moved = moves.remove(&c.id).unwrap_or_default();
                let m = CardMeta {
                    blockers: blockers.remove(&c.id).unwrap_or_default(),
                    frames: frames.remove(&c.id).unwrap_or_default(),
                    design_checked: c.lane != "inbox" && crate::design_link::design_checked(&matched),
                    sent_back: c.lane == "building" && crate::view::sent_back(&moved, c.note.as_deref()),
                };
                (c.id, m)
            })
            .collect();
        // Cards or not: a project with decisions and no cards still lists them.
        let mut council = HashMap::new();
        for project in db.council_projects()? {
            let list = db.council_decisions(&project)?;
            council.insert(project, list);
        }
        let revs = crate::orchestra::load_revs(db, &cards)?;
        let personas = crate::orchestra::personas::views_by_card(db)?;
        Ok(BoardSnapshot { cards, meta, council, revs, personas })
    }
}

impl Moe {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Before the first frame, like the board snapshot: later reads of settings are memory-only (ADR 0044).
        crate::store::prefill_settings();
        let boot = load_board_snapshot();
        let s = Settings::load();
        crate::push::configure(s.push_url.as_deref());
        let lang = s.lang.as_deref().and_then(Lang::from_code).unwrap_or_else(Lang::detect);
        let i18n = I18n::new(lang);
        let composer = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 12).submit_on_enter(true).placeholder(i18n.t("composer-placeholder")));
        let subs = vec![
            cx.subscribe_in(&composer, window, |this, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { shift: false, secondary } => this.submit_message(window, *secondary, cx),
                // The "/" command list follows what is typed; avoid full-window repaints on every keystroke.
                InputEvent::Change => {
                    let val = input.read(cx).value();
                    let empty = val.trim().is_empty();
                    let popup = crate::slash::popup(&val).map(|(m, _)| m);
                    let slash = popup.is_some();
                    if popup == Some('@') && !this.slash_open {
                        this.mention_refresh(cx);
                    }
                    let empty_changed = empty != this.composer_empty;
                    this.composer_empty = empty;
                    let slash_changed = slash || this.slash_open;
                    if slash_changed {
                        this.slash_open = slash;
                        this.slash_sel = 0;
                    }
                    if empty_changed || slash_changed {
                        cx.notify();
                    }
                }
                _ => {}
            }),
        ];
        let side_placeholder = i18n.t("side-placeholder");
        let ask_placeholder = i18n.t("ask-other-placeholder");
        let sb_search_ph = i18n.t("search-sidebar-ph");
        let arch_search_ph = i18n.t("search-archived-ph");
        let chat_find_ph = i18n.t("search-chat-ph");
        // Tests load no plugins: they would open the user's database (card #343).
        #[cfg(test)]
        let (builtin_dir, user_dir) = (PathBuf::from("/nonexistent/moe-test-plugins"), PathBuf::from("/nonexistent/moe-test-plugins"));
        #[cfg(not(test))]
        let (builtin_dir, user_dir) = (builtin_plugins_dir(), moe_plugins::plugins_dir());
        let plugins = moe_plugins::Host::start(&builtin_dir, &user_dir, &s.plugins, &s.plugin_approved, lang.code());
        let cwd = s.cwd.clone().filter(|p| p.is_dir()).unwrap_or_else(moe_db::home_dir);
        let mut me = Moe {
            i18n,
            sessions: vec![],
            current: None,
            check_watches: crate::checks::load(),
            next_id: 1,
            composer,
            attachments: vec![],
            design_refs: crate::design_ref::Refs::default(),
            agent: s.agent.as_deref().and_then(AgentKind::from_code).unwrap_or(AgentKind::Claude),
            cwd,
            level: s.level.as_deref().and_then(|l| Level::ALL.into_iter().find(|x| x.code() == l)).unwrap_or_default(),
            sidebar_open: s.sidebar.unwrap_or(true),
            sidebar_anim: 0,
            projects: s.projects.clone(),
            collapsed: s.collapsed.iter().cloned().collect(),
            worktrees: HashMap::new(),
            show_worktrees: HashSet::new(),
            row_hover: HashMap::new(),
            inspector_open: s.inspector.unwrap_or(true),
            inspector_anim: 0,
            thinking_expanded: s.thinking.unwrap_or(false),
            notifications: s.notifications.unwrap_or(true),
            push_url: s.push_url.clone().filter(|u| crate::push::valid_url(u).is_ok()),
            thinking_display: s.thinking_display.clone().unwrap_or_else(|| "summarized".into()),
            new_model: None,
            new_perm_mode: s.perm_mode.clone().unwrap_or_else(|| "default".into()),
            new_effort: None,
            discovered_models: HashMap::new(),
            booting: true,
            boot_started: Instant::now(),
            nav: vec![],
            nav_pos: 0,
            view_mode: TranscriptView::Normal,
            renaming: None,
            rename_input: cx.new(|cx| gpui::component::input::InputState::new(window, cx)),
            ask_other: cx.new(|cx| gpui::component::input::InputState::new(window, cx).placeholder(ask_placeholder)),
            ask_focus: cx.focus_handle(),
            ask_autofocus: None,
            keep_awake: None,
            keep_awake_mode: s.keep_awake.unwrap_or_default(),
            keep_awake_quiet_since: None,
            keep_awake_count: 0,
            keep_awake_failed: false,
            show_archived: false,
            archived_pages: 1,
            archived_load_guard: 0.,
            archived_search: cx.new(|cx| gpui::component::input::InputState::new(window, cx).placeholder(arch_search_ph)),
            arch_search: crate::search::SbSearch::default(),
            projects_scroll: gpui::ScrollHandle::new(),
            git_changes: HashMap::new(),
            list: ListState::new(0, gpui::ListAlignment::Top, gpui::px(600.)),
            list_key: None,
            follow: true,
            open: HashSet::new(),
            plugins,
            plugin_overrides: s.plugins.clone(),
            plugin_approved: s.plugin_approved.clone(),
            plugin_version: 0,
            plugin_cards_version: 0,
            toasts: crate::toast::Toasts::default(),
            textures: HashMap::new(),
            review_cache: std::cell::RefCell::default(),
            board_prefs: std::cell::RefCell::default(),
            segments_cache: HashMap::new(),
            perm_rules: perm::load_rules(),
            composer_empty: true,
            notify_scheduled: false,
            selected_sessions: HashSet::new(),
            last_selected_session: None,
            ticking: false,
            focus: cx.focus_handle(),
            _subs: subs,
            board: None,
            design_changed: std::collections::HashMap::new(),
            design_pick: None,
            board_version: 0,
            hub: crate::client::Hub::default(),
            board_client: None,
            session_client: None,
            ui_client: None,
            blob_stash: Vec::new(),
            board_lanes_scroll: gpui::ScrollHandle::new(),
            cards_by_id: Arc::new(boot.cards.iter().map(|c| (c.id, c.clone())).collect()),
            personas_by_card: Arc::default(),
            cards_sorted: Arc::new(cache::sorted_cards(boot.cards.iter().cloned())),
            card_flags: Arc::default(),
            card_meta: Arc::new(boot.meta),
            council_cache: Arc::new(boot.council),
            agent_profiles: crate::accounts::load_profiles(),
            profile_limits: HashMap::new(),
            limits_fetched: None,
            settings_inflight: false,
            board_inflight: false,
            board_again: false,
            lease_tick_inflight: false,
            card_edits: 0,
            settings_refreshed: Instant::now(),
            limits_in_flight: false,
            coord_queue: HashMap::new(),
            coord_later: HashMap::new(),
            pending_saved: String::new(),
            launched: false,
            loop_guard: moe_core::loopguard::LoopGuard::default(),
            integrating: None,
            adr_deferred: Vec::new(),
            autopilot: crate::orchestra::Autopilot::default(),
            consequences: crate::orchestra::Consequences::default(),
            council: crate::orchestra::Council::default(),
            slash_open: false,
            slash_sel: 0,
            mention_cache: HashMap::new(),
            mention_loading: std::collections::HashSet::new(),
            placeholder: String::new(),
            layouts: HashMap::new(),
            pane_flex: crate::store::read("pane flex", |db| db.setting("pane_flex")).flatten().and_then(|v| v.parse().ok()).unwrap_or(0.8),
            panels: crate::panels::Panels::new(window, cx, side_placeholder),
            project_icons: HashMap::new(),
            project_names: s.names.clone(),
            custom_icons: s.icons.clone(),
            idle_compaction_enabled: crate::session::idle_compaction_enabled(),
            sidebar_search: cx.new(|cx| gpui::component::input::InputState::new(window, cx).placeholder(sb_search_ph)),
            chat_find_open: false,
            chat_find: cx.new(|cx| gpui::component::input::InputState::new(window, cx).placeholder(chat_find_ph)),
            chat_find_matches: vec![],
            sb_search: crate::search::SbSearch::default(),
            chat_find_idx: 0,
            feat_blast_radius: s.feat_blast_radius.unwrap_or(true),
            start_figcraft: s.start_figcraft.unwrap_or(false),
            auto_archive: s.auto_archive.unwrap_or(true),
            io_warning: s.io_warning.unwrap_or(false),
            io_slow: false,
            design_thumb_h: s.design_thumb_h,
            design_thumb_gen: 0,
            sleeps: crate::store::read("load sleeps", |db| db.setting("sleeps")).flatten().map_or_default(|t| moe_core::sleep::Sleeps::from_json(&t)),
            limit_mode: moe_core::sleep::LimitMode::from_code(s.limit_mode.as_deref()),
            appearance: s.appearance.clone().unwrap_or_else(|| "system".into()),
            sleep_probing: std::collections::BTreeSet::default(),
            sleep_started: std::collections::BTreeMap::default(),
        };
        me.add_project(me.cwd.clone(), cx);
        me.start_design_watch(cx);
        if me.start_figcraft {
            // Hidden FigCraft for the Design tab; a no-op when it isn't installed or already runs.
            let roots = me.projects.clone();
            std::thread::Builder::new().name("moe-figcraft-start".into()).spawn(move || {
                moe_figcraft::start_app(&roots);
            }).expect("thread spawn");
        }
        // Sessions from earlier launches, newest first; they reconnect (and resume) on the next message.
        let mut n = me.next_id;
        let saved = crate::store::load_rows(|| {
            n += 1;
            n - 1
        });
        me.next_id = n;
        // Already in the user's drag order, newest first among the rest.
        me.sessions = saved;
        me.restore_cuts();
        me.restore_pending();
        // Transcripts load in the background; when they are in, agents that kept running under
        // their holders are reattached, interrupted work resumes and the restored queues go out.
        me.load_transcripts_at_launch(cx);
        let subs2 = cx.subscribe_in(&me.rename_input, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => this.finish_rename(cx),
            InputEvent::Blur => this.finish_rename(cx),
            _ => {}
        });
        me._subs.push(subs2);
        let subs3 = cx.subscribe_in(&me.ask_other, window, |this, input, ev: &InputEvent, window, cx| {
            let Some((sid, idx)) = this.pending_ask() else { return };
            match ev {
                InputEvent::PressEnter { .. } => this.ask(sid, idx, window, cx, moe_core::Permission::next),
                InputEvent::Change => {
                    let text = input.read(cx).value().to_string();
                    this.ask(sid, idx, window, cx, |p| {
                        p.set_other(p.page, &text);
                        false
                    });
                }
                _ => {}
            }
        });
        me._subs.push(subs3);
        for p in me.projects.clone() {
            me.discover_worktrees(p, cx);
        }
        me.start_mcp_listener(cx);
        me.start_check_monitor(cx);
        // Plugins run on their own thread: pick up what they asked for and repaint when they drew.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this.update(cx, Moe::pump_plugins).is_err() {
                    break;
                }
            }
        })
        .detach();
        // macOS switched light/dark while Moe is open: follow it (apply_theme keeps a forced mode).
        me._subs.push(cx.observe_window_appearance(window, |_, window, cx| crate::theme::apply_theme(Some(window), cx)));
        // Side chat and browser address bar: Enter sends / loads.
        let (side_in, web_in) = (me.panels.side_input.clone(), me.panels.web_url.clone());
        me._subs.push(cx.subscribe_in(&side_in, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = ev {
                this.side_send(window, cx);
            }
        }));
        me._subs.push(cx.subscribe_in(&web_in, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.web_go(cx);
            }
        }));
        let sb_search = me.sidebar_search.clone();
        me._subs.push(cx.subscribe_in(&sb_search, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.sidebar_search_changed(cx);
            }
        }));
        let arch_in = me.archived_search.clone();
        me._subs.push(cx.subscribe_in(&arch_in, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.archived_pages = 1;
                this.archived_load_guard = 0.;
                this.archived_search_changed(cx);
            }
        }));
        let cf_in = me.chat_find.clone();
        me._subs.push(cx.subscribe_in(&cf_in, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => this.recompute_chat_find(true, cx),
            InputEvent::PressEnter { shift, .. } => this.step_chat_find(!shift, cx),
            _ => {}
        }));
        // Autopilot waits for a quiet window: note every keystroke.
        me._subs.push(cx.observe_keystrokes(|this, _, _, _| this.autopilot.last_input = Some(std::time::Instant::now())));
        me.keep_awake_tick();
        // Orchestrator rails: renew active workers' leases, expire silent ones.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(60)).await;
                if this.update(cx, Moe::leases_tick).is_err() {
                    break;
                }
            }
        })
        .detach();
        // Discover real model lists for Codex (local cache) and Antigravity (`agy models`) off the UI thread.
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let mut map = HashMap::new();
                    let codex = crate::session::codex_cached_models();
                    if !codex.is_empty() {
                        map.insert(AgentKind::Codex, codex);
                    }
                    let agy = crate::session::discover_agy_models();
                    if !agy.is_empty() {
                        map.insert(AgentKind::Agy, agy);
                    }
                    map
                })
                .await;
            if !found.is_empty() {
                let _ = this.update(cx, |this, cx| {
                    for (agent, models) in found {
                        this.discovered_models.entry(agent).or_insert_with(|| models.clone());
                        for s in &mut this.sessions {
                            if s.agent == agent && crate::session::is_placeholder_models(&s.models) {
                                s.models.clone_from(&models);
                            }
                        }
                    }
                    this.board_version += 1;
                    cx.notify();
                });
            }
        })
        .detach();
        let composer = me.composer.clone();
        cx.defer_in(window, move |_, window, cx| composer.update(cx, |s, cx| s.focus(window, cx)));
        me
    }

    /// Extra env vars for spawning an agent under `profile_id` (`CLAUDE_CONFIG_DIR` / `CODEX_HOME`).
    pub fn profile_env(&self, agent: AgentKind, profile_id: Option<&str>) -> Vec<(String, String)> {
        let Some(pid) = profile_id else { return vec![] };
        self.agent_profiles
            .iter()
            .find(|p| p.id == pid && p.agent_kind() == Some(agent))
            .and_then(crate::accounts::AgentProfile::env_pair)
            .into_iter()
            .collect()
    }

    /// Display label for `profile_id`, if it refers to an extra profile of `agent`.
    pub fn profile_label(&self, agent: AgentKind, profile_id: Option<&str>) -> Option<String> {
        let pid = profile_id?;
        self.agent_profiles
            .iter()
            .find(|p| p.id == pid && p.agent_kind() == Some(agent))
            .map(|p| p.label.clone())
    }

    /// Returns the known usage limits for `(agent, profile_id)`.
    pub fn limits_for(&self, agent: AgentKind, profile_id: Option<&str>) -> Option<&crate::limits::PlanLimits> {
        pick_limits(&self.profile_limits, agent, profile_id)
    }

    /// Adds a new isolated account profile for `agent`, saves it, and launches the CLI login flow.
    pub fn add_agent_profile(&mut self, agent: AgentKind, cx: &mut Context<Self>) {
        let Some(profile) = crate::accounts::create_profile(agent, &self.agent_profiles, None) else { return };
        if let Err(e) = crate::accounts::launch_profile_login(&profile) {
            tracing::warn!(profile = %profile.id, error = %e, "could not launch profile login");
        }
        self.agent_profiles.push(profile);
        crate::accounts::save_profiles(&self.agent_profiles);
        self.limits_fetched = None;
        cx.notify();
    }

    /// Removes an extra profile from Moe's list (leaves files on disk untouched for safety).
    pub fn remove_agent_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        self.agent_profiles.retain(|p| p.id != id);
        crate::accounts::save_profiles(&self.agent_profiles);
        self.profile_limits.retain(|(_, pid), _| pid.as_deref() != Some(id));
        cx.notify();
    }

    /// Opens the in-chat ⌘F search bar and focuses its input (#68).
    pub fn open_chat_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_find_open = true;
        self.chat_find.update(cx, |s, cx| s.focus(window, cx));
        self.recompute_chat_find(true, cx);
        cx.notify();
    }

    pub fn close_chat_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.chat_find_open {
            return;
        }
        self.chat_find_open = false;
        self.chat_find_matches.clear();
        self.chat_find_idx = 0;
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// The sidebar query changed: drop stale hits at once when it empties (frees the memory), otherwise
    /// debounce 150 ms and search once. A generation id discards results of superseded queries.
    pub fn sidebar_search_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.sidebar_search.read(cx).value().trim().to_string();
        let Some(generation) = self.sb_search.begin(&query) else {
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            // UI thread: refresh only the changed session snapshots (Arc'd texts), then hand them off.
            let Ok(Some(snaps)) = this.update(cx, |this, _| {
                if this.sb_search.generation != generation {
                    return None;
                }
                let mut snaps = std::mem::take(&mut this.sb_search.snaps);
                crate::search::refresh_snapshots(&mut snaps, this.sessions.iter());
                Some(snaps)
            }) else {
                return;
            };
            let q = query.clone();
            let (hits, snaps) = cx
                .background_spawn(async move {
                    let hits = crate::search::search_snapshots(&snaps, &q, 40);
                    (hits, snaps)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Keep the snapshot only while the search is still open.
                if this.sb_search.generation == generation || !this.sidebar_search.read(cx).value().trim().is_empty() {
                    this.sb_search.snaps = snaps;
                }
                if this.sb_search.apply(generation, query, hits) {
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Same as `sidebar_search_changed`, scoped to archived sessions (#326): only their snapshots are
    /// kept, and the hits are not capped at 40 because the list renders lazily.
    pub fn archived_search_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.archived_search.read(cx).value().trim().to_string();
        let Some(generation) = self.arch_search.begin(&query) else {
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let Ok(Some(snaps)) = this.update(cx, |this, _| {
                if this.arch_search.generation != generation {
                    return None;
                }
                let mut snaps = std::mem::take(&mut this.arch_search.snaps);
                crate::search::refresh_snapshots(&mut snaps, this.sessions.iter().filter(|s| s.archived));
                Some(snaps)
            }) else {
                return;
            };
            let q = query.clone();
            let (hits, snaps) = cx
                .background_spawn(async move {
                    let hits = crate::search::search_snapshots(&snaps, &q, usize::MAX);
                    (hits, snaps)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.arch_search.generation == generation || !this.archived_search.read(cx).value().trim().is_empty() {
                    this.arch_search.snaps = snaps;
                }
                if this.arch_search.apply(generation, query, hits) {
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn recompute_chat_find(&mut self, jump_first: bool, cx: &mut Context<Self>) {
        let query = self.chat_find.read(cx).value().to_string();
        let matches = self
            .cur()
            .map_or_default(|s| {
                let rows = crate::view::transcript_rows(&s.t.items);
                crate::search::matching_rows(&s.t.items, &rows, &query)
            });
        self.chat_find_matches = matches;
        if self.chat_find_matches.is_empty() {
            self.chat_find_idx = 0;
        } else if jump_first || self.chat_find_idx >= self.chat_find_matches.len() {
            self.chat_find_idx = 0;
            let row = self.chat_find_matches[0];
            self.follow = false;
            self.list.scroll_to_reveal_item(row);
        }
        cx.notify();
    }

    pub fn step_chat_find(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.chat_find_open {
            return;
        }
        if self.chat_find_matches.is_empty() {
            self.recompute_chat_find(true, cx);
            return;
        }
        let len = self.chat_find_matches.len();
        self.chat_find_idx = if forward { (self.chat_find_idx + 1) % len } else { (self.chat_find_idx + len - 1) % len };
        let row = self.chat_find_matches[self.chat_find_idx];
        self.follow = false;
        self.list.scroll_to_reveal_item(row);
        cx.notify();
    }

    /// Opens a session from sidebar/global search and jumps straight to the first match (#68).
    pub fn open_search_hit(&mut self, sid: u64, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.board = None;
        self.select(sid, cx);
        if !query.trim().is_empty() {
            self.chat_find_open = true;
            self.chat_find.update(cx, |s, cx| s.set_value(query, window, cx));
            self.recompute_chat_find(true, cx);
        }
        cx.notify();
    }

    /// Each engine's first listed model (the default a worker gets on that engine).
    pub fn first_model_by_agent(&self) -> std::collections::HashMap<AgentKind, String> {
        AgentKind::ALL.into_iter().filter_map(|a| self.models_for(a).into_iter().next().map(|m| (a, m.id))).collect()
    }

    /// Best known model list for `agent`: live/discovered models first, built-in fallback last.
    pub fn models_for(&self, agent: AgentKind) -> Vec<crate::session::ModelOpt> {
        #[cfg(test)]
        MODELS_FOR_CALLS.with(|c| c.set(c.get() + 1));
        if let Some(m) = self.discovered_models.get(&agent)
            && !crate::session::is_placeholder_models(m)
        {
            return m.clone();
        }
        if let Some(s) = self.sessions.iter().find(|s| s.agent == agent && !crate::session::is_placeholder_models(&s.models)) {
            return s.models.clone();
        }
        crate::session::default_models(agent)
    }
}

// Test-only: how many times `models_for` ran on this thread (card #352: rendering must not call it).
#[cfg(test)]
thread_local! {
    pub(crate) static MODELS_FOR_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Keys that get a token at launch: `(key, archived, holder_alive)`, excluding archived sessions and
/// agents still running under a holder started before tokens (they keep the by-key fallback).
/// Sessions whose agent is not running get their token at launch, so a bare key stops proving them
/// (card #287). A session whose holder kept running across the upgrade still has the old
/// `MOE_SESSION` env and no `MOE_TOKEN`: it stays tokenless, and keeps its real role by key, until
/// its next connect mints one and restarts the holder with it.
pub(crate) fn startup_token_keys<'a>(rows: &[(&'a str, bool, bool)]) -> Vec<&'a str> {
    rows.iter().filter(|(_, archived, alive)| !archived && !alive).map(|(k, _, _)| *k).collect()
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;
    use moe_db::{CardFrame, Db, NewCard};

    fn new(db: &Db, title: &str) -> i64 {
        db.add_card(&NewCard { project: "/p".into(), title: title.into(), ..Default::default() }).unwrap()
    }

    /// Every rebuild shows the last change: no card state older than the DB (the cache is rebuilt from scratch).
    #[test]
    fn a_rebuilt_snapshot_never_shows_a_state_older_than_the_last_change() {
        let mut db = Db::memory().unwrap();
        let (a, b) = (new(&db, "a"), new(&db, "b"));
        let snap = build_board_snapshot(&db).unwrap();
        assert!(snap.meta[&b].blockers.is_empty() && snap.meta[&a].frames.is_empty() && !snap.meta[&a].design_checked);
        assert_eq!(snap.cards.iter().map(|c| c.id).collect::<Vec<_>>(), vec![a, b]);

        db.set_card_deps(b, &[a]).unwrap();
        db.link_frame(&CardFrame { card_id: a, doc: "d".into(), frame: 1, name: "f".into(), page: "p".into(), revision: 3, linked_at: 0 }).unwrap();
        db.move_card(a, "building", None, Some("n")).unwrap();
        db.log(a, "decision", crate::design_link::MATCH).unwrap();
        db.add_council_decision(0, "/p", "q", "A) x", "r").unwrap();
        let snap = build_board_snapshot(&db).unwrap();
        assert_eq!(snap.meta[&b].blockers, vec![(a, "building".to_string())]);
        assert_eq!(snap.meta[&a].frames.len(), 1);
        assert!(snap.meta[&a].design_checked, "a checked design in a building card");
        assert_eq!(snap.council["/p"].len(), 1, "a project with a decision and no card still lists it");
        assert_eq!(snap.cards.iter().find(|c| c.id == a).unwrap().lane, "building");

        db.move_card(a, "done", None, None).unwrap();
        db.overturn_council_decision(snap.council["/p"][0].id).unwrap();
        let snap = build_board_snapshot(&db).unwrap();
        assert!(snap.meta[&a].design_checked, "a done card keeps its design check");
        assert!(snap.meta[&b].blockers.is_empty(), "a done dependency unblocks");
        assert!(snap.council["/p"][0].overturned);
    }

    /// The snapshot reads only the events the board draws: a done card's move log is not loaded,
    /// a building card's last move still decides `sent_back`, and long unrelated events are skipped.
    #[test]
    fn the_snapshot_reads_only_the_events_the_board_draws() {
        let db = Db::memory().unwrap();
        let (live, done, inbox) = (new(&db, "live"), new(&db, "done"), new(&db, "inbox"));
        for id in [live, done] {
            db.move_card(id, "building", None, Some("n")).unwrap();
            db.log(id, "decision", &format!("{} Home", crate::design_link::MATCH)).unwrap();
            db.log(id, "decision", &"long brief ".repeat(500)).unwrap();
        }
        db.move_card(live, "validating", None, None).unwrap();
        db.move_card(live, "building", None, Some("gates failed: x")).unwrap();
        db.move_card(done, "validating", None, None).unwrap();
        db.move_card(done, "building", None, Some("gates failed: x")).unwrap();
        db.move_card(done, "done", None, None).unwrap();
        db.log(inbox, "decision", &format!("{} Home", crate::design_link::MATCH)).unwrap();

        let snap = build_board_snapshot(&db).unwrap();
        assert!(snap.meta[&live].sent_back && snap.meta[&live].design_checked);
        assert!(!snap.meta[&done].sent_back, "done cards read no move log");
        assert!(snap.meta[&done].design_checked);
        assert!(!snap.meta[&inbox].design_checked);

        let ids = [live, done];
        let m = db.events_of_kind(&ids, "move", None).unwrap();
        assert!(m[&live].iter().all(|e| e.kind == "move"));
        let d = db.events_of_kind(&ids, "decision", Some(crate::design_link::MATCH)).unwrap();
        assert_eq!(d[&live].len(), 1, "only the match decision, not the long brief");
    }

    /// Manual timing on a copy of a real database: `MOE_SNAPSHOT_DB=/path/copy.db cargo test -p moe snapshot_timing -- --ignored --nocapture`.
    #[test]
    #[ignore = "manual timing on a real database copy"]
    fn snapshot_timing() {
        let path = std::env::var("MOE_SNAPSHOT_DB").expect("MOE_SNAPSHOT_DB");
        let db = Db::open_read_only(std::path::Path::new(&path)).unwrap();
        for round in 0..3 {
            let t = std::time::Instant::now();
            let cards = db.cards(None).unwrap();
            let ids: Vec<i64> = cards.iter().map(|c| c.id).collect();
            let all = db.events_for(&ids).unwrap();
            let old = t.elapsed();
            let t = std::time::Instant::now();
            let snap = build_board_snapshot(&db).unwrap();
            println!("round {round}: old events read {old:?} ({} cards, {} events); new snapshot {:?} ({} cards)", ids.len(), all.values().map(Vec::len).sum::<usize>(), t.elapsed(), snap.cards.len());
        }
    }
}

#[cfg(test)]
mod limits_pick_tests {
    use super::*;
    use crate::limits::{LimitWindow, PlanLimits};

    fn hot() -> PlanLimits {
        PlanLimits { five_hour: Some(LimitWindow { utilization: 0.95, resets_at: None, status: None }), ..Default::default() }
    }

    /// A profile-B session near its cap is judged by profile B's limits, not the default account's (card #295).
    #[test]
    fn idle_compaction_uses_the_sessions_own_profile_limits() {
        let mut map = HashMap::new();
        map.insert((AgentKind::Claude, None), PlanLimits::default());
        map.insert((AgentKind::Claude, Some("b".to_string())), hot());
        assert!(pick_limits(&map, AgentKind::Claude, None).is_some_and(|l| !l.near_limit()));
        assert!(pick_limits(&map, AgentKind::Claude, Some("b")).is_some_and(PlanLimits::near_limit));
        assert!(pick_limits(&map, AgentKind::Claude, Some("c")).is_none());
    }
}
