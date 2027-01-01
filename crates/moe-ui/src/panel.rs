//! The panes beside a conversation: which are open, where each one is and which the next action is about. The shape is `moe_core::tiles`, the one of
//! the current interface; each conversation has its own while the window is open.

use std::collections::HashMap;

use moe_core::tiles::{Frame, Layout, Node, Pane, Placement};
use moe_kit::panel::{Place, fits};
use moe_kit::{BAR_H, GCOL_W, PANE_SHARE, SHEET_GAP, SIDEBAR_W, Width, icons};
use moe_proto::Command;
use rune::{Icon, Tx};

use crate::actions::{self, Action};
use crate::app::{State, Surface};
use crate::changes;
use crate::columns;
use crate::model::Event;
use crate::panes::Need;
use crate::{tasks, term};

/// The panes a person can open, by the action that opens each.
pub const MENU: &[(Pane, &str, &Icon)] = &[
    (Pane::Terminal, "panel-terminal", &icons::TERMINAL_WINDOW),
    (Pane::Changes, "panel-changes", &icons::GIT_BRANCH),
    (Pane::Tasks, "panel-tasks", &icons::LIST_CHECKS),
    (Pane::Activity, "panel-activity", &icons::CLOCK),
    (Pane::Side, "panel-side", &icons::CHAT_CIRCLE),
    (Pane::Artifact, "panel-artifact", &icons::FILE_TEXT),
    (Pane::Design, "panel-design", &icons::BOOKMARK_SIMPLE),
    (Pane::Plugin, "panel-plugin", &icons::LIGHTNING),
    (Pane::Resources, "panel-manager", &icons::TREE_STRUCTURE),
];

#[derive(Default)]
pub struct Panels {
    /// By session.
    of: HashMap<String, Layout>,
    /// The pane touched last.
    at: Option<Pane>,
    /// It was just shown: its tab comes into sight.
    fresh: Option<Pane>,
    /// It is in the place of the conversation and its panes.
    page: Option<Pane>,
    /// The conversation that was open in the last frame.
    was: Option<String>,
}

/// What a tab keeps of its panes while another is the active one: the one touched last, and the conversation of the last frame.
#[derive(Default)]
pub(crate) struct Had(Option<Pane>, Option<String>);

/// These are about the project as a whole, so each is a page and not a pane.
fn is_page(pane: Pane) -> bool {
    matches!(pane, Pane::Changes | Pane::Tasks | Pane::Terminal)
}

/// The page over the conversation.
pub fn page(s: &State) -> Option<Pane> {
    let there = s.model.open.is_some() && !covered(s);
    s.panels.page.filter(|_| there)
}

/// The conversation comes back. Whether there was a page.
pub(crate) fn leave_page(s: &mut State) -> bool {
    let was = page(s).is_some();
    s.panels.page = None;
    was
}

/// The one with this slug, when it is a page.
pub(crate) fn page_of(slug: &str) -> Option<Pane> {
    let all = MENU.iter().map(|m| m.0).filter(|p| is_page(*p));
    all.into_iter().find(|p| self::slug(*p) == slug)
}

fn entry(pane: Pane) -> Option<&'static (Pane, &'static str, &'static Icon)> {
    MENU.iter().find(|m| m.0 == pane)
}

/// The action that opens it, which has its name, and its icon.
pub(crate) fn about_pane(pane: Pane) -> Option<(&'static Action, &'static Icon)> {
    let (_, id, icon) = entry(pane)?;
    Some((actions::find(id)?, icon))
}

/// The icon of what the action with this id opens, when that is a pane.
pub(crate) fn icon_of(id: &str) -> Option<&'static Icon> {
    let id = if id == "card-design" {
        "panel-design"
    } else {
        id
    };
    MENU.iter().find(|m| m.1 == id).map(|m| m.2)
}

/// What the keys of its parts end with.
pub fn slug(pane: Pane) -> &'static str {
    entry(pane).map_or("", |m| m.1.trim_start_matches("panel-"))
}

