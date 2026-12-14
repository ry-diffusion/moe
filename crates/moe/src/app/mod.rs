//! Moe's state and behaviour: sessions, sending prompts, folding agent events, the
//! orchestrator's follow-ups, Backboard sync and the sessions MCP.

use std::collections::{HashMap, HashSet};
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

pub(crate) use moe_host::edit::{AskEdit, Edited, SessionEdit};
#[cfg(test)]
use moe_host::session::Session;
use moe_host::settings::Settings;

mod cache;
mod checks;
pub(crate) mod watchers;
mod connect;
mod group;
pub(crate) mod exits;
mod host_changes;
mod host_door;
mod last_view;
mod load;
mod optimistic;
pub mod mirror;
mod mcp;
mod migrate;
pub(crate) mod perm;
pub mod plugins;
mod projects;
mod queue;
mod read;
mod retry;
mod send;
mod sessions;
mod settings;
mod settings_write;
mod sleep;
pub(crate) mod tabs;
pub(crate) use tabs::enabled as tabs_enabled;
/// The setting that holds the back/forward history across restarts.
const NAV_KEY: &str = "nav_history";
/// The setting that holds the screen and scroll position to come back to at launch (card #625).
const LAST_VIEW_KEY: &str = "last_view";

mod board_write;
mod write;
#[cfg(test)]
pub(crate) mod characterization;
#[cfg(test)]
mod host_sessions;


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

