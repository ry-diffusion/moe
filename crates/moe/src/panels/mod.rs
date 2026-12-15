//! The session's tile layout, after Claude Desktop's side panes: the chat and the panes
//! the user opens (Alterações, Navegador, Terminal, Conversa paralela, Tarefas) are tiles
//! of one tree (`crate::tiles`), resized by dragging the splitters between them, remembered
//! per session. With no pane chosen, the side area lists them, like Claude's.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use gpui::{AnimationExt as _, Bounds, Context, FocusHandle, Pixels, Window, prelude::*};
use gpui::component::input::{InputState, TextareaState};

use gpui::component::button::ButtonVariants as _;
use gpui::component::menu::DropdownMenu as _;
use gpui::component::{ActiveTheme as _, Disableable as _, Sizable as _};

use crate::app::Moe;

use crate::tiles::Pane;

mod browser;
mod blast;
mod changes;
mod design;
mod diff;
mod layout;
mod plugin;
mod side;
mod taskmgr;
mod tasks;
mod terminal;

#[cfg(test)]
pub(crate) use design::MAX_RENDER_SIDE;
pub(crate) use design::render_cap;
pub use plugin::*;
pub(crate) use tasks::*;
pub use terminal::*;

/// Column splitters keep a generous grab area; row splitters are one hairline that overlaps its neighbours.
pub(crate) const SPLITTER_HIT: f32 = 10.;
pub(crate) const SPLITTER_LINE: f32 = 1.;

/// State the panes keep across renders.
pub struct Panels {
    /// Session → its Terminal tabs (the user's and the ones its agent opened).
    pub terms: HashMap<u64, Vec<TermTab>>,
    /// Session → the tab on screen.
    pub term_tab: HashMap<u64, u32>,
    next_tab: u32,
    /// Pane → how many times it was opened (keys its entrance animation).
    pub opened: HashMap<Pane, u64>,
    split_drag: Option<SplitDrag>,
    popup_drag: Option<PopupDrag>,
    /// The content area popups float in (measured while drawing) and the focus Esc listens on.
    popup_area: Rc<Cell<Bounds<Pixels>>>,
    popup_focus: FocusHandle,
    pub term_focus: FocusHandle,
    pub term_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub ticking: bool,
    pub web: Option<Rc<moe_web::Web>>,
    pub web_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub web_url: gpui::Entity<InputState>,
    pub web_picking: bool,
    /// Main session → its side conversation.
    pub side: HashMap<u64, u64>,
    pub side_input: gpui::Entity<TextareaState>,
    /// Alterações: (when read, files with +/−), and the file whose diff is open.
    pub changes: Option<(Instant, Vec<(String, u64, u64)>)>,
    pub change_open: Option<String>,
    /// `git diff HEAD -- file` of the open file, fetched in the background: (file, text).
    change_diff: Option<(String, String)>,
    changes_busy: bool,
    /// Pending review comments per session; the line being commented/edited, and its input.
    comments: HashMap<u64, Vec<diff::Comment>>,
    comment_edit: Option<diff::Comment>,
    comment_input: gpui::Entity<TextareaState>,
    commit_input: gpui::Entity<TextareaState>,
    git_info: Option<changes::GitStatusInfo>,
    git_action_busy: bool,
    git_action_msg: Option<(bool, String)>,
    /// Branch the pending base-branch commit warning was shown for (flag and branch can't drift).
    confirm_base_commit: Option<String>,
    diff_select_mode: bool,
    blast_busy: bool,
    changes_scope: Option<(u64, std::path::PathBuf)>,
    last_save: Option<Instant>,
    /// Sessions whose Subagentes list is expanded past `SUBS_SHOWN` rows.
    pub subs_open: HashSet<u64>,
    /// Expanded subagent tool rows in the Inspector (`(session_id, tool_id)`).
    pub sub_detail_open: HashSet<(u64, String)>,
    /// Orchestrators whose agent list in the sidebar is expanded past `SUBS_SHOWN`.
    pub agents_open: HashSet<u64>,
    /// Design: the `FigCraft` document on screen and its cached frame images.
    design: design::State,
    /// Task Manager: samples, expanded rows, sort, cached disk sizes.
    res: taskmgr::State,
}

impl Panels {
    pub fn new(window: &mut Window, cx: &mut Context<Moe>, placeholder: String) -> Self {
        Panels {
            terms: HashMap::new(),
            term_tab: HashMap::new(),
            next_tab: 1,
            opened: HashMap::new(),
            split_drag: None,
            popup_drag: None,
            popup_area: Rc::new(Cell::new(Bounds::default())),
            popup_focus: cx.focus_handle(),
            term_focus: cx.focus_handle(),
            term_bounds: Rc::new(Cell::new(Bounds::default())),
            ticking: false,
            web: None,
            web_bounds: Rc::new(Cell::new(Bounds::default())),
            web_url: cx.new(|cx| InputState::new(window, cx).placeholder("localhost:3000")),
            web_picking: false,
            side: HashMap::new(),
            side_input: cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 6).submit_on_enter(true).placeholder(placeholder)),
            changes: None,
            change_open: None,
            change_diff: None,
            changes_busy: false,
            comments: HashMap::new(),
            comment_edit: None,
            comment_input: cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6)),
            commit_input: cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 5)),
            git_info: None,
            git_action_busy: false,
            git_action_msg: None,
            confirm_base_commit: None,
            diff_select_mode: false,
            blast_busy: false,
            changes_scope: None,
            last_save: None,
            subs_open: HashSet::new(),
            sub_detail_open: HashSet::new(),
            agents_open: HashSet::new(),
            design: design::State::default(),
            res: taskmgr::State::default(),
        }
    }
}

#[cfg(test)]
pub(crate) use diff::{Comment, Kind as DiffKind};

/// Test seams of the Changes pane: what a git read and a click would have left in it.
#[cfg(test)]
impl Panels {
    pub(crate) fn set_changes_for_test(&mut self, scope: (u64, std::path::PathBuf), files: Vec<(String, u64, u64)>, branch: String, staged: HashSet<String>, untracked: Vec<String>) {
        self.changes_scope = Some(scope);
        self.changes = Some((Instant::now(), files));
        self.git_info = Some(changes::GitStatusInfo { branch, staged, untracked, ..Default::default() });
    }

    pub(crate) fn set_change_diff_for_test(&mut self, file: &str, text: &str) {
        self.change_diff = Some((file.to_string(), text.to_string()));
    }

    pub(crate) fn set_comment_for_test(&mut self, sid: u64, c: diff::Comment, editing: bool) {
        if editing {
            self.comment_edit = Some(c);
        } else {
            self.comments.entry(sid).or_default().push(c);
        }
    }

    pub(crate) fn clear_comments_for_test(&mut self, sid: u64) {
        self.comments.remove(&sid);
        self.comment_edit = None;
    }
}

/// The divider's initial position and the pointer position when pressed.
#[derive(Clone, Copy)]
struct SplitDrag {
    session: u64,
    stack: u64,
    index: usize,
    start: Pixels,
    fraction: f32,
}

/// A popup being moved or resized: the pointer where it was pressed and the frame it had then.
#[derive(Clone, Copy)]
struct PopupDrag {
    session: u64,
    pane: Pane,
    resize: bool,
    start: gpui::Point<Pixels>,
    from: (f32, f32, f32, f32),
}

/// flex-grow with a weight (GPUI only has `flex_grow()` = 1).
pub(super) fn grow(mut d: gpui::Div, w: f32) -> gpui::Div {
    d.style().flex_grow = Some(w);
    d
}