/// The board or the settings are in the place of the conversation and its panes.
pub(crate) fn covered(s: &State) -> bool {
    s.inbox
        || s.home
        || s.views.page
        || s.files.shelf.is_some()
        || s.model.board.is_some()
        || s.settings.page.is_some()
        || crate::board::page(s).is_some()
}

/// Something is over the whole window, and not only over what is in a tab.
pub(crate) fn covers_all(s: &State) -> bool {
    let set = s.model.board.is_some() && s.board.settings.is_some();
    s.inbox
        || s.home
        || s.list
        || s.settings.page.is_some()
        || s.model.create.shown
        || s.model.columns.away
        || set && crate::board::page(s).is_none()
}

impl Panels {
    /// The page of a pane is of its tab, and so are the one touched last and the conversation that was there.
    pub(crate) fn trade(&mut self, page: &mut Option<Pane>, had: &mut Had) {
        std::mem::swap(&mut self.page, page);
        std::mem::swap(&mut self.at, &mut had.0);
        std::mem::swap(&mut self.was, &mut had.1);
    }

    pub(crate) fn has_page(&self) -> bool {
        self.page.is_some()
    }
}

/// The panes of the conversation on screen, when it is there.
pub fn layout(s: &State) -> Option<&Layout> {
    let covered = covered(s) || page(s).is_some();
    let open = s.model.open.as_ref().filter(|_| !covered)?;
    s.panels.of.get(open)
}

/// The same of any conversation on screen.
pub(crate) fn layout_of<'a>(s: &'a State, key: &str) -> Option<&'a Layout> {
    if s.model.of(key).is_active() {
        return layout(s);
    }
    let there = !covers_all(s) && !crate::tabs::shows_page(s, key);
    s.panels.of.get(key).filter(|_| there)
}

pub fn layout_mut(s: &mut State) -> Option<&mut Layout> {
    let open = s.model.open.clone().filter(|_| !covered(s))?;
    Some(s.panels.of.entry(open).or_default())
}

/// The panes of the conversation of a column that is not the active one. What is done there takes no keyboard.
pub(crate) fn layout_beside<'a>(s: &'a mut State, key: &str) -> &'a mut Layout {
    s.panels.of.entry(key.to_string()).or_default()
}

pub fn is_visible(s: &State, pane: Pane) -> bool {
    page(s) == Some(pane) || layout(s).is_some_and(|l| l.visible(pane))
}

/// Opens it, or brings it in sight where it is.
pub fn show(s: &mut State, pane: Pane) {
    if is_page(pane) {
        s.panels.page = Some(pane);
        s.panels.fresh = Some(pane);
        return;
    }
    s.panels.page = None;
    let Some(l) = layout_mut(s) else { return };
    if l.is_popup(pane) {
        l.raise_popup(pane);
    } else if !l.visible(pane) {
        l.toggle(pane, PANE_SHARE);
    }
    touch(s, pane);
    s.panels.fresh = Some(pane);
}

/// Opens it, brings it in sight, or closes the one that is in sight.
pub fn toggle(s: &mut State, pane: Pane) {
    if is_visible(s, pane) {
        close(s, pane);
    } else {
        show(s, pane);
    }
}

/// Opens the page of this pane in a tab of its own, about the open conversation.
pub(crate) fn beside(s: &mut State, tx: &mut Tx, pane: Pane) {
    if let Some(open) = s.model.open.clone() {
        columns::open_place(s, tx, columns::Place::Pane(pane, open));
    }
}

pub fn close(s: &mut State, pane: Pane) {
    if page(s) == Some(pane) {
        s.panels.page = None;
        return;
    }
    if let Some(l) = layout_mut(s) {
        l.close_pane(pane);
    }
}

pub fn place(s: &mut State, pane: Pane, to: Placement) {
    let Some(l) = layout_mut(s) else { return };
    match to {
        Placement::Dock => l.send_to_dock(pane, PANE_SHARE),
        Placement::Tile => l.make_tile(pane, PANE_SHARE),
        Placement::Popup => l.pop_out(pane),
        Placement::Closed => l.close_pane(pane),
    }
    touch(s, pane);
}

/// The next action is about this one.
pub(crate) fn touch(s: &mut State, pane: Pane) {
    s.panels.at = Some(pane);
}

