//! What only a phone has: the bar of the places at its foot, and the arrow that goes up from a page.

use moe_kit::button::quiet_icon;
use moe_kit::nav::{Place, nav_bar};
use moe_kit::swipe::is_beneath;
use moe_kit::{BAR_H, SP_2, Width, icons, width};
use rune::{El, Tx, row};
use rune_kit::{IconButton, Kit};

use crate::app::{State, Surface};
use crate::board;
use crate::model::Event;

/// The places, in the order of the bar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum To {
    Hub,
    Issues,
    List,
    Search,
}

const ALL: [(To, &str, &str, &rune::Icon); 4] = [
    (To::Hub, "nav-hub", "hub-hello", &icons::HOUSE),
    (
        To::Issues,
        "nav-issues",
        "board-title",
        &icons::CHECK_CIRCLE,
    ),
    (To::List, "nav-talks", "nav-list", &icons::CHAT_CIRCLE),
    (
        To::Search,
        "nav-search",
        "nav-search",
        &icons::MAGNIFYING_GLASS,
    ),
];

/// The place on screen. `None` inside of something, which has the whole screen and an arrow to leave it.
fn here(s: &State) -> Option<To> {
    let inside = board::page(s).is_some() || s.files.shelf.is_some() || s.settings.page.is_some();
    if inside || s.board.settings.is_some() || s.inbox {
        return None;
    }
    if s.list {
        Some(To::List)
    } else if s.hub {
        Some(To::Hub)
    } else if s.model.create.shown {
        None
    } else if s.model.board.is_some() {
        Some(To::Issues)
    } else {
        s.model.conversation().is_none().then_some(To::Hub)
    }
}

/// The project of the issues: the one in use, or the first.
fn project(s: &State) -> Option<String> {
    let first = || {
        let of = s.model.grouped()?;
        let layout = of.layout.clone().unwrap_or_default();
        let all = layout.sections(&of.projects);
        all.into_iter().find_map(|s| s.projects.first().cloned())
    };
    s.model.focused().map(String::from).or_else(first)
}

fn go(s: &mut State, tx: &mut Tx, to: To) {
    s.from_keys = false;
    match to {
        To::Hub => {
            s.send(tx.clock(), Event::Focus(None));
            s.hub = true;
        }
        To::Issues => {
            if let Some(of) = project(s) {
                s.send(tx.clock(), Event::Focus(Some(of.clone())));
                board::open(s, tx.clock(), of);
            }
        }
        To::List => (s.hub, s.list) = (false, true),
        To::Search => s.surface = Some(Surface::Search),
    }
}

pub(super) fn places(s: &State, k: &Kit, under: f32) -> Option<El> {
    let on = here(s)?;
    let [chats, code] = s.model.waiting;
    // With no project there are no issues to go to.
    let none = s.model.grouped().is_some() && project(s).is_none();
    let all: Vec<_> = ALL
        .into_iter()
        .filter(|p| p.0 != To::Issues || !none)
        .collect();
    let places = all.iter().map(|&(to, key, name, icon)| Place {
        key,
        name: s.i18n.t(name),
        icon,
        on: to == on,
        waits: to == To::List && chats + code > 0,
    });
    Some(nav_bar(k, places.collect(), under, |n, place| {
        let to = all[n].0;
        place.on_press(move |s: &mut State, tx: &mut Tx| go(s, tx, to))
    }))
}

/// What a narrow window has before a title: the arrow of what is inside of something, or, where no bar is at the foot, the list.
pub(super) fn lead(s: &State, k: &Kit) -> Option<El> {
    let list = || {
        let name = s.i18n.t("nav-list");
        let look = IconButton::new(&icons::SIDEBAR_SIMPLE)
            .label(name.clone())
            .on_press(|s: &mut State| (s.hub, s.list) = (false, true));
        quiet_icon(k, "nav-talks", look).help(name)
    };
    let list = || (width(k) == Width::Medium).then(list);
    up(s, k).or_else(list)
}

