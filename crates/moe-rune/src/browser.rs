//! The person's own pages (card MOE-1357): any site, with their sign-ins, each a view of this window. The page is a web view of this computer
//! (ADR 0166, item 7) or one of Moe's engine drawn here (ADR 0203), which whoever starts the window brings; here are its address, its buttons,
//! what the person does in it and the element they pick on it.
//!
//! They have numbers of their own among the views ([`OWN`]): no Host, no agent and no other device hears of them.

use std::path::PathBuf;
use std::rc::Rc;

use moe_core::web::page_for;
pub use moe_engine::wire::{Edit, Hand, Held, News, Shape};
use moe_proto::{ViewDriver, ViewInfo};
use rune::{
    FileDialogOptions, Ime, Key, Mods, NativeSurface, NativeView, TextEdit, Tx, WakeKey, Waker,
};

use crate::acts::{Job, may_pick};
use crate::app::State;
use crate::model::{Event, LOOK_AFTER, PLACE_AFTER};
use crate::project::answered;
use crate::tree::ViewId;
use crate::view::composer::focus_box;
use crate::writes::{OPEN_FILE, WEB_FILES};

/// Beside the one of `app.rs`.
const PLACE: WakeKey = WakeKey::new(3);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Go {
    To(String),
    Back,
    Forward,
    Reload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    /// What is said of the element in a message.
    Element(String),
    /// The person gave up, on the page.
    Nothing,
}

/// How far the page that was asked for is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Opening {
    /// On its way: how much of it is here, from 0 to 1.
    Goes(f32),
    There,
    Failed,
}

/// Why there is no page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failed {
    /// Nobody answered at this address.
    Silent(String),
    /// What the system said of it.
    Other(String),
    /// Not an address of the web.
    Refused,
}

/// A page on screen. Dropping it closes it.
pub trait Page {
    /// An error when it cannot even try.
    fn go(&self, to: Go) -> Result<(), String>;
    fn opening(&self) -> Opening;
    fn address(&self) -> Option<String>;
    fn title(&self) -> Option<String> {
        None
    }
    fn pick(&self, on: bool);
    /// What was picked since the last call.
    fn picked(&self) -> Option<Picked>;
    /// Why it did not come, when the page knows.
    fn why(&self) -> Option<Failed> {
        None
    }

    /// The frames of a page drawn here (ADR 0203). `None`: it is a view of its own, shown in its place, and the rest is
    /// done by the system.
    fn surface(&self) -> Option<NativeSurface> {
        None
    }
    fn resize(&self, _width: f32, _height: f32, _scale: f32) {}
    fn hand(&self, _hand: Hand) {}
    fn cursor(&self) -> Shape {
        Shape::Default
    }
    /// What it did since the last call.
    fn news(&self) -> Vec<News> {
        Vec::new()
    }
    /// The answer of [`News::Files`]; no file is the person giving up.
    fn chose(&self, _ask: u64, _files: Vec<PathBuf>) {}
    /// Whether it is out of sight: it need not be drawn then.
    fn hidden(&self, _hidden: bool) {}
    /// What drew it ended.
    fn gone(&self) -> bool {
        false
    }
}

/// Makes a page in this place, and calls the waker when it has news. `Ok(None)`: the place is not in a window yet.
pub type Opens = Rc<dyn Fn(&NativeView, &str, Waker) -> Result<Option<Box<dyn Page>>, String>>;

/// What this computer has of the engine of the agents' browser.
#[derive(Clone, Debug, PartialEq)]
pub enum EngineHas {
    /// There is no build of it for this system, or this Moe does not carry its programs.
    Unsupported,
    NoPrograms,
    /// What a download takes, and what it takes on the disk after.
    Absent {
        download: u64,
        disk: u64,
    },
    Getting {
        done: u64,
        total: u64,
    },
    Installed {
        version: String,
    },
    Failed {
        why: String,
        download: u64,
        disk: u64,
    },
}

/// The setting and the download, as whoever starts the window keeps them. Nothing is downloaded unless [`Engine::install`] is called.
pub trait Engine {
    fn has(&self) -> EngineHas;
    /// Whether agents' pages use it. Off until the person turns it on.
    fn on(&self) -> bool;
    fn set_on(&self, on: bool);
    fn install(&self, news: rune::Waker);
    fn cancel(&self);
    fn remove(&self);
}

/// The views from this number on are of this window alone.
pub const OWN: u16 = 1 << 15;

