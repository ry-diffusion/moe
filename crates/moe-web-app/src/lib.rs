//! The moe-ui frame in a browser canvas (ADR 0099, card #722; ADR 0049 phase 4). Part 1 is read only: the session list, a transcript with
//! older-page paging and the board, over a daemon's `/v1` WebSocket.
//!
//! [`WebShell`] is a `ShellReads`/`ShellActions` over a [`Client`] and the protocol's mirrors. It is plain Rust: the headless test in
//! `tests/` drives it natively with a scripted client, and `socket` (wasm only) is the real WebSocket. Nothing here is linked by the daemon
//! or the native app.

mod actions;
pub mod compose;
pub mod link;
mod reads;
mod roster;
pub mod screens;
#[cfg(target_family = "wasm")]
pub mod entry;
#[cfg(target_family = "wasm")]
pub mod web_platform;
#[cfg(target_family = "wasm")]
pub mod socket;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

use gpui::component::input::{InputState, TextareaState};
use gpui::prelude::*;
use gpui::{Context, Entity, FocusHandle, IntoElement, ListState, Render, ScrollHandle, Window};
use moe_proto::client::{BoardMirror, Client, FIRST_PAGE, ItemWindow, OLDER_PAGE, SessionMirror};
use moe_proto::{Envelope, SessionRead};
use moe_ui::Ui;

pub use compose::Scope;
pub use roster::Roster;
pub use screens::Screen;

/// The font files the web platform lacks (it has no system fonts), embedded: Moe's own Atkinson Hyperlegible Next (OFL).
pub const FONTS: [&[u8]; 4] = [
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf"),
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf"),
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf"),
];

/// The window of a read-only client: what the daemon said, folded into mirrors, drawn by `Ui::frame`.
pub struct WebShell {
    pub(crate) ui: Ui,
    pub(crate) i18n: moe_i18n::I18n,
    pub(crate) list: ListState,
    pub(crate) input: Entity<InputState>,
    pub(crate) textarea: Entity<TextareaState>,
    pub(crate) focus: FocusHandle,
    pub(crate) selected: HashSet<u64>,
    pub(crate) scroll: ScrollHandle,
    pub(crate) search: moe_ui::search::SbSearch,
    pub(crate) toasts: moe_ui::toast::Toasts,
    pub(crate) res: moe_ui::taskmgr::ResData,
    pub(crate) layouts: HashMap<u64, moe_ui::tiles::Layout>,
    pub(crate) open: HashSet<(u64, usize)>,
    pub(crate) current: Option<u64>,
    pub(crate) board_project: Option<std::path::PathBuf>,
    pub(crate) now_ms: Cell<u64>,
    pub(crate) client: Box<dyn Client>,
    pub(crate) scope: Scope,
    /// The host this page reaches, for the title bar's pill (card #749): the page's own address, set by the entry.
    pub(crate) host: Option<String>,
    pub(crate) screen: Screen,
    /// The sidebar's tab. The browser shows no tab switch (`tabs_enabled` is false), so it stays on Chat there; the offscreen scenes of
    /// `moe-snapshot` (card #816) set Code to draw the projects.
    pub(crate) tab: moe_ui::tab::MainTab,
    pub(crate) single_window: bool,
    pub(crate) settings_view: Option<Entity<moe_ui::settings::SettingsView<WebShell>>>,
    pub(crate) attachments: Vec<compose::Attached>,
    pub(crate) next_attachment: u64,
    pub(crate) pending: HashMap<moe_proto::RequestId, compose::Pending>,
    /// Text pasted from the clipboard, waiting for the next frame to go into the box (it needs the window).
    pub(crate) paste_text: String,
    /// How many times the clipboard was read: only the paste handler reads it (a test holds that).
    pub clipboard_reads: u32,
    pub(crate) board: BoardMirror,
    pub(crate) sessions: SessionMirror,
    pub(crate) roster: Roster,
    rows_cache: RefCell<HashMap<u64, ((bool, u64), Rc<Vec<(usize, usize)>>)>>,
}

