//! Going back: with two fingers on the trackpad (and forward), with a finger from the edge of a phone, and with the back of its browser. What the page does meanwhile is in `moe-kit` (`swipe.rs`).

use moe_kit::swipe::{Page, Way, way};
use rune::{Drag, GesturePhase, Phase, Tx, WheelEvent};

use crate::app::State;
use crate::view::phone;
use crate::{actions, panel};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum At {
    #[default]
    Still,
    /// Going somewhere, not known where yet.
    Watching([f32; 2]),
    /// It scrolls something, or there is nowhere to go: not ours until the fingers leave.
    Others,
    /// How far to the side; to the right is back.
    Going(f32),
}

#[derive(Default)]
pub struct Swipe {
    at: At,
    pub page: Page,
    /// Letting go now goes there.
    pub armed: bool,
    /// The entries of ours in the history of the browser. The address has the number of each.
    entries: usize,
}

impl Swipe {
    fn rest(&mut self) {
        self.page.rest();
        (self.at, self.armed) = (At::Still, false);
    }
}

fn action(back: bool) -> Option<&'static actions::Action> {
    actions::find(if back { "nav-back" } else { "nav-forward" })
}

/// A finger from the side of the screen: the page goes with it, and letting go far enough leaves what is on screen.
pub(crate) fn edge(s: &mut State, d: &mut Drag, tx: &mut Tx) {
    if phone::depth(s) == 0 {
        return;
    }
    if d.phase != Phase::Up {
        s.swipe.armed = s.swipe.page.follow(d.dx);
        return;
    }
    let goes = s.swipe.armed && !d.cancelled();
    s.swipe.rest();
    if goes {
        s.from_keys = false;
        phone::back(s, tx);
    }
}

/// The browser went to another entry of its history. Fewer of ours than there were is the back of the phone, that many times.
pub(crate) fn moved(s: &mut State, url: &str, tx: &mut Tx) {
    let at = url.rsplit_once('#').and_then(|(_, n)| n.parse().ok());
    let at = at.unwrap_or_default();
    for _ in at..s.swipe.entries {
        phone::back(s, tx);
    }
    s.swipe.entries = s.swipe.entries.min(at);
}

/// Has as many entries in the history of the browser as there are steps to go back, so its back is ours until the start. Nothing in a window.
pub(crate) fn follow(s: &mut State, tx: &mut Tx) {
    let depth = phone::depth(s);
    for n in s.swipe.entries..depth {
        if let Err(why) = tx.push_url(&format!("#{}", n + 1)) {
            tracing::warn!(%why, "the browser's back is not ours");
        }
    }
    for _ in depth..s.swipe.entries {
        tx.history_back();
    }
    s.swipe.entries = depth;
}

/// Whether something on screen has to be scrolled to the side, so the fingers are for it.
fn scrolls_aside(s: &State) -> bool {
    let file = s.files.path.as_ref().is_some_and(|p| !p.ends_with(".md"));
    let columns = s.model.board.is_some() && s.board.columns;
    let panes = panel::page(s).is_some() || panel::layout(s).is_some_and(|l| l.side_open());
    s.surface.is_some() || file || columns || panes
}

/// Takes the fingers' way when it is to the side. False leaves it to what scrolls.
pub(crate) fn wheel(s: &mut State, ev: WheelEvent, tx: &mut Tx) -> bool {
    if !ev.precise || ev.momentum {
        return false;
    }
    if ev.phase == GesturePhase::Began {
        s.swipe.at = At::Watching([0.0; 2]);
    }
    if ev.phase == GesturePhase::Ended {
        let At::Going(dx) = s.swipe.at else {
            s.swipe.at = At::Still;
            return false;
        };
        let goes = s.swipe.armed && !ev.cancelled;
        s.swipe.rest();
        if goes && let Some(a) = action(dx > 0.0) {
            s.from_keys = false;
            a.press(s, tx);
        }
        return true;
    }
    match s.swipe.at {
        At::Still | At::Others => return false,
        At::Watching([x, y]) => {
            let (x, y) = (x + ev.dx, y + ev.dy);
            let to = way(x, y);
            if to == Way::Unknown {
                s.swipe.at = At::Watching([x, y]);
                tx.live_only();
                return false;
            }
            let there = action(x > 0.0).is_some_and(|a| a.blocked(s).is_none());
            if to == Way::Along || !there || scrolls_aside(s) {
                s.swipe.at = At::Others;
                tx.live_only();
                return false;
            }
            s.swipe.at = At::Going(x);
        }
        // Past where it started there is nothing the other way.
        At::Going(x) => {
            let to = x + ev.dx;
            s.swipe.at = At::Going(if x > 0.0 { to.max(0.0) } else { to.min(0.0) });
        }
    }
    let At::Going(x) = s.swipe.at else {
        return false;
    };
    let armed = s.swipe.page.follow(x);
    if armed == s.swipe.armed {
        tx.live_only();
    }
    s.swipe.armed = armed;
    true
}