#[derive(Default)]
pub struct Browser {
    /// `None`: there is no web view on this system.
    pub opens: Option<Opens>,
    pub tabs: Vec<Tab>,
    /// The pages the agents drive.
    pub agent: crate::agent_browser::Agents,
    /// The engine of the views (ADR 0194), of this computer. `None`: this window has no say on it.
    pub engine: Option<std::rc::Rc<dyn Engine>>,
    /// As the last frame saw it.
    engine_was: Option<EngineHas>,
    /// How many views this window made.
    made: u16,
}

impl Browser {
    pub(crate) fn number(&mut self) -> u16 {
        self.made = (self.made + 1) % OWN;
        OWN + self.made
    }
}

#[derive(Default)]
pub struct Tab {
    /// Its number among the views.
    pub no: u16,
    /// Of the project it was opened in.
    project: Option<String>,
    pub address: TextEdit,
    pub picking: bool,
    pub failed: Option<Failed>,
    /// How much of the page that is on its way is here.
    pub(crate) goes: Option<f32>,
    /// A page drawn here has the keyboard.
    pub(crate) focused: bool,
    /// The page asked for what Moe does not give.
    pub(crate) denied: bool,
    pub(crate) gone: bool,
    pub(crate) cursor: Shape,
    /// It is out of sight, and the page was told.
    hidden: bool,
    /// How many pages were made for it: one is told apart from the one before it.
    pub(crate) made: u64,
    pub(crate) slot: NativeView,
    page: Option<Box<dyn Page>>,
    /// The page to be made as soon as there is a place for it.
    wanted: Option<String>,
    /// The address and the title the page had last.
    at: Option<String>,
    title: String,
}

impl Tab {
    pub(crate) fn has_page(&self) -> bool {
        self.page.is_some()
    }

    /// The frames of the page that is drawn here.
    pub(crate) fn surface(&self) -> Option<NativeSurface> {
        self.page.as_ref().and_then(|p| p.surface())
    }

    fn fail(&mut self, why: Failed) {
        tracing::warn!(?why, "the page did not open");
        (self.failed, self.goes) = (Some(why), None);
    }

    fn stop(&mut self) {
        if std::mem::take(&mut self.picking)
            && let Some(page) = &self.page
        {
            page.pick(false);
        }
    }

    fn go(&mut self) {
        if self.address.text.trim().is_empty() {
            return;
        }
        if self.gone {
            (self.page, self.gone) = (None, false);
        }
        let url = page_for(&self.address.text);
        self.stop();
        self.failed = None;
        let went = self.page.as_ref().map(|page| page.go(Go::To(url.clone())));
        match went {
            Some(Ok(())) => self.goes = Some(f32::default()),
            Some(Err(why)) => self.fail(Failed::Other(why)),
            None => self.wanted = Some(url),
        }
    }
}

/// Whether a site of the internet opens here: only in a window of the computer where Moe runs.
pub(crate) fn may_open(s: &State) -> bool {
    s.model.local && s.browser.opens.is_some()
}

/// The view on the screen, while nothing is over it.
pub(crate) fn on_screen(s: &State) -> Option<u16> {
    let over = s.settings.page.is_some() || !s.views.page || crate::board::page(s).is_some();
    s.views.open.filter(|_| !over)
}

fn at(s: &State) -> Option<usize> {
    let no = on_screen(s)?;
    s.browser.tabs.iter().position(|t| t.no == no)
}

/// The tab on the screen.
pub fn tab(s: &State) -> Option<&Tab> {
    at(s).map(|at| &s.browser.tabs[at])
}

pub(crate) fn tab_mut(s: &mut State) -> Option<&mut Tab> {
    at(s).map(|at| &mut s.browser.tabs[at])
}

/// The words of the address on the screen.
pub(crate) fn address(s: &mut State) -> &mut TextEdit {
    match at(s) {
        Some(at) => &mut s.browser.tabs[at].address,
        None => &mut s.views.address,
    }
}

/// What the page on the screen is told.
pub(crate) fn with_page(s: &State, f: impl FnOnce(&dyn Page)) {
    if let Some(page) = tab(s).and_then(|t| t.page.as_ref()) {
        f(page.as_ref());
    }
}

/// These words, an address or a search, in a tab of their own.
pub fn open(s: &mut State, now: f64, words: &str) {
    let no = s.browser.number();
    let mut tab = Tab {
        no,
        project: s.model.focused().map(Into::into),
        ..Tab::default()
    };
    tab.address.replace_text(words);
    tab.go();
    s.browser.tabs.push(tab);
    crate::views::show(s, now, ViewId::Live(no));
}

pub(crate) fn close(s: &mut State, no: u16) {
    s.browser.tabs.retain(|t| t.no != no);
    crate::agent_browser::close(s, no);
    s.views.open = s.views.open.filter(|open| *open != no);
}