/// The arrow of a page that is inside of another.
pub(super) fn up(s: &State, k: &Kit) -> Option<El> {
    if here(s).is_some() || is_beneath(k) {
        return None;
    }
    let name = s.i18n.t("nav-up");
    let look = IconButton::new(&icons::CARET_LEFT)
        .label(name.clone())
        .on_press(leave);
    Some(quiet_icon(k, "nav-up", look).help(name))
}

/// The top of a page of the settings: room for the window's own buttons, or the arrow of a phone.
pub(super) fn head(s: &State, k: &Kit) -> El {
    let up = (width(k) == Width::Compact).then(|| up(s, k));
    row()
        .key("bar")
        .w_full()
        .h(BAR_H)
        .px(SP_2)
        .items_center()
        .window_drag()
        .children(up.flatten())
}

/// Whether it is over the page. An issue is a page itself.
fn is_over(open: Surface) -> bool {
    !matches!(open, Surface::Card(_))
}

/// One step out of what is on screen, as the back of a phone does it: what is over the page closes, then the page, then its place. False at the
/// start, where there is nothing to leave.
pub(crate) fn back(s: &mut State, tx: &mut Tx) -> bool {
    if s.surface.take_if(|open| is_over(*open)).is_some() {
        return true;
    }
    match here(s) {
        None => leave(s, tx),
        Some(To::Hub) => return false,
        Some(_) => go(s, tx, To::Hub),
    }
    true
}

/// The page that [`back`] comes to, to be drawn under the one a finger takes away. `None`: it is not one of the places, and shows when it comes.
pub(super) fn beneath(s: &State, k: &Kit) -> Option<El> {
    let issues = || s.model.board.is_some().then_some(To::Issues);
    let to = match here(s) {
        Some(_) => To::Hub,
        None if s.settings.page.is_some() || s.files.path.is_some() => return None,
        None if board::page(s).is_some() && s.inbox => return None,
        None if s.inbox || s.model.create.shown => To::Hub,
        None if board::page(s).is_some() || s.files.shelf.is_some() => match (s.list, s.hub) {
            (true, _) => To::List,
            (_, true) => To::Hub,
            _ => issues()?,
        },
        None if s.board.settings.is_some() => issues()?,
        None => To::List,
    };
    // What would open over it is not for now.
    let mut layer = Vec::new();
    let k = &moe_kit::swipe::beneath(k);
    Some(match to {
        To::Hub => super::hub::page(s, k, &mut layer),
        To::Issues => super::board::board(s, k, &mut layer),
        To::List => super::sidebar::sidebar(s, k, &mut layer),
        To::Search => return None,
    })
}

/// How many times [`back`] can be done.
pub(crate) fn depth(s: &State) -> usize {
    let place = if s.hub {
        0
    } else if s.list || s.inbox || s.model.create.shown || s.model.board.is_some() {
        1
    } else {
        2 * usize::from(s.model.conversation().is_some())
    };
    let over = [
        s.surface.is_some_and(is_over),
        s.settings.page.is_some(),
        s.settings.page.is_some() && s.settings.inside,
        board::page(s).is_some(),
        s.files.shelf.is_some(),
        s.files.path.is_some(),
        s.board.settings.is_some(),
    ];
    place + over.into_iter().filter(|is| *is).count()
}

/// To what this page is in: the issues for an issue, the list for a conversation, the start for the rest.
fn leave(s: &mut State, tx: &mut Tx) {
    if std::mem::take(&mut s.settings.inside) {
    } else if s.settings.page.is_some() {
        crate::settings::form::close(s);
    } else if board::leave(s) || crate::files::leave(s) {
    } else if s.board.settings.is_some() {
        board::turn_settings(s, tx.clock(), None);
    } else if std::mem::take(&mut s.inbox) || s.model.create.shown {
        s.hub = true;
    } else {
        s.list = true;
    }
}