impl WebShell {
    pub fn new(client: Box<dyn Client>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            ui: Ui::default(),
            i18n: moe_i18n::I18n::new(moe_i18n::Lang::En),
            list: ListState::new(0, gpui::ListAlignment::Bottom, gpui::px(100.)),
            input: cx.new(|cx| InputState::new(window, cx)),
            textarea: cx.new(|cx| TextareaState::new(window, cx)),
            focus: cx.focus_handle(),
            selected: HashSet::new(),
            scroll: ScrollHandle::new(),
            search: moe_ui::search::SbSearch::default(),
            toasts: moe_ui::toast::Toasts::default(),
            res: moe_ui::taskmgr::ResData::default(),
            layouts: HashMap::new(),
            open: HashSet::new(),
            current: None,
            board_project: None,
            now_ms: Cell::new(0),
            client,
            scope: Scope::Unknown,
            host: None,
            screen: Screen::Chat,
            tab: moe_ui::tab::MainTab::Chat,
            single_window: true,
            settings_view: None,
            attachments: Vec::new(),
            next_attachment: 0,
            pending: HashMap::new(),
            paste_text: String::new(),
            clipboard_reads: 0,
            board: BoardMirror::default(),
            sessions: SessionMirror::default(),
            roster: Roster::default(),
            rows_cache: RefCell::default(),
        }
    }

    /// Shows the sidebar's `tab` (card #816: the snapshot scenes draw the Code tab's projects).
    pub fn set_main_tab(&mut self, tab: moe_ui::tab::MainTab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    /// Names the host in the title bar's pill (card #749).
    pub fn set_host(&mut self, host: impl Into<String>) {
        self.host = Some(host.into());
    }

    /// Sets the shell's clock (the screens have none that works on wasm32).
    pub fn set_now_ms(&self, ms: u64) {
        self.now_ms.set(ms);
    }

    /// One turn: ask for what the mirrors lack, fold in what arrived, and redraw when something changed. Returns true when it did.
    pub fn pump(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed_scope = false;
        if self.board.needs_fetch() {
            let id = self.client.send(moe_proto::Command::BoardSnapshot { project: None, card: None, lanes: vec![], all: Some(true) });
            self.board.fetch_sent(id);
        }
        if self.sessions.needs_list() {
            let id = self.client.send(SessionMirror::list_command());
            self.sessions.list_sent(id);
        }
        if let Some(key) = self.current.and_then(|id| self.roster_key(id)) {
            self.sessions.want(&key);
        }
        for (key, cmd) in self.sessions.wanted(FIRST_PAGE) {
            let id = self.client.send(cmd);
            self.sessions.sent(&key, id);
        }
        let scope = Scope::parse(self.client.scope().as_deref());
        if scope != self.scope {
            self.scope = scope;
            changed_scope = true;
        }
        let arrived: Vec<Envelope> = self.client.poll();
        let mut changed = changed_scope;
        for env in arrived {
            match &env.event {
                moe_proto::Event::Reply { id, reply } => changed |= self.answered(*id, Ok(reply.clone()), cx),
                moe_proto::Event::Error { id: Some(id), error } => changed |= self.answered(*id, Err(error.clone()), cx),
                _ => {}
            }
            changed |= self.board.apply(env.clone());
            changed |= self.sessions.apply(env);
        }
        if changed {
            self.roster.sync(&self.sessions);
            cx.notify();
        }
        changed
    }

    #[cfg(test)]
    fn board_cards_len(&self) -> usize {
        self.board.cards().len()
    }

    fn roster_key(&self, id: u64) -> Option<String> {
        use moe_proto::SessionsRead as _;
        self.roster.get(id).map(|s| s.key().to_string())
    }

    pub(crate) fn select(&mut self, id: u64, cx: &mut Context<Self>) {
        self.current = Some(id);
        self.board_project = None;
        cx.notify();
        self.pump(cx);
    }

    pub(crate) fn toggle(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        if !self.open.remove(&(sid, idx)) {
            self.open.insert((sid, idx));
        }
        cx.notify();
    }

    /// Asks for the page before the window of `sid` (once). True when the window has older items.
    pub(crate) fn ask_older(&mut self, sid: u64) -> bool {
        let Some(key) = self.roster_key(sid) else { return false };
        let older = self.sessions.session(&key).is_some_and(|m| m.is_fetched() && m.has_older());
        if older && let Some(cmd) = self.sessions.older(&key, OLDER_PAGE) {
            let id = self.client.send(cmd);
            self.sessions.sent(&key, id);
        }
        older
    }

    pub(crate) fn items_of<'a>(&'a self, s: &'a dyn SessionRead) -> ItemWindow<'a> {
        match self.sessions.session(s.key()) {
            Some(m) if m.is_fetched() => m.window(),
            _ => ItemWindow::whole(&s.transcript().items),
        }
    }

    pub(crate) fn items_rev(&self, s: &dyn SessionRead) -> (bool, u64) {
        match self.sessions.session(s.key()).filter(|m| m.is_fetched()) {
            Some(m) => (true, m.rev()),
            None => (false, s.transcript().items.rev()),
        }
    }

    pub(crate) fn chat_rows(&self, s: &dyn SessionRead) -> Rc<Vec<(usize, usize)>> {
        let rev = self.items_rev(s);
        if let Some((r, rows)) = self.rows_cache.borrow().get(&s.id())
            && *r == rev
        {
            return rows.clone();
        }
        let win = self.items_of(s);
        let mut rows = moe_ui::chat::rows_in(win, |_| false);
        // The tail of a run whose head is on an older page stays out until the head is here.
        if win.has_older() && rows.first().is_some_and(|&(a, _)| matches!(win.get(a), Some(moe_core::Item::Tool(_) | moe_core::Item::Agent { .. }))) {
            rows.remove(0);
        }
        let rows = Rc::new(rows);
        self.rows_cache.borrow_mut().insert(s.id(), (rev, rows.clone()));
        rows
    }

    pub(crate) fn board_head(&self, project: &Path, cards: &[moe_proto::CardView]) -> moe_ui::board_view::BoardHead {
        let picker = || moe_ui::board_view::PickerView { icon: None, label: String::new() };
        let waiting = cards.iter().filter(|c| c.lane == moe_proto::Lane::NeedsYou).count();
        let wip = cards.iter().filter(|c| c.lane == moe_proto::Lane::Building).count();
        moe_ui::board_view::BoardHead {
            name: project.file_name().map_or_default(|n| n.to_string_lossy().into_owned()),
            icon_file: None,
            wip,
            wip_max: 0,
            waiting,
            gates: 0,
            gates_max: 0,
            machine: moe_ui::board_view::MachineHead::default(),
            machine_workers: None,
            orchestrator: picker(),
            workers: picker(),
            reviewers: picker(),
            auto_on: false,
            extras_on: false,
            status: moe_ui::board::OrchStatus { state: String::new(), line: String::new(), is_error: false, busy: false, running: false },
        }
    }
}

impl Render for WebShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.pump(cx);
        let frame = Ui::frame(self, window, cx);
        let overlay = self.screen_overlay(cx);
        gpui::div().relative().size_full().child(frame).children(overlay)
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_writes;

/// The host of a `ws://host:port/...` or `wss://host/...` URL, without the port: what the title bar's pill names (card #749).
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = if authority.starts_with('[') { authority.split(']').next().map(|h| format!("{h}]"))? } else { authority.rsplit_once(':').map_or(authority, |(h, _)| h).to_string() };
    (!host.is_empty()).then_some(host)
}
