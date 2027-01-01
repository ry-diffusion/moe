//! What the window keeps of each tab (ADR 0234): the page it is at and what the person has in hand there. The one of the active tab is in
//! [`State`] itself, so what only knows one page is right as it is; the others wait in a [`Desk`]. What the model keeps of each is in
//! [`columns`](crate::columns), and the two always change together.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use moe_core::tiles::Pane;
use moe_engine::wire::Size;
use rune::{El, ScrollPos, TextEdit, Tx};
use rune_kit::{Kit, KitExt};

use crate::app::State;
use crate::browser::OWN;
use crate::code::Code;
use crate::columns::{Column, Place};
use crate::files::Files;
use crate::model::Event;
use crate::panes::Panes;
use crate::sheets::Sheets;
use crate::tree::{Tool, ViewId};
use crate::view::tab::{Drawn, Last, Look};
use crate::{board, panel, sheets, views};

/// What is of one tab while another is the active one. Each of these has the place of the same name in [`State`].
#[derive(Default)]
pub(crate) struct Desk {
    pub(crate) board: board::Form,
    pub(crate) files: Files,
    pub(crate) code: Code,
    pub(crate) views: views::At,
    sheets: sheets::Form,
    /// The page of a pane that is in it.
    pub(crate) page: Option<Pane>,
    /// It has nothing in it, and asks what to open.
    pub(crate) asks: bool,
    had: panel::Had,
    changes: crate::changes::Form,
    tasks: crate::tasks::Form,
    design: crate::design::Form,
    plugins: crate::plugins::Form,
}

/// The fields that are of a tab.
fn fields<'a>(
    board: &'a mut board::Form,
    (files, code): (&'a mut Files, &'a mut Code),
    address: &'a mut TextEdit,
    sheets: &'a mut sheets::Form,
) -> impl Iterator<Item = &'a mut TextEdit> {
    let find = code.find.as_mut().map(|f| &mut f.words);
    let all = [
        &mut board.query,
        &mut board.ask,
        &mut board.decision,
        &mut files.query,
        &mut code.text,
        address,
        &mut sheets.watch.url,
        &mut sheets.rules.text,
    ];
    all.into_iter().chain(find)
}

impl Desk {
    /// A field that says it has the keyboard takes it back, and the keyboard goes to another tab.
    fn lets_go(&mut self) {
        let code = (&mut self.files, &mut self.code);
        let (board, sheets) = (&mut self.board, &mut self.sheets);
        for field in fields(board, code, &mut self.views.address, sheets) {
            field.focused = false;
        }
    }
}

#[derive(Default)]
pub(crate) struct Tabs {
    /// The number of the one whose things are in [`State`].
    pub(crate) no: u32,
    desks: HashMap<u32, Box<Desk>>,
    /// Where each part of each was scrolled to, by the number of the tab and the name of the part.
    scrolls: HashMap<(u32, String), f32>,
    /// These were off the screen, and go back to where they were as soon as they are there again.
    returns: HashSet<(u32, String)>,
    /// The pages of the ones that are beside, as they are drawn before each frame.
    pub(crate) drawn: HashMap<u32, (Look, El)>,
    /// How many of them were drawn since the app opened.
    pub(crate) draws: u64,
    /// Whether they are as the screen has them.
    pub(crate) pages: Cell<Drawn>,
    /// The panes beside the conversations of the ones that are beside, drawn the same way, and the ones the last screen had.
    pub(crate) panes: HashMap<(String, Pane), (Look, El)>,
    pub(crate) rests: RefCell<Vec<(String, Pane, Kit)>>,
    /// What the last frame was drawn with.
    pub(crate) last: RefCell<Option<Last>>,
    /// The numbers of the tabs that were in the last frame.
    pub(crate) seen: RefCell<Vec<u32>>,
    /// The room of the tab whose page is being drawn. A page that is no tab has the one of the window.
    pub(crate) room: Cell<Option<(f32, f32)>>,
    /// That one is the first at the left.
    pub(crate) first: Cell<bool>,
    /// The keyboard may still be in the tab that was left.
    pub(crate) lets_go: Cell<bool>,
    /// The window has room for its list beside the page, however narrow a tab is.
    pub(crate) wide: Cell<bool>,
}