/// The views of this window, as the lists show the others.
pub(crate) fn listed(s: &State) -> impl Iterator<Item = ViewInfo> {
    let tabs = s.browser.tabs.iter().map(|t| ViewInfo {
        view: t.no,
        url: t.at.clone().unwrap_or_else(|| t.address.text.clone()),
        title: t.title.clone(),
        project: t.project.clone(),
        driver: ViewDriver::Nobody,
        ..ViewInfo::default()
    });
    tabs.chain(s.browser.agent.listed())
}

/// Goes to what is typed in the address.
pub fn go(s: &mut State) {
    if let Some(tab) = tab_mut(s) {
        tab.go();
    }
}

pub fn go_to(s: &mut State, address: &str) {
    if let Some(tab) = tab_mut(s) {
        tab.address.replace_text(address);
        tab.go();
    }
}

pub fn turn(s: &mut State, to: Go) {
    let Some(tab) = tab_mut(s) else { return };
    tab.failed = None;
    if let Some(page) = &tab.page
        && let Err(why) = page.go(to)
    {
        tab.fail(Failed::Other(why));
    }
}

/// Makes the page again, after what drew it ended.
pub fn restart(s: &mut State) {
    if let Some(tab) = tab_mut(s) {
        tab.gone = true;
        tab.go();
    }
}

/// A server of this computer, as it is called on screen.
pub(crate) fn name_of(port: u16, program: &str) -> String {
    if program.is_empty() {
        format!("localhost:{port}")
    } else {
        format!("localhost:{port} · {program}")
    }
}

/// What a key does in a page that is drawn here. `None`: it is a shortcut of Moe's.
pub fn key_of(key: &Key, mods: Mods) -> Option<Hand> {
    let held = Held {
        shift: mods.shift,
        ctrl: mods.ctrl,
        alt: mods.alt,
        meta: mods.cmd,
    };
    let name = match key {
        Key::Command(c) if !mods.alt && !mods.ctrl => {
            return Some(Hand::Edit(match c {
                'c' => Edit::Copy,
                'x' => Edit::Cut,
                'v' => Edit::Paste,
                'a' => Edit::SelectAll,
                'z' if mods.shift => Edit::Redo,
                'z' => Edit::Undo,
                _ => return None,
            }));
        }
        Key::Text(words) if !mods.cmd => {
            // One plain letter is a key the page hears; an accent or an emoji is only words.
            let plain = words.len() == 1 && words.is_ascii() && !mods.alt;
            return Some(if plain {
                let key = words.clone();
                Hand::Key { key, held }
            } else {
                Hand::Text(words.clone())
            });
        }
        Key::Enter => "Enter",
        Key::Tab => "Tab",
        Key::Escape => "Escape",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Left => "ArrowLeft",
        Key::Right => "ArrowRight",
        Key::Up => "ArrowUp",
        Key::Down => "ArrowDown",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        _ => return None,
    };
    let key = name.into();
    Some(Hand::Key { key, held })
}

/// Words an input method finished, for the page that has the keyboard: accents and the like.
pub(crate) fn composed(s: &mut State, ime: &Ime) -> bool {
    let here = tab(s).is_some_and(|t| t.focused && t.surface().is_some());
    if let (Ime::Commit(words), true) = (ime, here) {
        with_page(s, |p| p.hand(Hand::Text(words.to_string())));
    }
    here
}

/// Says what the page did, and asks what it asks.
fn hear(s: &mut State, tx: &mut Tx, news: Vec<News>) {
    for news in news {
        match news {
            News::Downloaded { name, done } => {
                s.send(tx.clock(), Event::Downloaded(name, done));
            }
            News::Denied => {
                if let Some(tab) = tab_mut(s) {
                    tab.denied = true;
                }
            }
            News::Files { ask, many } => ask_files(s, tx, ask, many),
        }
    }
}

/// The system's panel to choose what a file field of the page takes.
fn ask_files(s: &mut State, tx: &mut Tx, ask: u64, many: bool) {
    let of = |s: &State| tab(s).map(|t| (t.no, t.made));
    let asked = of(s);
    // The page that asked may be gone by the time of the answer.
    let answer = move |s: &mut State, files: Vec<PathBuf>| {
        if of(s) == asked {
            with_page(s, |p| p.chose(ask, files));
        }
    };
    if !may_pick(s, tx.clock(), WEB_FILES) {
        return answer(s, Vec::new());
    }
    let options = FileDialogOptions {
        title: s.i18n.t(WEB_FILES),
        ..FileDialogOptions::default()
    };
    if many {
        tx.open_files(options, move |s: &mut State, picked, tx| {
            let picked = answered(s, tx.clock(), WEB_FILES, picked);
            answer(s, picked.unwrap_or_default());
        });
    } else {
        tx.open_file(options, move |s: &mut State, picked, tx| {
            let picked = answered(s, tx.clock(), WEB_FILES, picked);
            answer(s, picked.into_iter().collect());
        });
    }
}