/// The pane an action is about: the one whose menu is open, the one touched last, or the one in sight.
pub(crate) fn subject(s: &State) -> Option<Pane> {
    if let Some(Surface::PanelPlace(pane)) = s.surface {
        return Some(pane);
    }
    let l = layout(s)?;
    let at = s.panels.at.filter(|p| l.visible(*p));
    let side = || l.active_side_pane().filter(|p| l.visible(*p));
    at.or_else(side).or_else(|| l.popups.last().map(|p| p.pane))
}

pub(crate) fn is_at(s: &State, to: Placement) -> bool {
    let at = subject(s).and_then(|p| Some(layout(s)?.placement(p)));
    at == Some(to)
}

/// What the sidebar takes of the window, the column of projects included.
pub(crate) fn side_width(s: &State, window: f32) -> f32 {
    match Width::of(window) {
        Width::Compact => 0.0,
        Width::Medium => GCOL_W,
        Width::Expanded if crate::hub::no_list(s) => match s.sidebar_hidden {
            true => 0.0,
            false => GCOL_W,
        },
        Width::Expanded => SIDEBAR_W + GCOL_W,
    }
}

/// The room for the conversation and its panes in a window of this size.
pub(crate) fn area(s: &State, (w, h): (f32, f32)) -> (f32, f32) {
    if let Some(room) = s.tabs.room.get() {
        return room;
    }
    let gap = match Width::of(w) {
        Width::Compact => 0.0,
        _ => SHEET_GAP,
    };
    let waiting = match crate::tabs::has_row(s) {
        true => moe_kit::columns::WAITING_H,
        false => 0.0,
    };
    (w - side_width(s, w) - gap, h - BAR_H - gap - gap - waiting)
}

/// The columns that have room, by their place in the tree: all of them, the conversation with the pane in use, or that pane alone.
pub fn columns(l: &Layout, at: Option<Pane>, wide: f32) -> Vec<usize> {
    let Node::Stack { children, .. } = &l.root else {
        return Vec::new();
    };
    let has = |n: &Node, pane| match n {
        Node::Tile { pane: p, .. } => *p == pane,
        Node::Stack { children, .. } => children
            .iter()
            .any(|c| matches!(c, Node::Tile { pane: p, .. } if *p == pane)),
    };
    let of = |pane| children.iter().position(|c| has(c, pane));
    let chat = of(Pane::Chat).unwrap_or_default();
    if !l.side_open() {
        return vec![chat];
    }
    if fits(wide, children.len()) {
        return (0..children.len()).collect();
    }
    let used = at.and_then(of).filter(|n| *n != chat);
    let used = used
        .or_else(|| l.active_side_pane().and_then(of))
        .or_else(|| (0..children.len()).rev().find(|n| *n != chat));
    match used {
        Some(used) if fits(wide, 2) => vec![chat, used],
        Some(used) => vec![used],
        None => vec![chat],
    }
}

pub(crate) fn at(s: &State) -> Option<Pane> {
    s.panels.at
}

/// A floating pane was taken by its head or its corner and went this far.
pub(crate) fn dragged(
    s: &mut State,
    pane: Pane,
    corner: bool,
    [x, y, w, h]: Place,
    [dx, dy]: [f32; 2],
    room: (f32, f32),
) {
    let to = if corner {
        Frame {
            pos: Some((x, y)),
            // Only as far as there is room from where it is: it grows, it does not go anywhere.
            size: ((w + dx).min(room.0 - x), (h + dy).min(room.1 - y)),
        }
    } else {
        Frame {
            pos: Some((x + dx, y + dy)),
            size: (w, h),
        }
    };
    let (x, y, w, h) = to.clamped(room);
    touch(s, pane);
    if let Some(l) = layout_mut(s) {
        l.raise_popup(pane);
        let frame = Frame {
            pos: Some((x, y)),
            size: (w, h),
        };
        l.set_popup_frame(pane, frame);
    }
}