fn trade(s: &mut State, desk: &mut Desk) {
    use std::mem::swap;
    swap(&mut s.board, &mut desk.board);
    swap(&mut s.files, &mut desk.files);
    swap(&mut s.code, &mut desk.code);
    swap(&mut s.sheets, &mut desk.sheets);
    swap(&mut s.asks, &mut desk.asks);
    s.views.trade(&mut desk.views);
    s.panels.trade(&mut desk.page, &mut desk.had);
    s.changes.trade(&mut desk.changes);
    s.tasks.trade(&mut desk.tasks);
    swap(&mut s.inside.design, &mut desk.design);
    swap(&mut s.inside.plugins, &mut desk.plugins);
}

/// The model has another tab in hand, or there are fewer of them: what the window has goes with it.
pub(crate) fn follow(s: &mut State) {
    if s.model.parked {
        return;
    }
    let (now, was) = (s.model.columns.now, s.tabs.no);
    if s.tabs.desks.is_empty() && !s.model.columns.all.is_empty() {
        // The one that had the window for itself is in a tab, and its parts are drawn anew.
        s.tabs.goes_back(was);
    }
    if now != was {
        let new = s.tabs.desks.remove(&now).unwrap_or_else(|| {
            let mut desk = Box::new(Desk::default());
            desk.board.shown_as(&s.board);
            desk
        });
        let mut desk = new;
        trade(s, &mut desk);
        desk.lets_go();
        s.tabs.no = now;
        s.tabs.desks.insert(was, desk);
        // What had the keyboard, or was open over the page, was of the one that was left.
        (s.views.focused, s.term.focused) = (false, false);
        s.surface
            .take_if(|open| open.is_of_talk() || board::is_about(*open));
        s.at_end = s.model.at_end;
        s.tabs.drawn.remove(&now);
    }
    let all = &s.model.columns.all;
    if all.is_empty() && !s.tabs.desks.is_empty() {
        s.tabs.goes_back(now);
    }
    let there = |no: &u32| *no == now || all.iter().any(|c| c.no == *no);
    s.tabs.desks.retain(|no, _| there(no));
    s.tabs.drawn.retain(|no, _| there(no));
    s.tabs.scrolls.retain(|at, _| there(&at.0));
}

impl Tabs {
    fn goes_back(&mut self, no: u32) {
        let all = self.scrolls.keys().filter(|at| at.0 == no);
        self.returns.extend(all.cloned());
    }

    /// The ones that are in this frame.
    pub(crate) fn sees<T>(&self, now: u32, all: &[Column], drawn: &[(String, T)]) {
        let mut seen = self.seen.borrow_mut();
        seen.clear();
        let shown = all.iter().filter(|c| drawn.iter().any(|d| d.0 == c.key));
        seen.extend(shown.map(|c| c.no));
        if seen.is_empty() {
            seen.push(now);
        }
    }

    pub(crate) fn desk(&self, no: u32) -> Option<&Desk> {
        self.desks.get(&no).map(|d| &**d)
    }

    /// The View that the first of these tabs shows, and the room it has there.
    pub(crate) fn view_beside(
        &self,
        keys: &[String],
        all: &[Column],
    ) -> Option<(u16, Option<Size>)> {
        let shown = all.iter().filter(|c| keys.contains(&c.key));
        let mut views = shown.filter_map(|c| {
            let views = &self.desk(c.no)?.views;
            let open = views.open.filter(|no| views.page && *no < OWN)?;
            Some((open, views.room))
        });
        views.next()
    }

    /// The page of a View has this room, in the tab with this number.
    pub(crate) fn view_has(&mut self, no: u32, room: Size) -> bool {
        let desk = self.desks.get_mut(&no).filter(|_| no != self.no);
        desk.map(|d| d.views.room = Some(room)).is_some()
    }

    /// The code of each tab that is not the active one.
    pub(crate) fn codes(&mut self) -> impl Iterator<Item = &mut Code> {
        self.desks.values_mut().map(|d| &mut d.code)
    }

    /// What is heard of the views is of whichever tab asked.
    pub(crate) fn heard(&mut self, env: &moe_proto::Envelope) {
        for desk in self.desks.values_mut() {
            desk.views.heard(env);
        }
    }
}

/// The tab that something is drawn in, for what is drawn after its page is.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct InTab(pub(crate) Option<u32>);

impl KitExt for InTab {
    fn derive(_: &Kit) -> Self {
        Self::default()
    }
}

