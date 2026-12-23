//! The screen state (`Ui`) the views read and write, split from the shell's `Moe` (the host handle, plugins, window), card #613 (cut C of
//! #355). Fields move here group by group; the shell holds one `Ui` and the screens become `impl Ui`, which reach the shell only through
//! the inputs they are given (and, later, a trait of actions). No `gpui` entity in here: it stays plain data a test builds with `default()`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use crate::time::Instant;

/// How much of the work the chat shows (Claude's "transcript view").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranscriptView {
    Normal,
    /// Thinking stays open.
    Thinking,
    /// Thinking and every step group stay open.
    Verbose,
}

pub struct Ui {
    /// The "/" or "@" popup of the composer is showing.
    pub slash_open: bool,
    /// The highlighted row of that popup.
    pub slash_sel: usize,
    /// The "@" popup's file listings, per folder, with when each was taken.
    pub mention_cache: HashMap<PathBuf, (Instant, Arc<Vec<String>>)>,
    /// Folders whose listing runs now.
    pub mention_loading: HashSet<PathBuf>,
    /// What the list was last reset for (session, thinking expanded, view mode).
    pub list_key: Option<(u64, bool, TranscriptView)>,
    /// Where the list's rows came from last time (the mirror's window or the session's own items) and the item index its first row started at.
    pub list_head: (bool, usize),
    /// The transcript revision the chat list last drew (card #645).
    pub list_rev: u64,
    /// Step groups the person opened that are folded while they are scrolled far away (card #677): (session, group key). Their own open
    /// flag is not touched, so they are open again when the list comes back.
    pub folded: HashSet<(u64, usize)>,
    /// Rows the user just opened or closed ((session, index) → when): they keep their reveal wrapper for `ENTER_WINDOW`.
    pub toggled: HashMap<(u64, usize), Instant>,
    /// Chat rows that just arrived live ((session, first item) → when): only these enter with a rise (card #620).
    pub fresh_rows: RefCell<HashMap<(u64, usize), Instant>>,
    /// Card #621: the answers being revealed at a smooth pace.
    pub reveals: RefCell<HashMap<(u64, usize), crate::reveal::Reveal>>,
    /// The newest participant reply each chat has shown: one past it is new and is revealed (card #647).
    pub reveal_replies: RefCell<HashMap<u64, usize>>,
    pub reveal_on: bool,
    /// Tests drive the reveal's clock by hand.
    pub reveal_clock: Cell<Option<Instant>>,
    pub reveal_pending: Cell<bool>,
    /// Renders of the window and what they cost (card #772).
    pub frame_stats: crate::perf::FrameStats,
    /// The window's region views (card #803): a `regions::Regions<V>` for the shell's type, made by the first frame.
    pub regions: RefCell<Option<Box<dyn std::any::Any>>>,
    /// Rows that were a queued bubble a frame before (card #648).
    pub dequeued_rows: RefCell<HashMap<(u64, usize), Instant>>,
    /// How many of your messages each session had queued at the last frame.
    pub queued_seen: RefCell<HashMap<u64, usize>>,
    /// The transcript of card #734 (no avatars, cut messages, quiet tool lines); false is the look of before (`MOE_CHAT_LOOK=0`, ADR 0108).
    pub chat_look: bool,
    /// The chat's style (card #756): read by every row at every frame. Set it with [`Ui::set_style`].
    pub style: crate::chat_look::Style,
    /// The message of yours the pointer is over (its row key): the only one whose actions are drawn (card #734).
    pub hover_msg: Cell<Option<u64>>,
    /// The agent's notice over the composer is open (it is one line otherwise; card #734).
    pub band_open: Cell<bool>,
    /// The chat follows new output; scrolling up drops it.
    pub follow: bool,
    /// In-chat ⌘F search bar state (#68).
    pub chat_find_open: bool,
    pub chat_find_matches: Vec<usize>,
    pub chat_find_idx: usize,
    /// The find waits for the older pages of the mirror's window.
    pub chat_find_wait: bool,
    /// GPU textures of chat images by where their bytes live (card #657); see `read_cache`.
    /// Titles of the board's cards by id: what `#123` in a message links to (the shell refreshes it when the board changes).
    /// The chibis on screen: their live views, what each session's avatars remember, and the places drawn this frame (card #657).
    pub avatars: crate::avatar_stage::Avatars,
    /// The Tarefas pane (card #687).
    pub tasks: crate::tasks::TasksState,
    /// The Alterações pane (card #687).
    pub changes: crate::changes::ChangesState,
    /// The Task Manager pane (card #703).
    pub taskmgr: crate::taskmgr::TaskMgrState,
    /// The dock: drags and entrance counters (card #703).
    pub dock: crate::dock::DockState,
    /// The board: open Consequences, the watcher panel, the "link design" popup (card #701).
    pub board: crate::board_view::BoardState,
    /// The inspector: the Subagentes list's folds (card #702).
    pub inspector: crate::inspector::InspectorState,
    /// The Design pane (card #704).
    pub design: crate::design::DesignState,
    /// The design elements waiting in the composer as chips (card #704).
    pub design_refs: crate::design_ref::Refs,
    /// The agent band's analysis: rebuilt only when its payload is a different one (card #481, #708).
    pub(crate) band_cache: RefCell<Option<std::rc::Rc<crate::bands::BandInfo>>>,
    pub card_titles: HashMap<i64, String>,
    /// Hover state of the sidebar rows that carry hover-only actions (card #683).
    pub row_hover: HashMap<(&'static str, u64), bool>,
    /// Card #771: the group column is on (Settings › General › Appearance; the shell sets it from the saved settings), and what the
    /// sidebar is filtered to. The filter is this window's: it is not saved.
    pub group_column: bool,
    pub group_filter: crate::group_column::GroupFilter,
    /// Card #855: the composer's tasks item is the full line instead of the compact one (Settings › Work › Chat; the shell sets it from
    /// the saved settings).
    pub tasks_full: bool,
    /// The board's Paused lane is folded to a strip (the setting `paused_folded`).
    pub paused_folded: bool,
    pub(crate) textures: HashMap<usize, (Arc<[u8]>, Arc<gpui::Image>)>,
    /// What the shell found about each presented file by path (card #699): the picture it read, or that the file is gone.
    pub presented: HashMap<String, crate::present::Presented>,
    /// Every picture of the open conversation, for the image viewer's gallery (card #738); rebuilt when the transcript changes.
    pub gallery: RefCell<crate::lightbox::GalleryCache>,
    /// `moe_core::segments` of each answer by (session, item index), with the text length it was cut for.
    pub(crate) segments_cache: HashMap<(u64, usize), (usize, Arc<Vec<moe_core::Segment>>)>,
}

impl Ui {
    /// The numbers and colours of the chat's style, as they are at this frame.
    pub fn look(&self) -> crate::chat_look::Look {
        self.style.look()
    }

