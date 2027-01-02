//! What is in a tab when that is no conversation (ADR 0234): the same page that has the window for itself, drawn for the room the tab has. The one of
//! the active tab is drawn with the rest of the screen; the others are drawn before it, each with its own things in their place.

use std::collections::HashMap;

use moe_core::tiles::Pane;
use moe_kit::nav::Room;
use moe_kit::{Width, chat_kit};
use rune::{El, Tx, el};
use rune_kit::Kit;

use super::conversation::{self, Float};
use super::{board, card, code, columns, files, fresh, panel, views};
use crate::app::State;
use crate::files::Shelf;
use crate::tabs;

/// What the last frame was drawn with, for the pages that are drawn before the next one.
pub(crate) struct Last {
    pub(super) kit: Kit,
    pub(super) window: (f32, f32),
    pub(super) floats: HashMap<String, Float>,
}

/// What a page was drawn for. In a frame where this is another it is drawn again.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Look {
    dark: bool,
    words: f32,
    room: (f32, f32),
    /// What floats over its ends.
    ends: (f32, f32),
}

/// What is known of the pages that are drawn before the screen is.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Drawn {
    /// The screen was drawn since, so what they show may have changed: a press changes it after they were drawn.
    #[default]
    Old,
    /// They were drawn for the next screen, which is drawn because of them and says nothing new.
    ForNext,
    /// As the screen has them.
    Same,
}

/// The page of the active tab, or of the whole window when there are no tabs. `None`: its conversation is there, or nothing is.
pub(super) fn page(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    float: Float,
    window: (f32, f32),
) -> Option<El> {
    if s.asks {
        return Some(fresh::page(s, k, layer));
    }
    if let Some(page) = card::page(s, k, layer, window) {
        return Some(page);
    }
    if let Some(page) = shelf(s, k, layer, float, window) {
        return Some(page);
    }
    if s.views.page {
        return Some(views::page(s, k, layer));
    }
    if s.model.board.is_some() {
        return Some(board::board(s, k, layer));
    }
    conversation::pane_page(s, k, layer, window)
}

/// The code or the files of the project, when one of them is open.
pub(super) fn shelf(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    float: Float,
    window: (f32, f32),
) -> Option<El> {
    let at = s.model.focused().zip(s.files.shelf)?;
    Some(match at {
        (of, Shelf::Source) => code::page(s, k, layer, of, float, window),
        at => files::page(s, k, layer, at, window),
    })
}

/// The same page in a tab of this room, the first at the left or not.
pub(super) fn page_in(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    float: Float,
    (room, first): ((f32, f32), bool),
    window: (f32, f32),
) -> Option<El> {
    let mut k = k.clone();
    k.set_ext(Room(room.0));
    // It is the page of a window as wide as the tab, and has all that one of that size has.
    k.set_ext(Width::of(room.0));
    k.set_ext(tabs::InTab(Some(s.tabs.no)));
    s.tabs.room.set(Some(room));
    s.tabs.first.set(first);
    let page = page(s, &k, layer, float, window);
    s.tabs.room.set(None);
    page
}

/// The page of a tab that is not the active one, as it was drawn before this frame.
pub(super) fn beside(s: &State, k: &Kit, key: &str, room: (f32, f32), float: Float) -> El {
    let all = &s.model.columns.all;
    let no = all.iter().find(|c| c.key == key).map(|c| c.no);
    let drawn = no.and_then(|no| s.tabs.drawn.get(&no));
    let other = drawn.is_none_or(|(look, _)| *look != look_of(k, room, float));
    let old = s.tabs.pages.get() == Drawn::Old;
    if (other || old)
        && let Some(wake) = &s.waker
    {
        wake();
    }
    drawn.map_or_else(el, |(_, page)| page.clone())
}

/// A pane beside the conversation of a tab that is not the active one, as it was drawn before this frame (MOE-1580).
pub(super) fn pane_beside(s: &State, k: &Kit, key: &str, pane: Pane) -> El {
    let of = (key.to_string(), pane);
    let drawn = s.tabs.panes.get(&of);
    let other = drawn.is_none_or(|(look, _)| *look != pane_look(k));
    if (other || s.tabs.pages.get() == Drawn::Old)
        && let Some(wake) = &s.waker
    {
        wake();
    }
    s.tabs.rests.borrow_mut().push((of.0, pane, k.clone()));
    drawn.map_or_else(el, |(_, pane)| pane.clone())
}