/// What the rows of a page read: they are drawn after the page is, when what it has in hand may be back in its place.
pub(crate) struct Here<'a> {
    pub(crate) board: &'a board::Form,
    pub(crate) files: &'a Files,
    pub(crate) code: &'a Code,
    pub(crate) sheets: &'a Sheets,
    pub(crate) panes: &'a Panes,
    /// The conversation it is about.
    pub(crate) open: Option<&'a str>,
    /// The project of its page.
    pub(crate) of: Option<&'a str>,
    /// The issue whose page is open.
    pub(crate) card: Option<i64>,
    /// The issues of the project are in it.
    pub(crate) issues: bool,
    pub(crate) pane: Option<Pane>,
    /// The Views are in it, the results are, and the one of them that is open.
    pub(crate) views: (bool, bool, Option<i64>),
}

impl State {
    /// What the tab with this number has in hand while it is not the active one.
    fn desk_of(&self, no: u32) -> Option<&Desk> {
        self.tabs.desk(no).filter(|_| no != self.tabs.no)
    }

    /// What the tab that this is drawn in has in hand, the active one or another.
    pub(crate) fn tab(&self, k: &Kit) -> Here<'_> {
        self.tab_of(k.ext::<InTab>().0.unwrap_or(self.tabs.no))
    }

    /// The same of the tab with this number.
    pub(crate) fn tab_of(&self, no: u32) -> Here<'_> {
        let aside = || {
            let mut all = self.model.columns.all.iter();
            let key = &all.find(|c| c.no == no)?.key;
            self.model.asides.get(key)
        };
        let other = self.tabs.desk(no).filter(|_| no != self.tabs.no);
        match other.zip(aside()) {
            Some((desk, aside)) => Here {
                board: &desk.board,
                files: &desk.files,
                code: &desk.code,
                sheets: &aside.sheets,
                panes: &aside.panes,
                open: aside.open.as_deref(),
                of: aside.project(),
                card: desk.board.issue(),
                issues: aside.board.is_some(),
                pane: desk.page,
                views: {
                    let v = &desk.views;
                    (v.page, v.results, v.saved.as_ref().map(|v| v.id))
                },
            },
            None => Here {
                board: &self.board,
                files: &self.files,
                code: &self.code,
                sheets: &self.model.sheets,
                panes: &self.model.panes,
                open: self.model.open.as_deref(),
                of: self.model.board.as_deref().or(self.model.focused()),
                card: board::page(self),
                issues: self.model.board.is_some(),
                pane: panel::page(self),
                views: {
                    let v = &self.views;
                    (v.page, v.results, v.saved.as_ref().map(|v| v.id))
                },
            },
        }
    }

    /// Does this as if the tab with this key were the active one, with nothing open over it. `None` when it is, or there is no such tab.
    pub(crate) fn as_tab<T>(&mut self, key: &str, does: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let swapped = self.model.swap_in(key)?;
        let (was, no) = (self.tabs.no, self.model.columns.now);
        let mut desk = self.tabs.desks.remove(&no).unwrap_or_default();
        trade(self, &mut desk);
        self.tabs.no = no;
        let (surface, at_end) = (self.surface.take(), self.at_end);
        let out = does(self);
        (self.surface, self.at_end, self.tabs.no) = (surface, at_end, was);
        trade(self, &mut desk);
        self.tabs.desks.insert(no, desk);
        self.model.swap_out(swapped);
        Some(out)
    }
}

/// The active tab shows a page, and not its conversation.
pub(crate) fn is_page(s: &State) -> bool {
    s.asks || has_page(s)
}

fn has_page(s: &State) -> bool {
    s.model.board.is_some()
        || s.files.shelf.is_some()
        || s.views.page
        || board::page(s).is_some()
        || s.panels.has_page()
}

/// The same of the tab with this key.
pub(crate) fn shows_page(s: &State, key: &str) -> bool {
    let Some(aside) = s.model.asides.get(key) else {
        return is_page(s);
    };
    let desk = s.model.columns.all.iter().find(|c| c.key == key);
    let desk = desk.and_then(|c| s.tabs.desk(c.no));
    let desk = desk.is_some_and(|d| {
        let files = d.files.shelf.is_some();
        d.asks || files || d.views.page || d.page.is_some() || d.board.has_page()
    });
    aside.board.is_some() || desk || crate::columns::is_page(key)
}

/// What is on the screen is in a tab: there is more than one, and nothing is over all of them.
pub(crate) fn has_tabs(s: &State) -> bool {
    !s.model.columns.all.is_empty() && !s.phone.get() && !panel::covers_all(s)
}

