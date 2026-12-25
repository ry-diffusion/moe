//! The session's tile layout, after Claude Desktop's side panes: the chat and the panes
//! the user opens (Alterações, Navegador, Terminal, Conversa paralela, Tarefas) are tiles
//! of one tree (`crate::tiles`), resized by dragging the splitters between them, remembered
//! per session. With no pane chosen, the side area lists them, like Claude's.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use gpui::{Bounds, Context, FocusHandle, Pixels, Window, prelude::*};
use gpui::component::input::{InputState, TextareaState};


use crate::app::Moe;



mod browser;
mod blast;
mod changes;
mod figcraft;
mod layout;
mod plugin;
mod side;
mod taskmgr;
mod terminal;

#[cfg(test)]
#[cfg(test)]
pub(crate) use figcraft::SeedDoc;
pub use plugin::*;


/// State the panes keep across renders.
pub struct Panels {
    /// Session → its Terminal tabs (the user's and the ones its agent opened).
    pub terms: moe_host::terminals::Terminals,
    /// The focus a popup takes (Esc closes it while it has it).
    pub(crate) popup_focus: FocusHandle,
    pub term_focus: FocusHandle,
    pub term_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub ticking: bool,
    pub web: Option<Rc<moe_web::Web>>,
    pub web_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub web_url: gpui::Entity<InputState>,
    pub web_picking: bool,
    /// Main session → its side conversation, the Host's own map.
    side: std::sync::Arc<std::sync::Mutex<HashMap<u64, u64>>>,
    pub side_input: gpui::Entity<TextareaState>,
    /// Alterações: (when read, files with +/−). What the pane remembers is `Ui::changes`.
    pub changes: Option<(Instant, Vec<(String, u64, u64)>)>,
    /// `git diff HEAD -- file` of the open file, fetched in the background: (file, text).
    change_diff: Option<(String, String)>,
    changes_busy: bool,
    /// The input of a review comment.
    pub comment_input: gpui::Entity<TextareaState>,
    pub commit_input: gpui::Entity<TextareaState>,
    git_info: Option<moe_ui::changes::GitStatusInfo>,
    git_action_busy: bool,
    blast_busy: bool,
    changes_scope: Option<(u64, std::path::PathBuf)>,
    last_save: Option<Instant>,
    /// Orchestrators whose agent list in the sidebar is expanded past `SUBS_SHOWN`.
    pub agents_open: HashSet<u64>,
    /// The connection to `FigCraft` for the pane's scope (card #704): the state it draws is `Ui::design`.
    pub(crate) design_source: Option<std::sync::Arc<moe_figcraft::Source>>,
    /// Task Manager: samples, expanded rows, sort, cached disk sizes.
    pub(crate) res: taskmgr::State,
}

impl Panels {
    pub fn new(window: &mut Window, cx: &mut Context<Moe>, placeholder: String, terms: moe_host::terminals::Terminals, side: std::sync::Arc<std::sync::Mutex<HashMap<u64, u64>>>) -> Self {
        Panels {
            terms,
            popup_focus: cx.focus_handle(),
            term_focus: cx.focus_handle(),
            term_bounds: Rc::new(Cell::new(Bounds::default())),
            ticking: false,
            web: None,
            web_bounds: Rc::new(Cell::new(Bounds::default())),
            web_url: cx.new(|cx| InputState::new(window, cx).placeholder("localhost:3000")),
            web_picking: false,
            side,
            side_input: cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 6).submit_on_enter(true).placeholder(placeholder)),
            changes: None,
            change_diff: None,
            changes_busy: false,
            comment_input: cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6)),
            commit_input: cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 5)),
            git_info: None,
            git_action_busy: false,
            blast_busy: false,
            changes_scope: None,
            last_save: None,
            agents_open: HashSet::new(),
            design_source: None,
            res: taskmgr::State::default(),
        }
    }
}

impl Panels {
    pub(crate) fn sides(&self) -> std::sync::MutexGuard<'_, HashMap<u64, u64>> {
        self.side.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn side_of(&self, main: u64) -> Option<u64> {
        self.sides().get(&main).copied()
    }
}

/// Test seams of the Changes pane: what a git read would have left in it.
#[cfg(test)]
impl Panels {
    pub(crate) fn set_changes_for_test(&mut self, scope: (u64, std::path::PathBuf), files: Vec<(String, u64, u64)>, branch: String, staged: HashSet<String>, untracked: Vec<String>) {
        self.changes_scope = Some(scope);
        self.changes = Some((Instant::now(), files));
        self.git_info = Some(moe_ui::changes::GitStatusInfo { branch, staged, untracked, ..Default::default() });
    }

    pub(crate) fn set_change_diff_for_test(&mut self, file: &str, text: &str) {
        self.change_diff = Some((file.to_string(), text.to_string()));
    }
}