fn pane_look(k: &Kit) -> Look {
    Look {
        dark: k.dark,
        words: k.ty.ui.size,
        room: (k.ext::<Room>().0, 0.0),
        ends: (0.0, 0.0),
    }
}

fn look_of(k: &Kit, room: (f32, f32), float: Float) -> Look {
    Look {
        dark: k.dark,
        words: k.ty.ui.size,
        room,
        ends: (float.high, float.under),
    }
}

/// The screen is being drawn, with the pages as they are.
pub(super) fn screen(s: &State) {
    s.tabs.rests.borrow_mut().clear();
    s.tabs.pages.set(match s.tabs.pages.get() {
        Drawn::ForNext => Drawn::Same,
        _ => Drawn::Old,
    });
}

/// Before each frame: the pages of the tabs that are on the screen beside the active one. Each hears what came for it in every frame, and is drawn
/// again only when something `changed`, there or in the window: a frame that only moves something draws none. Whether one was drawn.
pub(crate) fn draw(s: &mut State, now: f64, tx: &mut Tx, changed: bool) -> bool {
    let keys = tabs::pages_beside(s);
    let panes = std::mem::take(&mut *s.tabs.rests.borrow_mut());
    let there = |of: &(String, Pane)| panes.iter().any(|p| (&p.0, p.1) == (&of.0, of.1));
    s.tabs.panes.retain(|of, _| there(of));
    if keys.is_empty() {
        s.tabs.drawn.clear();
    }
    if keys.is_empty() && panes.is_empty() {
        return false;
    }
    // The first frame says how large they are, and the next one has them.
    let Some(last) = s.tabs.last.take() else {
        return false;
    };
    let old = s.tabs.pages.get() == Drawn::Old;
    let mut new = false;
    let rooms = columns::rooms(s, last.window);
    for key in keys {
        let place = rooms.iter().position(|(of, _)| *of == key);
        let Some(place) = place else { continue };
        let room = rooms[place].1;
        let float = last.floats.get(&key).copied();
        let float = float.unwrap_or(Float {
            glass: moe_kit::floating::Glass::Solid,
            high: 0.0,
            under: 0.0,
        });
        let look = look_of(&last.kit, room, float);
        let drawn = s.as_tab(&key, |s| {
            let mut came = crate::board::follow(s, now);
            came |= crate::sheets::follow(s);
            came |= crate::files::follow_map(s, now);
            came |= crate::overview::page(s, now);
            came |= crate::code::follow(s, now, tx);
            came |= crate::pr::follow(s, now, tx);
            let is = s.tabs.drawn.get(&s.tabs.no);
            if !(came || changed || old) && is.is_some_and(|is| is.0 == look) {
                return None;
            }
            // A menu is of the active one, so nothing of this goes over the window.
            let mut layer = Vec::new();
            let at = (room, place == 0);
            let page = page_in(s, &last.kit, &mut layer, float, at, last.window);
            Some((s.tabs.no, page))
        });
        if let Some((no, page)) = drawn.flatten() {
            s.tabs.drawn.insert(no, (look, page.unwrap_or_else(el)));
            s.tabs.draws += 1;
            new = true;
        }
    }
    for (key, pane, kit) in panes {
        let look = pane_look(&kit);
        let drawn = s.as_tab(&key, |s| {
            let came = crate::tasks::follow(s);
            let is = s.tabs.panes.get(&(key.clone(), pane));
            if !(came || changed || old) && is.is_some_and(|is| is.0 == look) {
                return None;
            }
            let mut layer = Vec::new();
            Some(panel::body(s, &kit, &mut layer, &key, pane))
        });
        if let Some(page) = drawn.flatten() {
            s.tabs.panes.insert((key.clone(), pane), (look, page));
            s.tabs.draws += 1;
            new = true;
        }
        // The next screen may be this one: a frame that only moves something draws none.
        s.tabs.rests.borrow_mut().push((key, pane, kit));
    }
    if new {
        // With a change in this same frame the screen may be drawn with more than these knew: they are drawn once more after it.
        let next = if changed { Drawn::Old } else { Drawn::ForNext };
        s.tabs.pages.set(next);
    }
    s.tabs.last.replace(Some(last));
    new
}

/// The ground of what is under the bar of a conversation.
pub(super) fn ground(s: &State, k: &Kit) -> rune::Color {
    chat_kit(k, &s.model.chat_style()).c.bg_base
}
