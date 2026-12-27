//! The browser beside the conversation (`moe-ui`, `browser.rs`). The page is a web view of this computer (ADR 0166, item 7) or one of
//! Moe's engine drawn here (ADR 0203), which whoever starts the window brings; here are its address, its buttons, what the person
//! does in it and the element they pick on it.

use std::path::PathBuf;
use std::rc::Rc;

use moe_core::tiles::Pane;
use moe_core::web::page_for;
pub use moe_engine::wire::{Edit, Hand, Held, News, Shape};
use rune::{
    FileDialogOptions, Ime, Key, Mods, NativeSurface, NativeView, TextEdit, Tx, WakeKey, Waker,
};

use crate::acts::{Job, may_pick};
use crate::app::State;
use crate::model::{Event, LOOK_AFTER, PLACE_AFTER};
use crate::panel::{is_visible, show};
use crate::project::answered;
use crate::view::composer::focus_box;
use crate::writes::{End, OPEN_FILE, WEB_FILES};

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

#[derive(Default)]
pub struct Browser {
    /// `None`: there is no web view on this system.
    pub opens: Option<Opens>,
    /// The pages the agents drive.
    pub agent: crate::agent_browser::Agents,
    /// The engine of the agents' browser (ADR 0194), of this computer. `None`: this window has no say on it.
    pub engine: Option<std::rc::Rc<dyn Engine>>,
    /// As the last frame saw it.
    engine_was: Option<EngineHas>,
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
    /// The pane is out of sight, and the page was told.
    hidden: bool,
    /// How many pages were made: one is told apart from the one before it.
    pub(crate) made: u64,
    slot: Option<NativeView>,
    page: Option<Box<dyn Page>>,
    /// The page to be made as soon as there is a place for it.
    wanted: Option<String>,
    /// The address the page had last.
    at: Option<String>,
}

impl Browser {
    /// The place of the page, once there is something to show there.
    pub(crate) fn slot(&self) -> Option<&NativeView> {
        self.slot.as_ref().filter(|_| self.failed.is_none())
    }

    pub(crate) fn has_page(&self) -> bool {
        self.page.is_some()
    }

    /// The frames of the page that is drawn here.
    pub(crate) fn surface(&self) -> Option<NativeSurface> {
        self.page.as_ref().and_then(|p| p.surface())
    }

    pub(crate) fn with_page(&self, f: impl FnOnce(&dyn Page)) {
        if let Some(page) = &self.page {
            f(page.as_ref());
        }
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
}

/// Goes to what is typed in the address: in the browser of the system where there is no page here.
pub fn go(s: &mut State, now: f64) {
    if s.browser.opens.is_none() {
        return open_outside(s, now);
    }
    let b = &mut s.browser;
    if b.address.text.trim().is_empty() {
        return;
    }
    if b.gone {
        (b.page, b.gone) = (None, false);
    }
    let url = page_for(&b.address.text);
    b.stop();
    b.failed = None;
    let went = b.page.as_ref().map(|page| page.go(Go::To(url.clone())));
    if let Some(went) = went {
        b.goes = Some(f32::default());
        if let Err(why) = went {
            b.fail(Failed::Other(why));
        }
    } else {
        b.slot.get_or_insert_with(NativeView::new);
        b.wanted = Some(url);
    }
}

pub fn go_to(s: &mut State, now: f64, address: &str) {
    s.browser.address.replace_text(address);
    go(s, now);
}

/// A server of this computer, as it is called on screen.
pub(crate) fn name_of(port: u16, program: &str) -> String {
    if program.is_empty() {
        format!("localhost:{port}")
    } else {
        format!("localhost:{port} · {program}")
    }
}

/// The button of the notice that a server was found: its page beside the conversation, or in the browser of the system with none on screen.
pub fn open_found(s: &mut State, now: f64, notice: u64) {
    let of = s.model.notices.iter().find(|n| n.id == notice);
    let Some(End::Listens { port, .. }) = of.map(|n| &n.end) else {
        return;
    };
    let at = format!("localhost:{port}");
    s.send(now, Event::Dismiss(notice));
    show(s, Pane::Browser);
    if is_visible(s, Pane::Browser) {
        go_to(s, now, &at);
    } else {
        s.browser.address.replace_text(at);
        open_outside(s, now);
    }
}

pub fn turn(s: &mut State, to: Go) {
    s.browser.failed = None;
    if let Some(page) = &s.browser.page
        && let Err(why) = page.go(to)
    {
        s.browser.fail(Failed::Other(why));
    }
}

/// Makes the page again, after what drew it ended.
pub fn restart(s: &mut State, now: f64) {
    s.browser.gone = true;
    go(s, now);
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
    let b = &s.browser;
    let here = b.focused && b.surface().is_some() && is_visible(s, Pane::Browser);
    if let (Ime::Commit(words), true) = (ime, here) {
        s.browser
            .with_page(|p| p.hand(Hand::Text(words.to_string())));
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
            News::Denied => s.browser.denied = true,
            News::Files { ask, many } => ask_files(s, tx, ask, many),
        }
    }
}

/// The system's panel to choose what a file field of the page takes.
fn ask_files(s: &mut State, tx: &mut Tx, ask: u64, many: bool) {
    let made = s.browser.made;
    // The page that asked may be gone by the time of the answer.
    let answer = move |s: &mut State, files: Vec<PathBuf>| {
        if s.browser.made == made {
            s.browser.with_page(|p| p.chose(ask, files));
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
    let b = &mut s.browser;
    if b.picking {
        b.stop();
    } else if let Some(page) = &b.page {
        // What was picked before is of another time.
        page.picked();
        page.pick(true);
        b.picking = true;
    }
}

/// The address, when a browser outside can open it: only a page of the network.
pub fn outside(s: &State) -> Option<String> {
    let url = page_for(&s.browser.address.text);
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
    told | paged(s, tx)
}

fn paged(s: &mut State, tx: &mut Tx) -> bool {
    let shown = is_visible(s, Pane::Browser);
    let waker = s.waker.clone();
    let b = &mut s.browser;
    if std::mem::replace(&mut b.hidden, !shown) == shown {
        b.with_page(|p| p.hidden(!shown));
    }
    if !shown {
        b.stop();
        b.focused = false;
        return false;
    }
    if let (Some(url), Some(opens), Some(slot)) = (&b.wanted, &b.opens, &b.slot) {
        let waker = waker.unwrap_or_else(|| std::sync::Arc::new(|| {}));
        match opens(slot, url, waker) {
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
    let b = &mut s.browser;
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
            focus_box(s, tx);
        }
    }
    changed
}