/// What the page of a pane needs, in a tab that is not the active one.
fn need_beside(s: &State, key: &str) -> Need {
    let of = s.model.of(key);
    let session = Some(of.key()).filter(|id| !crate::columns::is_page(id));
    let tab = s.model.columns.all.iter().find(|c| c.key == key);
    let page = tab.and_then(|c| s.tabs.desk(c.no)).and_then(|d| d.page);
    let project = || {
        let info = s.model.session(session?)?;
        Some(crate::tree::project_of(info, s.model.grouped()))
    };
    let beside = |pane| layout_of(s, key).is_some_and(|l| l.visible(pane));
    // Of one that has no room nothing is read but what its shell says.
    let seen = crate::tabs::is_seen(s, key);
    let there = |pane| page == Some(pane) || seen && beside(pane);
    let activity = seen && beside(Pane::Activity);
    Need {
        session: session.map(String::from),
        terminal: page == Some(Pane::Terminal) || beside(Pane::Terminal),
        changes: there(Pane::Changes) || activity,
        runs: there(Pane::Tasks),
        tasks: project().filter(|_| there(Pane::Tasks)),
        digest: session.filter(|_| activity).map(|id| {
            let talk = s.model.conversations.get(id);
            let end = talk.and_then(|f| f.load.shown()).map_or(0, |c| c.end());
            let works = s.model.session(id).is_some_and(crate::tree::running);
            (end, works)
        }),
    }
}

/// Before each frame: what the panes on screen need, and what the ones that closed leave behind.
pub(crate) fn follow(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if let Some(pane) = s.panels.fresh.take() {
        tx.scroll_into_view(format!("panel-tab-{}", slug(pane)));
        if pane == Pane::Terminal {
            tx.focus_when_shown(term::screen_here(s), false);
        }
    }
    let there = |pane| is_visible(s, pane);
    let (tasks, activity) = (there(Pane::Tasks), there(Pane::Activity));
    let need = Need {
        session: s.model.open.clone(),
        terminal: there(Pane::Terminal),
        changes: there(Pane::Changes) || activity,
        runs: tasks,
        tasks: s.model.project_here().filter(|_| tasks),
        digest: activity.then(|| {
            let c = s.model.conversation().and_then(|(_, f)| f.load.shown());
            (c.map_or(0, |c| c.end()), s.model.running())
        }),
    };
    let was = std::mem::replace(&mut s.model.panes.need, need);
    let mut changed = false;
    for key in s.model.beside_open() {
        let need = need_beside(s, &key);
        let new = need.digest.is_some();
        let was = std::mem::replace(&mut s.model.panes_in(&key).need, need);
        if new && was.digest.is_none() {
            let asked = s.as_tab(&key, |s| s.send(now, Event::Context));
            changed |= asked.unwrap_or_default();
        }
    }
    if s.panels.was != s.model.open {
        s.panels.was.clone_from(&s.model.open);
        // What is being written about the lines of another folder does not go to this one.
        (s.changes.editing, s.changes.missing) = (None, None);
        (s.tasks.open, s.tasks.picked) = (None, None);
        s.term.focused = false;
    }
    if activity && was.digest.is_none() {
        changed |= s.send(now, Event::Context);
    }
    // Nobody reads the log any more.
    if !(tasks && s.tasks.open.is_some()) && s.model.output.is_some() {
        s.tasks.open = None;
        changed |= s.send(now, Event::Output(None));
    }
    for done in std::mem::take(&mut s.model.panes.done) {
        match done {
            Command::CommitChanges {
                session_id,
                message,
                ..
            } => changes::committed(s, &session_id, &message),
            Command::ReviewChanges {
                session_id,
                comments,
            } => changes::reviewed(s, &session_id, &comments),
            Command::SetProjectTasks { project, text } => tasks::saved(s, &project, &text),
            _ => {}
        }
    }
    changed |= tasks::follow(s);
    if let Some(page) = s.model.panes.page.take()
        && let Err(why) = tx.open_url(&page)
    {
        changed |= s.send(now, Event::Failed("write-pr", why.to_string()));
    }
    if let Some(opened) = s.model.panes.design_page.take() {
        crate::design::show_page(s, tx, &opened);
        changed = true;
    }
    changed |= crate::inside::follow(s, now, tx);
    changed |= crate::artifacts::follow(s);
    changed
}
