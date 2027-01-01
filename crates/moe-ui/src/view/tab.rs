//! What is in a tab when that is no conversation (ADR 0234): the same page that has the window for itself, drawn for the room the tab has. The one of
//! the active tab is drawn with the rest of the screen; the others are drawn before it, each with its own things in their place.

use std::collections::HashMap;

use moe_kit::nav::Room;
use moe_kit::{Width, chat_kit};
use rune::{El, Tx, el};
use rune_kit::Kit;

use super::conversation::{self, Float};
use super::{board, card, code, columns, files, views};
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
    room: (f32, f32),
}

/// The page of the active tab, or of the whole window when there are no tabs. `None`: its conversation is there, or nothing is.
pub(super) fn page(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    float: Float,
    window: (f32, f32),
) -> Option<El> {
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
pub(super) fn beside(s: &State, k: &Kit, key: &str, room: (f32, f32)) -> El {
    let all = &s.model.columns.all;
    let no = all.iter().find(|c| c.key == key).map(|c| c.no);
    let drawn = no.and_then(|no| s.tabs.drawn.get(&no));
    if drawn.is_none_or(|(look, _)| *look != look_of(k, room))
        && let Some(wake) = &s.waker
    {
        wake();
    }
    drawn.map_or_else(el, |(_, page)| page.clone())
}

fn look_of(k: &Kit, room: (f32, f32)) -> Look {
    Look { dark: k.dark, room }
}

/// Before each frame: the pages of the tabs that are on the screen beside the active one. Whether one was not there, or is of another size.
pub(crate) fn draw(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let keys = tabs::pages_beside(s);
    if keys.is_empty() {
        s.tabs.drawn.clear();
        return false;
    }
    // The first frame says how large they are, and the next one has them.
    let Some(last) = s.tabs.last.take() else {
        return false;
    };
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
        let drawn = s.as_tab(&key, |s| {
            crate::board::follow(s, now);
            crate::sheets::follow(s);
            crate::files::follow_map(s, now);
            crate::code::follow(s, now, tx);
            // A menu is of the active one, so nothing of this goes over the window.
            let mut layer = Vec::new();
            let at = (room, place == 0);
            let page = page_in(s, &last.kit, &mut layer, float, at, last.window);
            (s.tabs.no, page)
        });
        if let Some((no, page)) = drawn {
            let look = look_of(&last.kit, room);
            let was = s.tabs.drawn.insert(no, (look, page.unwrap_or_else(el)));
            new |= was.is_none_or(|was| was.0 != look);
        }
    }
    s.tabs.last.replace(Some(last));
    new
}

/// The ground of what is under the bar of a conversation.
pub(super) fn ground(s: &State, k: &Kit) -> rune::Color {
    chat_kit(k, &s.model.chat_style()).c.bg_base
}