/// Starts picking an element, or gives up.
pub fn pick(s: &mut State) {
    let Some(tab) = tab_mut(s) else { return };
    if tab.picking {
        tab.stop();
    } else if let Some(page) = &tab.page {
        // What was picked before is of another time.
        page.picked();
        page.pick(true);
        tab.picking = true;
    }
}

/// The address, when a browser outside can open it: only a page of the network.
pub fn outside(s: &State) -> Option<String> {
    let url = page_for(&tab(s)?.address.text);
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://")).then_some(url)
}

pub fn open_outside(s: &mut State, now: f64) {
    if let Some(url) = outside(s) {
        s.job(now, OPEN_FILE, Job::OpenAt(url));
    }
}

/// Before each frame: makes the page that was asked for, and hears what it has to say.
pub(crate) fn follow(s: &mut State, tx: &mut Tx) -> bool {
    // A download tells of itself only by waking the window.
    let has = s.browser.engine.as_ref().map(|e| e.has());
    let told = std::mem::replace(&mut s.browser.engine_was, has) != s.browser.engine_was;
    let on = on_screen(s);
    for t in &mut s.browser.tabs {
        let out = Some(t.no) != on;
        if std::mem::replace(&mut t.hidden, out) != out
            && let Some(page) = &t.page
        {
            page.hidden(out);
        }
        if out {
            t.stop();
            t.focused = false;
        }
    }
    told | paged(s, tx)
}

fn paged(s: &mut State, tx: &mut Tx) -> bool {
    let (waker, opens) = (s.waker.clone(), s.browser.opens.clone());
    let Some(b) = tab_mut(s) else { return false };
    if let (Some(url), Some(opens)) = (&b.wanted, &opens) {
        let waker = waker.unwrap_or_else(|| std::sync::Arc::new(|| {}));
        match opens(&b.slot, url, waker) {
            Ok(None) => {
                tx.wake_at_key(PLACE, tx.clock() + PLACE_AFTER);
                return false;
            }
            Ok(page) => {
                (b.page, b.goes) = (page, Some(f32::default()));
                (b.made, b.gone, b.denied) = (b.made + 1, false, false);
                b.cursor = Shape::Default;
            }
            Err(why) => b.fail(Failed::Other(why)),
        }
        b.wanted = None;
        return true;
    }
    let news = b.page.as_ref().map_or_else(Vec::new, |p| p.news());
    let mut changed = !news.is_empty();
    hear(s, tx, news);
    let Some(b) = tab_mut(s) else { return changed };
    let Some(page) = &b.page else { return changed };
    let gone = page.gone();
    changed |= std::mem::replace(&mut b.gone, gone) != gone;
    if gone {
        (b.goes, b.picking) = (None, false);
        return changed;
    }
    let cursor = page.cursor();
    changed |= std::mem::replace(&mut b.cursor, cursor) != cursor;
    // Nobody tells of a page that does not come, so while one is on its way it is asked for.
    if b.goes.is_some() || page.opening() != Opening::There {
        let was = b.goes;
        match page.opening() {
            Opening::Goes(done) => {
                b.goes = Some(done);
                tx.wake_at_key(PLACE, tx.clock() + LOOK_AFTER);
            }
            Opening::There => b.goes = None,
            Opening::Failed if b.failed.is_none() => {
                let at = page_for(&b.address.text);
                let why = page.why().unwrap_or(Failed::Silent(at));
                b.fail(why);
                return true;
            }
            Opening::Failed => {}
        }
        changed |= was != b.goes;
    }
    let Some(page) = &b.page else { return changed };
    let title = page.title().unwrap_or_default();
    changed |= title != b.title;
    b.title = title;
    let at = page.address().filter(|a| a != "about:blank");
    if at.is_some() && at != b.at {
        b.address.replace_text(at.as_deref().unwrap_or_default());
        b.at = at;
        b.denied = false;
        changed = true;
    }
    if b.picking
        && let Some(picked) = page.picked()
    {
        b.stop();
        changed = true;
        if let Picked::Element(words) = picked
            && s.model.add_words(&words)
        {
            // The message it went to is under the page.
            s.views.page = false;
            focus_box(s, tx);
        }
    }
    changed
}
