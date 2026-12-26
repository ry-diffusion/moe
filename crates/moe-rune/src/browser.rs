//! The browser beside the conversation (`moe-ui`, `browser.rs`). The page is a web view of this computer (ADR 0166, item 7), which whoever
//! starts the window brings; here are its address, its buttons and the element a person picks on it.

use std::rc::Rc;

use moe_core::tiles::Pane;
use moe_core::web::normalize_url;
use rune::{NativeView, TextEdit, Tx, WakeKey, Waker};

use crate::acts::Job;
use crate::app::State;
use crate::model::{Event, PLACE_AFTER};
use crate::panel::{is_visible, show};
use crate::view::composer::focus_box;
use crate::writes::{End, OPEN_FILE};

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

/// A page on screen. Dropping it closes it.
pub trait Page {
    fn go(&self, to: Go);
    fn address(&self) -> Option<String>;
    fn pick(&self, on: bool);
    /// What was picked since the last call.
    fn picked(&self) -> Option<Picked>;
}

/// Makes a page in this place, and calls the waker when it has news. `Ok(None)`: the place is not in a window yet.
pub type Opens = Rc<dyn Fn(&NativeView, &str, Waker) -> Result<Option<Box<dyn Page>>, String>>;

#[derive(Default)]
pub struct Browser {
    /// `None`: there is no web view on this system.
    pub opens: Option<Opens>,
    /// The pages the agents drive.
    pub agent: crate::agent_browser::Agents,
    pub address: TextEdit,
    pub picking: bool,
    /// Why there is no page.
    pub failed: Option<String>,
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
    let url = normalize_url(&b.address.text);
    b.stop();
    b.failed = None;
    if let Some(page) = &b.page {
        page.go(Go::To(url));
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
    if let Some(page) = &s.browser.page {
        page.go(to);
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
    let url = normalize_url(&s.browser.address.text);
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
    let shown = is_visible(s, Pane::Browser);
    let waker = s.waker.clone();
    let b = &mut s.browser;
    if !shown {
        b.stop();
        return false;
    }
    if let (Some(url), Some(opens), Some(slot)) = (&b.wanted, &b.opens, &b.slot) {
        let waker = waker.unwrap_or_else(|| std::sync::Arc::new(|| {}));
        match opens(slot, url, waker) {
            Ok(None) => {
                tx.wake_at_key(PLACE, tx.clock() + PLACE_AFTER);
                return false;
            }
            Ok(page) => b.page = page,
            Err(why) => {
                tracing::warn!(%why, "the page did not open");
                b.failed = Some(why);
            }
        }
        b.wanted = None;
        return true;
    }
    let Some(page) = &b.page else { return false };
    let mut changed = false;
    let at = page.address().filter(|a| a != "about:blank");
    if at.is_some() && at != b.at {
        b.address.replace_text(at.as_deref().unwrap_or_default());
        b.at = at;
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