/// The ones that have no room are in a row over the others. With room for one alone its bar says how many they are.
pub(crate) fn has_row(s: &State) -> bool {
    has_tabs(s) && s.columns_fit.get() > 1 && crate::columns::hidden(s) > 0
}

/// The page of this tab is inside of something, which an arrow goes back to: its X closes the tab, and not the page.
pub(crate) fn has_up(s: &State) -> bool {
    let page = is_page(s);
    let inside = board::page(s).is_some() || s.files.path.is_some();
    let inside = inside || s.views.page && s.views.inside();
    let mut before = s.model.back.iter().filter(|id| !s.model.columns.has(id));
    page && (inside || before.next().is_some() || s.model.open.is_some())
}

/// What is in the tab with this key, to open it again. `None`: nothing is.
pub(crate) fn place(s: &State, key: &str) -> Option<Place> {
    let no = s.model.columns.all.iter().find(|c| c.key == key)?.no;
    let here = s.tab_of(no);
    let views = match s.desk_of(no) {
        Some(desk) => (desk.views.page, desk.views.open),
        None => (s.views.page, s.views.open),
    };
    let talk = here.open.map(String::from);
    let of = here.of.map(String::from);
    if let Some(id) = here.card {
        return Some(Place::Issue(id, s.model.card_of(id)?.project.clone()));
    }
    if let Some(shelf) = here.files.shelf {
        return Some(match here.files.path.clone() {
            Some(path) => Place::File(shelf, path, of?),
            None => Place::Tool(Tool::Shelf(shelf), of?),
        });
    }
    if views.0 {
        let saved = here.views.2.map(ViewId::Saved);
        return Some(Place::View(saved.or(views.1.map(ViewId::Live)), of?));
    }
    if here.issues {
        return Some(Place::Tool(Tool::Board, of?));
    }
    match here.pane {
        Some(pane) => Some(Place::Pane(pane, talk?)),
        None => talk.map(Place::Talk),
    }
}

/// The project of what is in the tab, when it is of one.
pub(crate) fn project(s: &State) -> Option<String> {
    if is_page(s) {
        return s.model.focused().map(String::from);
    }
    project_of_talk(s, s.model.open.as_deref()?)
}

pub(crate) fn project_of_talk(s: &State, key: &str) -> Option<String> {
    let info = s.model.session(key).filter(|i| !crate::tree::in_chats(i))?;
    Some(crate::tree::project_of(info, s.model.grouped()))
}

/// What is in this tab, in words.
pub(crate) fn name(s: &State, key: &str) -> String {
    let aside = s.model.asides.get(key);
    let no = s.model.columns.all.iter().find(|c| c.key == key);
    let desk = no
        .and_then(|c| s.tabs.desk(c.no))
        .filter(|_| aside.is_some());
    let shelf = desk.map_or(s.files.shelf, |d| d.files.shelf);
    let views = desk.map_or(s.views.page, |d| d.views.page);
    let pane = desk.map_or(panel::page(s), |d| d.page);
    let board = aside.map_or(s.model.board.is_some(), |a| a.board.is_some());
    if desk.map_or(s.asks, |d| d.asks) {
        return s.i18n.t("tab-new");
    }
    if let Some(shelf) = shelf {
        return s.i18n.t(&format!("shelf-{}", shelf.slug()));
    }
    if views {
        return s.i18n.t("view-title");
    }
    if board {
        return s.i18n.t("board-title");
    }
    if let Some((pane, _)) = pane.and_then(panel::about_pane) {
        return pane.name(&s.i18n);
    }
    let info = s.model.of(key).info();
    info.map_or_else(String::new, |i| i.title.clone())
}

/// The name of a part of the page on the screen that scrolls: with tabs two of them may have one.
pub(crate) fn part(s: &State, name: &str) -> String {
    if s.model.columns.all.is_empty() {
        name.into()
    } else {
        format!("{name}-tab-{}", s.tabs.no)
    }
}

/// The element the active tab is in, when there are others beside it with parts of the same names.
fn scope(s: &State) -> Option<String> {
    let some = has_tabs(s) && s.tabs.seen.borrow().len() > 1;
    let key = s.model.tab_key().filter(|_| some)?;
    Some(crate::view::column_key(key))
}

/// The keyboard goes to this part of the active tab.
pub(crate) fn focus(s: &State, tx: &mut Tx, key: impl Into<String>, ring: bool) {
    match scope(s) {
        Some(tab) => tx.focus_in(tab, key, ring),
        None => tx.focus(key, ring),
    }
}