pub struct Moe {
    pub i18n: I18n,
    /// The host's state and runtime (card #353): sessions, queues, notices. No GPUI inside.
    /// The mailbox of the Host's own thread (card #502, ADR 0055): the shell never holds the Host.
    pub(in crate::app) host: moe_host::actor::HostHandle,
    /// What the Host's background work parked for the shell (card #509): taken here, never through the mailbox.
    done: Arc<std::sync::Mutex<moe_host::work::Done>>,
    /// Owns the Host's thread; dropped with the app.
    _host_actor: moe_host::actor::HostActor,
    /// The sessions as the actor last published them: what a render reads, with no wait.
    pub(in crate::app) snap: Arc<moe_host::actor::Snapshot>,
    /// The session the user just picked, `(token, id)`, shown until a snapshot with that token lands (card #510): a click never waits for the actor.
    pub(in crate::app) current_pending: std::cell::Cell<Option<(u64, Option<u64>)>>,
    pub(in crate::app) current_seq: u64,
    /// Session edits shown before the Host answered (card #536), and the sessions with them laid over the snapshot.
    pub(in crate::app) opt_pending: Vec<(u64, optimistic::Opt)>,
    pub(in crate::app) opt_view: Option<optimistic::Overlaid>,
    pub(in crate::app) opt_seq: u64,
    /// The plugin host's shared state, taken once at start (its own lock, not the mailbox).
    /// What the settings, projects and plugin views read instead of `host` (ADR 0055, card #461).
    pub mirror: moe_ui::mirror::ShellMirror,
    pub composer: Entity<TextareaState>,
    pub attachments: Vec<Img>,
    /// Files and folders attached by path, shown as chips (card #493); sent as `resource_link`s.
    pub files: Vec<moe_core::FileRef>,
    /// Design frames/layers dragged into the composer (`design_ref.rs`).
    pub design_refs: crate::design_ref::Refs,
    /// The chibis (card #626): one live view per place, and what each session was doing last render.
    pub(crate) avatars: crate::view::avatars::Avatars,
    pub agent: AgentKind,
    pub cwd: PathBuf,
    pub level: Level,
    pub sidebar_open: bool,
    pub sidebar_anim: u64,
    pub collapsed: HashSet<PathBuf>,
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
    /// The embedded daemon's listener controller (card #546), made the first time Settings needs it. Off at every start.
    pub(crate) remote: std::cell::OnceCell<Result<Arc<moe_daemon::remote::Remote>, String>>,
    /// Claude's --thinking-display: summarized, highlights or omitted.
    /// Permission mode for the next new session.
    pub new_perm_mode: String,
    /// The last (typed text, popup open) posted to the Host: it is posted again only when it changes (card #533).
    pub(crate) window_quiet_sent: Option<(bool, bool)>,
    /// Model/effort picked before the next session exists.
    pub new_model: Option<String>,
    pub new_effort: Option<String>,
    /// Models discovered per agent (from local caches, `agy models`, or live ACP sessions).
    /// Startup screen until plugins are ready.
    pub booting: bool,
    pub boot_started: Instant,
    /// Back/forward through the screens visited: sessions, boards and the new chat (card #450).
    pub(crate) nav: moe_ui::nav::Nav,
    /// The window's tab (card #647) and the screen each tab last showed, so switching back lands where the reader left.
    pub(crate) tab: moe_ui::tab::MainTab,
    pub(crate) tab_screens: HashMap<moe_ui::tab::MainTab, moe_ui::nav::Screen>,
    /// The message a group-chat reply quotes, until it is sent or dropped (card #647).
    /// The members list at the right of a group chat is shown (it folds away with the inspector's toggle).
    pub(crate) members_open: bool,
    pub(crate) reply_to: Option<crate::view::group_chat::ReplyTo>,
    /// The screen and scroll of the last run, waiting for the launch load to finish before it is shown (card #625).
    pub(crate) restore_view: Option<moe_ui::last_view::LastView>,
    /// Scroll to apply once the restored session's rows are built (the key it belongs to, and the mark).
    pub(crate) restore_scroll: Option<(u64, moe_ui::last_view::ScrollMark)>,
    /// Where the chat on screen is scrolled now, and whether a debounced write of it is already scheduled.
    pub(crate) scroll_mark: Option<(String, moe_ui::last_view::ScrollMark)>,
    pub(crate) scroll_save_pending: bool,
    pub view_mode: TranscriptView,
    /// The "what do you want to create?" screen, while it is open (card #624).
    /// Whether the project view shows gates, workers and pickers (card #624); off, it speaks in plain words.
    pub(crate) board_details: bool,
    pub create_input: Entity<TextareaState>,
    pub(crate) create: Option<crate::create::CreateFlow>,
    /// Session whose title is being edited, and its input.
    pub renaming: Option<u64>,
    pub rename_input: Entity<gpui::component::input::InputState>,
    /// `AskUserQuestion`'s "Other" field (one question card waits at a time); its text lives per question in the item.
    pub ask_other: Entity<gpui::component::input::InputState>,
    /// The question card's focus, for its keys (1-9, ↑/↓, Enter, ⌘Enter).
    pub ask_focus: FocusHandle,
    /// Session whose new question card takes focus on the next render, if the composer is empty.
    pub ask_autofocus: Option<u64>,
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
    /// Where the list's rows came from last time (the mirror's window or the session's own items) and the item index its first row
    /// started at: a switch of source resets the list, an older page entering the mirror's window splices rows in before the first one.
    pub list_head: (bool, usize),
    /// The transcript revision the chat list last drew (card #645).
    pub list_rev: u64,
    /// Chat rows that just arrived live ((session, first item) → when): only these enter with a rise (card #620). A row the list
    /// builds because it was scrolled into view is not here, so scrolling never animates.
    /// Rows (a tool card, a thought) the user just opened or closed ((session, index) → when): they keep their reveal wrapper for
    /// `ENTER_WINDOW` so the height can animate; one that is merely open (scrolled into view) is drawn plain.
    pub toggled: HashMap<(u64, usize), std::time::Instant>,
    pub fresh_rows: std::cell::RefCell<HashMap<(u64, usize), std::time::Instant>>,
    /// Card #621: the answers being revealed at a smooth pace (on by default; `MOE_STREAM_REVEAL=0` turns it off), and whether another frame is wanted.
    pub reveals: std::cell::RefCell<HashMap<(u64, usize), crate::view::reveal::Reveal>>,
    /// The newest participant reply (`Item::BotReply`) each chat has shown: one past it is new and is revealed, the ones up to it are drawn whole (card #647).
    pub reveal_replies: std::cell::RefCell<HashMap<u64, usize>>,
    pub reveal_on: bool,
    /// Tests drive the reveal's clock by hand (real time is how long a debug render took).
    pub reveal_clock: std::cell::Cell<Option<std::time::Instant>>,
    pub reveal_pending: std::cell::Cell<bool>,
    /// Rows that were a queued bubble a frame before (card #648): they fade from the queued look to a normal message instead of rising.
    pub dequeued_rows: std::cell::RefCell<HashMap<(u64, usize), std::time::Instant>>,
    /// How many of your messages each session had queued at the last frame.
    pub queued_seen: std::cell::RefCell<HashMap<u64, usize>>,
    /// The chat follows new output (mirrors the list's tail-follow). Scrolling up drops it (so a
    /// running turn never pulls the user back down); reaching the bottom again, sending or
    /// switching session brings it back.
    pub follow: bool,
    /// Expanded cards: (session id, item index).
    pub open: HashSet<(u64, usize)>,
    pub(crate) toasts: crate::toast::Toasts,
    /// The one timer that lets leaving things go (card #633).
    pub(crate) exit_wake: exits::ExitWake,
    /// What leaves in the view: bands, the `/` list, popovers, the outgoing tab.
    pub(crate) exits: exits::ViewExits,
    /// Texture per image address. The `Arc<[u8]>` is kept so the address can't be reused while cached.
    textures: HashMap<usize, (Arc<[u8]>, Arc<gpui::Image>)>,
    /// Inspector "Review" totals per session, keyed by a cheap transcript fingerprint.
    /// Per session: the items revision and the positions of its subagent tool calls (the inspector's list).
    /// Per session: the items revision and the chat rows built from them.
    /// The band's analysis, kept while its payload is the same `Arc`.
    band_cache: std::cell::RefCell<Option<std::rc::Rc<crate::view::BandInfo>>>,
    rows_cache: std::cell::RefCell<HashMap<u64, ((bool, u64), std::rc::Rc<Vec<(usize, usize)>>)>>,
    /// What the inspector derives from a whole transcript, per session (card #612): the digest, the item revision it was computed for, and
    /// the revision of a request in flight (the host path asks `GetSessionDigest` once per change, never per frame).
    digest_cache: std::cell::RefCell<HashMap<u64, cache::DigestEntry>>,
    digest_client: std::cell::RefCell<Option<crate::client::Transport>>,
    segments_cache: HashMap<(u64, usize), (usize, Arc<Vec<moe_core::Segment>>)>,
    composer_empty: bool,
    notify_scheduled: bool,
    pub selected_sessions: HashSet<u64>,
    pub last_selected_session: Option<u64>,
    pub focus: FocusHandle,
    _subs: Vec<Subscription>,
    /// The project whose kanban board fills the main area (orchestrator mode).
    pub board: Option<PathBuf>,
    pub board_version: u64,
    /// The in-process protocol host (ADR 0049, phase 1.3): clients attach to it, the places that change cards record into it.
    pub hub: crate::client::Hub,
    /// The board view's client and the mirror its events keep. Built on first use.
    pub(crate) board_client: Option<(crate::client::Transport, crate::client::BoardMirror)>,
    /// The session follower and the mirror its events keep (ADR 0049, phase 1.6). Built on first use, once `follow_sessions` is on (always in the app; the headless tests turn it on where they exercise the mirror).
    /// Sessions whose items a view read before the mirror had them: the next sync fetches their newest page.
    pub(crate) want_items: std::cell::RefCell<HashSet<String>>,
    pub(crate) session_client: Option<(crate::client::Transport, crate::client::SessionMirror)>,
    /// Whether the shell follows the sessions through the host (ADR 0084): true in the app. The headless tests start with it off, because a
    /// follower makes the Host diff every session after every message and the 370 tests share one process and one database (quadratic).
    pub(crate) follow_sessions: bool,
    /// `board_prefs` read once per board change (or every 3 s), kept by the shell: the render reads it.
    pub(in crate::app) board_prefs_cache: std::cell::RefCell<HashMap<PathBuf, (u64, Instant, moe_host::host::BoardPrefs)>>,
    /// The commands clients sent the hub that the shell must run (they spawn GPUI work): the actor queues them, the shell drains them on `Change::Hub`.
    hub_shell: Arc<moe_host::hub_serve::Shell>,
    /// The session write commands waiting for their turn (card #545): one at a time, in the order they were issued.
    write_queue: write::WriteQueue,
    /// Images uploaded (or attached in the composer) that a `Send` has not picked up yet.
    /// Cards whose linked frame moved past its linked fingerprint: the frame to compare (doc, frame).
    pub design_changed: std::collections::HashMap<i64, (String, i64)>,
    /// Cards whose consequences report is expanded on the board (view state).
    pub cq_open: std::collections::HashSet<i64>,
    /// The "Link design" popup: the card being linked and what the design tool offered (ADR 0028).
    pub design_pick: Option<(i64, Result<Vec<moe_host::design_link::PickItem>, String>)>,
    /// The backlog's Watcher panel (card #571, ADR 0070): the open flag and the trigger picks, the paste field, the last error and the watchers read from the Host.
    pub watcher_panel: Option<crate::app::watchers::WatcherPanel>,
    pub watcher_input: Entity<gpui::component::input::InputState>,
    pub watcher_rows: Vec<(String, moe_host::check_watches::WatcherRow)>,
    pub board_lanes_scroll: gpui::ScrollHandle,
    /// The launch load of transcripts finished and the sessions were reattached (card #285).
    pub(crate) launched: bool,
    /// Repeated identical messages between two sessions (card #160).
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
    /// The find waits for the older pages of the mirror's window: it looks through the whole transcript, as it always did, so the pages come
    /// in (the chat asks for them each frame) and the matches are computed again when the window holds everything.
    pub chat_find_wait: bool,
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
    /// Appearance setting: "system", "light" or "dark".
    pub appearance: String,
}