    /// Changes the chat's style. The rows have other heights in another style, so the list measures them again at the next frame;
    /// nothing else is kept from the style of before.
    pub fn set_style(&mut self, style: crate::chat_look::Style) {
        if self.style != style {
            tracing::debug!(?style, "chat style");
            self.style = style;
            self.list_key = None;
        }
    }

    /// The screen state of a window whose saved settings keep the Paused lane folded (card #1092).
    #[must_use]
    pub fn with_paused_folded(mut self, on: bool) -> Self {
        self.paused_folded = on;
        self
    }

    /// The screen state of a window whose saved settings ask for the full tasks line (card #855); compact otherwise.
    #[must_use]
    pub fn with_tasks_full(mut self, on: bool) -> Self {
        self.tasks_full = on;
        self
    }

    /// The screen state of a window whose saved settings have the group column on or off (card #771).
    #[must_use]
    pub fn with_group_column(mut self, on: bool) -> Self {
        self.group_column = on;
        self
    }
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            slash_open: false,
            slash_sel: 0,
            mention_cache: HashMap::new(),
            mention_loading: HashSet::new(),
            list_key: None,
            list_head: (false, 0),
            list_rev: 0,
            folded: HashSet::new(),
            toggled: HashMap::new(),
            fresh_rows: RefCell::default(),
            reveals: RefCell::default(),
            reveal_replies: RefCell::default(),
            reveal_on: std::env::var_os("MOE_STREAM_REVEAL").is_none_or(|v| v != "0"),
            reveal_clock: Cell::new(None),
            reveal_pending: Cell::new(false),
            frame_stats: crate::perf::FrameStats::from_env(),
            regions: RefCell::new(None),
            dequeued_rows: RefCell::default(),
            queued_seen: RefCell::default(),
            chat_look: crate::chat_look::enabled(std::env::var(crate::chat_look::ROLLBACK_ENV).ok().as_deref()),
            style: crate::chat_look::Style::default(),
            hover_msg: Cell::new(None),
            band_open: Cell::new(false),
            follow: true,
            chat_find_open: false,
            chat_find_matches: Vec::new(),
            chat_find_idx: 0,
            chat_find_wait: false,
            avatars: crate::avatar_stage::Avatars::default(),
            tasks: crate::tasks::TasksState::default(),
            changes: crate::changes::ChangesState::default(),
            taskmgr: crate::taskmgr::TaskMgrState::default(),
            dock: crate::dock::DockState::default(),
            board: crate::board_view::BoardState::default(),
            inspector: crate::inspector::InspectorState::default(),
            design: crate::design::DesignState::default(),
            design_refs: crate::design_ref::Refs::default(),
            band_cache: RefCell::default(),
            card_titles: HashMap::new(),
            row_hover: HashMap::new(),
            group_column: false,
            group_filter: crate::group_column::GroupFilter::All,
            tasks_full: false,
            paused_folded: false,
            textures: HashMap::new(),
            presented: HashMap::new(),
            gallery: RefCell::default(),
            segments_cache: HashMap::new(),
        }
    }
}