/// The same, as soon as it is there.
pub(crate) fn focus_when_shown(s: &State, tx: &mut Tx, key: impl Into<String>, ring: bool) {
    match scope(s) {
        Some(tab) => tx.focus_when_shown_in(tab, key, ring),
        None => tx.focus_when_shown(key, ring),
    }
}

/// This part of the active tab comes into sight.
pub(crate) fn scroll_into_view(s: &State, tx: &mut Tx, key: impl Into<String>) {
    match scope(s) {
        Some(tab) => tx.scroll_into_view_in(tab, key),
        None => tx.scroll_into_view(key),
    }
}

/// A part that scrolls, which is where it was when its tab is on the screen again.
pub(crate) fn scrolls(s: &State, name: &str, e: El) -> El {
    let (at, key) = ((s.tabs.no, name.to_string()), part(s, name));
    e.key(key.clone())
        .on_scroll_offset_state(move |s: &mut State, pos: ScrollPos, tx: &mut Tx| {
            let to = s.tabs.scrolls.get(&at).copied().unwrap_or_default();
            let y = pos.offset[1];
            // It comes with its words, and until they are there is nowhere to go to.
            if s.tabs.returns.contains(&at) && to > 0.0 {
                let most = pos.max[1];
                if most >= to || y > 0.0 {
                    s.tabs.returns.remove(&at);
                }
                if most > 0.0 && y <= 0.0 {
                    tx.scroll_to_y(key.clone(), to);
                }
                return;
            }
            tx.live_only();
            s.tabs.returns.remove(&at);
            s.tabs.scrolls.insert(at.clone(), y);
        })
}

/// Before each frame: a tab with nothing in it has what it had before, or closes; and the ones that left the screen remember where they were.
pub(crate) fn settle(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    follow(s);
    // What was opened in the one that asked has its place.
    s.asks &= !has_page(s) && s.model.open.is_none() && !s.model.columns.all.is_empty();
    if s.tabs.lets_go.take() {
        let here = s.model.tab_key().map(crate::view::column_key);
        let at = tx.focused_path().unwrap_or_default();
        let mut others = s.model.columns.all.iter();
        let others = others.any(|c| {
            let of = crate::view::column_key(&c.key);
            here.as_ref() != Some(&of) && at.split('/').any(|part| part == of)
        });
        // The press was on a field of this one, which takes the keyboard with the next frame.
        let code = (&mut s.files, &mut s.code);
        let mut ours = fields(&mut s.board, code, &mut s.views.address, &mut s.sheets);
        if others && !ours.any(|f| f.focused) {
            tx.blur();
        }
    }
    if !panel::covers_all(s) {
        s.model.is_under(is_page(s));
    }
    let gone: Vec<u32> = {
        let seen = s.tabs.seen.borrow();
        let all = s.tabs.scrolls.keys().map(|at| at.0);
        all.filter(|no| !seen.contains(no)).collect()
    };
    for no in gone {
        s.tabs.goes_back(no);
    }
    if s.model.columns.all.is_empty() || panel::covers_all(s) || is_page(s) {
        return false;
    }
    let blank = s.model.tab_key().is_some_and(crate::columns::is_page);
    blank && s.send(now, Event::LeavePane)
}

/// This tab has room on the screen.
pub(crate) fn is_seen(s: &State, key: &str) -> bool {
    let all = &s.model.columns;
    let shown = all.all.get(all.shown(s.columns_fit.get()));
    has_tabs(s) && shown.is_some_and(|all| all.iter().any(|c| c.key == key))
}

/// The keys of the conversations that are on the screen beside the active tab.
pub(crate) fn talks_seen(s: &State) -> Vec<String> {
    let mut all = s.model.talks_beside();
    all.retain(|key| is_seen(s, key) && !shows_page(s, key));
    all
}

/// The keys of the tabs that are on the screen with a page and are not the active one.
pub(crate) fn pages_beside(s: &State) -> Vec<String> {
    let all = &s.model.columns;
    if s.phone.get() || panel::covers_all(s) || all.all.len() < 2 {
        return Vec::new();
    }
    let shown = all.all.get(all.shown(s.columns_fit.get()));
    let shown = shown.unwrap_or_default().iter().filter(|c| c.no != all.now);
    let keys = shown.map(|c| c.key.clone());
    keys.filter(|key| shows_page(s, key)).collect()
}