/// How the main thread answers a sessions-MCP call: now, or after work done off it.
pub enum McpStep {
    /// The reply is ready.
    Now(Result<String, String>),
    /// The main-thread half only starts the work (an awaited write on moe-io) and hands
    /// back the receiver of the reply, which goes out when that work completes.
    Later(Box<dyn FnOnce() -> McpStart + Send>),
    /// The Host decides it on its own thread (card #535): the answer is a future that resolves when the actor has run the message. The
    /// UI thread never waits for it.
    Actor(std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send>>),
}

/// The main-thread half of a [`McpStep::Later`] call.
pub type McpStart = Box<dyn FnOnce(&mut Moe, &mut gpui::Context<Moe>) -> Result<futures::channel::oneshot::Receiver<Result<String, String>>, String> + Send>;

/// What a sessions-MCP call wants from the UI thread.
pub struct McpCall {
    pub req: moe_mcp::Request,
    pub reply: moe_mcp::Reply,
}




impl Moe {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Before the first frame, like the board snapshot: later reads of settings are memory-only (ADR 0044).
        moe_host::store::prefill_settings();
        let boot = moe_host::board::load_board_snapshot();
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
                    let popup = this.popup_of(&val).map(|(m, _, _)| m);
                    let slash = popup.is_some();
                    if popup == Some('@') && !this.slash_open && this.tab() != moe_ui::tab::MainTab::Chat {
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
        let create_placeholder = i18n.t("create-placeholder");
        let ask_placeholder = i18n.t("ask-other-placeholder");
        let sb_search_ph = i18n.t("search-sidebar-ph");
        let arch_search_ph = i18n.t("search-archived-ph");
        let watcher_placeholder = i18n.t("watcher-paste-ph");
        let chat_find_ph = i18n.t("search-chat-ph");
        // Tests load no plugins: they would open the user's database (card #343).
        #[cfg(test)]
        let (builtin_dir, user_dir) = (PathBuf::from("/nonexistent/moe-test-plugins"), PathBuf::from("/nonexistent/moe-test-plugins"));
        #[cfg(not(test))]
        let (builtin_dir, user_dir) = (moe_host::plugin_glue::builtin_plugins_dir(), moe_plugins::plugins_dir());
        let plugins = moe_plugins::Host::start(&builtin_dir, &user_dir, &s.plugins, &s.plugin_approved, lang.code());
        let cwd = s.cwd.clone().filter(|p| p.is_dir()).unwrap_or_else(moe_db::home_dir);
        let h = moe_host::lifecycle::boot_host(&s, lang, plugins, boot);
        let done = h.done.clone();
        let host_actor = moe_host::actor::HostActor::start(h);
        // The in-process hub is served on the actor's thread after each message (card #502): a client's command wakes it.
        let (hub, hub_shell) = (crate::client::Hub::default(), Arc::new(std::sync::Mutex::new(Vec::new())));
        {
            let wake = host_actor.handle();
            hub.set_waker(move || wake.wake());
            let (serve_hub, serve_shell) = (hub.clone(), hub_shell.clone());
            host_actor.handle().set_hook(move |host| host.serve_hub(&serve_hub, &serve_shell));
        }
        let mut me = Moe {
            i18n,
            host: host_actor.handle(),
            done,
            snap: host_actor.handle().snapshot(),
            current_pending: std::cell::Cell::new(None),
            current_seq: 0,
            opt_pending: Vec::new(),
            opt_view: None,
            opt_seq: 0,
            _host_actor: host_actor,
            composer,
            attachments: vec![],
            files: vec![],
            design_refs: crate::design_ref::Refs::default(),
            avatars: crate::view::avatars::Avatars::default(),
            agent: s.agent.as_deref().and_then(AgentKind::from_code).unwrap_or(AgentKind::Claude),
            cwd,
            level: s.level.as_deref().and_then(|l| Level::ALL.into_iter().find(|x| x.code() == l)).unwrap_or_default(),
            sidebar_open: s.sidebar.unwrap_or(true),
            sidebar_anim: 0,
            collapsed: s.collapsed.iter().cloned().collect(),
            show_worktrees: HashSet::new(),
            row_hover: HashMap::new(),
            inspector_open: s.inspector.unwrap_or(true),
            inspector_anim: 0,
            thinking_expanded: s.thinking.unwrap_or(false),
            notifications: s.notifications.unwrap_or(true),
            push_url: s.push_url.clone().filter(|u| crate::push::valid_url(u).is_ok()),
            remote: std::cell::OnceCell::new(),
            new_model: None,
            new_perm_mode: s.perm_mode.clone().unwrap_or_else(|| "default".into()),
            window_quiet_sent: None,
            new_effort: None,
            booting: true,
            boot_started: Instant::now(),
            nav: moe_ui::nav::Nav::decode(&moe_host::store::setting(NAV_KEY).unwrap_or_default()),
            tab: moe_ui::tab::initial(moe_host::store::setting(moe_ui::tab::KEY).as_deref(), tabs::enabled()),
            tab_screens: HashMap::new(),
            members_open: true,
            reply_to: None,
            restore_view: moe_host::store::setting(LAST_VIEW_KEY).and_then(|t| moe_ui::last_view::LastView::decode(&t)),
            restore_scroll: None,
            scroll_mark: None,
            scroll_save_pending: false,
            view_mode: TranscriptView::Normal,
            create: None,
            board_details: false,
            create_input: cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 8).placeholder(create_placeholder)),
            renaming: None,
            rename_input: cx.new(|cx| gpui::component::input::InputState::new(window, cx)),
            ask_other: cx.new(|cx| gpui::component::input::InputState::new(window, cx).placeholder(ask_placeholder)),
            ask_focus: cx.focus_handle(),
            ask_autofocus: None,
            show_archived: false,
            archived_pages: 1,
            archived_load_guard: 0.,
            archived_search: cx.new(|cx| gpui::component::input::InputState::new(window, cx).placeholder(arch_search_ph)),
            arch_search: crate::search::SbSearch::default(),
            projects_scroll: gpui::ScrollHandle::new(),
            git_changes: HashMap::new(),
            list: ListState::new(0, gpui::ListAlignment::Top, gpui::px(600.)),
            list_key: None,
            list_head: (false, 0),
            list_rev: 0,
            toggled: HashMap::new(),
            fresh_rows: std::cell::RefCell::default(),
            reveals: std::cell::RefCell::default(),
            reveal_replies: std::cell::RefCell::default(),
            reveal_clock: std::cell::Cell::new(None),
            reveal_on: std::env::var_os("MOE_STREAM_REVEAL").is_none_or(|v| v != "0"),
            reveal_pending: std::cell::Cell::new(false),
            dequeued_rows: std::cell::RefCell::default(),
            queued_seen: std::cell::RefCell::default(),
            follow: true,
            open: HashSet::new(),
            exit_wake: exits::ExitWake::default(),
            exits: exits::ViewExits::default(),
            toasts: crate::toast::Toasts::new(s.progress_in_header.unwrap_or(true)),
            textures: HashMap::new(),
                    digest_cache: std::cell::RefCell::default(),
            digest_client: std::cell::RefCell::new(None),
                    rows_cache: std::cell::RefCell::default(),
            band_cache: std::cell::RefCell::default(),
            segments_cache: HashMap::new(),
            composer_empty: true,
            notify_scheduled: false,
            selected_sessions: HashSet::new(),
            last_selected_session: None,
            focus: cx.focus_handle(),
            _subs: subs,
            board: None,
            design_changed: std::collections::HashMap::new(),
            cq_open: std::collections::HashSet::new(),
            design_pick: None,
            watcher_panel: None,
            watcher_input: cx.new(|cx| gpui::component::input::InputState::new(window, cx).placeholder(watcher_placeholder)),
            watcher_rows: Vec::new(),
            board_version: 0,
            hub,
            board_client: None,
            want_items: std::cell::RefCell::default(),
            session_client: None,
            follow_sessions: !cfg!(test),
            hub_shell: hub_shell.clone(),
            write_queue: write::WriteQueue::default(),
            board_prefs_cache: std::cell::RefCell::default(),
            board_lanes_scroll: gpui::ScrollHandle::new(),
            launched: false,
            slash_open: false,
            slash_sel: 0,
            mention_cache: HashMap::new(),
            mention_loading: std::collections::HashSet::new(),
            placeholder: String::new(),
            layouts: HashMap::new(),
            pane_flex: moe_host::store::read("pane flex", |db| db.setting("pane_flex")).flatten().and_then(|v| v.parse().ok()).unwrap_or(0.8),
            panels: crate::panels::Panels::new(window, cx, side_placeholder),
            idle_compaction_enabled: moe_host::session::idle_compaction_enabled(),
            sidebar_search: cx.new(|cx| gpui::component::input::InputState::new(window, cx).placeholder(sb_search_ph)),
            chat_find_open: false,
            chat_find: cx.new(|cx| gpui::component::input::InputState::new(window, cx).placeholder(chat_find_ph)),
            chat_find_matches: vec![],
            sb_search: crate::search::SbSearch::default(),
            chat_find_idx: 0,
            chat_find_wait: false,
            feat_blast_radius: s.feat_blast_radius.unwrap_or(true),
            start_figcraft: s.start_figcraft.unwrap_or(false),
            auto_archive: s.auto_archive.unwrap_or(true),
            io_warning: s.io_warning.unwrap_or(false),
            io_slow: false,
            design_thumb_h: s.design_thumb_h,
            design_thumb_gen: 0,
            appearance: s.appearance.clone().unwrap_or_else(|| "system".into()),
            mirror: moe_ui::mirror::ShellMirror::default(),
        };
        me.watch_host(cx);
        me.sync_mirror();
        me.sync_plugin_mirror();
        me.add_project(me.cwd.clone(), cx);
        me.start_design_watch(cx);
        if me.start_figcraft {
            // Hidden FigCraft for the Design tab; a no-op when it isn't installed or already runs.
            let roots = me.door_projects();
            std::thread::Builder::new().name("moe-figcraft-start".into()).spawn(move || {
                moe_figcraft::start_app(&roots);
            }).expect("thread spawn");
        }
        // Sessions from earlier launches, newest first; they reconnect (and resume) on the next message.
        // The Host restores them, the cuts and the pending queues, loads the transcripts in the background and starts its timers (card #509);
        // when the load lands, agents that kept running under their holders are reattached, interrupted work resumes and the queues go out.
        me.door_startup();
        let subs2 = cx.subscribe_in(&me.rename_input, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => this.finish_rename(cx),
            InputEvent::Blur => this.finish_rename(cx),
            _ => {}
        });
        me._subs.push(subs2);
        let subs3 = cx.subscribe_in(&me.ask_other, window, |this, input, ev: &InputEvent, window, cx| {
            let Some((sid, idx)) = this.pending_ask() else { return };
            match ev {
                InputEvent::PressEnter { .. } => this.ask(sid, idx, window, cx, AskEdit::Next),
                InputEvent::Change => {
                    let text = input.read(cx).value().to_string();
                    this.ask(sid, idx, window, cx, AskEdit::SetOther(text));
                }
                _ => {}
            }
        });
        me._subs.push(subs3);
        for p in me.door_projects() {
            me.discover_worktrees(p, cx);
        }
        me.door_set_auto_archive(me.auto_archive);
        me.start_mcp_listener(cx);
        me.listen_to_host(cx);
        me.start_check_monitor();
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
        me._subs.push(cx.observe_keystrokes(|this, _, _, cx| {
            this.door_note_input();
            this.post_window_quiet(cx);
        }));
        me.door_new_session_defaults();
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
                    let codex = moe_host::session::codex_cached_models();
                    if !codex.is_empty() {
                        map.insert(AgentKind::Codex, codex);
                    }
                    // Headless tests never shell out to the real `agy`: it can take seconds per `Moe::new`.
                    let agy = if cfg!(test) { Vec::new() } else { moe_host::session::discover_agy_models() };
                    if !agy.is_empty() {
                        map.insert(AgentKind::Agy, agy);
                    }
                    map
                })
                .await;
            if !found.is_empty() {
                let _ = this.update(cx, |this, cx| {
                    this.door_models_discovered(found.into_iter().collect());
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

    /// The extra agent accounts (ADR 0018), borrowed from the host's list.
    pub fn agent_profiles(&self) -> &[moe_ui::mirror::ProfileInfo] {
        &self.mirror.agent_profiles
    }

    /// The council decisions of `project`, as the autopilot dialog lists them.
    pub fn council_decisions(&self, project: &str) -> Vec<moe_db::CouncilDecision> {
        self.door_council_decisions(project)
    }

    /// Display label for `profile_id`, if it refers to an extra profile of `agent`.
    pub fn profile_label(&self, agent: AgentKind, profile_id: Option<&str>) -> Option<String> {
        let pid = profile_id?;
        self.door_profile_label(agent, pid)
    }

    /// Returns the known usage limits for `(agent, profile_id)`.
    pub fn limits_for(&self, agent: AgentKind, profile_id: Option<&str>) -> Option<moe_host::limits::PlanLimits> {
        self.door_limits_for(agent, profile_id)
    }

    /// Adds a new isolated account profile for `agent`, saves it, and launches the CLI login flow.
    pub fn add_agent_profile(&mut self, agent: AgentKind, cx: &mut Context<Self>) {
        self.door_add_agent_profile(agent);
        cx.notify();
    }

    /// Removes an extra profile from Moe's list (leaves files on disk untouched for safety).
    pub fn remove_agent_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        self.door_remove_agent_profile(id);
        self.sync_mirror();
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
        self.chat_find_wait = false;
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
        self.search_on_host(false, generation, query, 40, cx);
    }

    /// The sidebar (or archived) search as a query to the host (card #612): after the same 150 ms debounce it asks `SearchSessions`, which the
    /// host answers over every item of every session, and applies the hits unless a newer keystroke superseded them. The view holds no
    /// snapshot of the texts.
    fn search_on_host(&mut self, archived: bool, generation: u64, query: String, limit: usize, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let Ok(Some(task)) = this.update(cx, |this, cx| {
                let current = if archived { this.arch_search.generation } else { this.sb_search.generation };
                (current == generation).then(|| this.read_command(&moe_proto::Command::SearchSessions { query: query.clone(), archived_only: archived, limit }, None, cx))
            }) else {
                return;
            };
            let Ok(reply) = task.await else { return };
            let Ok(found) = reply.into_response::<moe_proto::SearchHits>() else { return };
            let _ = this.update(cx, |this, cx| {
                let hits: Vec<crate::search::SessionHit> = found
                    .hits
                    .into_iter()
                    .filter_map(|h| {
                        let sid = this.sessions().by_key(&h.session_id)?.id();
                        Some(crate::search::SessionHit { sid, title: h.title, snippet: h.snippet, archived: h.archived, match_count: h.match_count })
                    })
                    .collect();
                let applied = if archived { this.arch_search.apply(generation, query, hits) } else { this.sb_search.apply(generation, query, hits) };
                if applied {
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
        self.search_on_host(true, generation, query, usize::MAX, cx);
    }

    pub fn recompute_chat_find(&mut self, jump_first: bool, cx: &mut Context<Self>) {
        let query = self.chat_find.read(cx).value().to_string();
        self.chat_find_wait = !query.trim().is_empty() && self.cur().is_some_and(|s| self.items_of(s).has_older());
        let matches = self
            .cur()
            .map_or_default(|s| {
                // The rows the chat shows, over the items it shows (the mirror's window).
                let rows = self.chat_rows(s);
                crate::search::matching_rows(self.items_of(s), &rows, &query)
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
    pub fn models_for(&self, agent: AgentKind) -> Vec<moe_host::session::ModelOpt> {
        #[cfg(test)]
        MODELS_FOR_CALLS.with(|c| c.set(c.get() + 1));
        self.snap.models_for(agent)
    }
}

// Test-only: how many times `models_for` ran on this thread (card #352: rendering must not call it).
#[cfg(test)]
thread_local! {
    pub(crate) static MODELS_FOR_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
