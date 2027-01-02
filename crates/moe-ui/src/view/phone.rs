//! What only a phone has: the bar of the places at its foot, and the arrow that goes up from a page.

use moe_kit::button::quiet_icon;
use moe_kit::nav::{Place, nav_bar};
use moe_kit::swipe::is_beneath;
use moe_kit::{Width, icons, width};
use rune::{El, Tx};
use rune_kit::{IconButton, Kit};

use crate::app::{State, Surface};
use crate::board;
use crate::model::Event;
use crate::tree::{in_chats, project_of};

/// The places, in the order of the bar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum To {
    Home,
    /// Of a project that is open: a phone has it in the page of that project.
    Issues,
    Hub,
    /// The projects on a phone, and the conversations where there is more room.
    List,
    Search,
}

const ALL: [(To, &str, &str, &rune::Icon); 4] = [
    (To::Home, "nav-home", "home-hello", &icons::HOUSE),
    (
        To::List,
        "nav-projects",
        "home-projects",
        &icons::FOLDER_SIMPLE,
    ),
    (To::Hub, "nav-hub", "hub-name", &icons::CHAT_CIRCLE),
    (
        To::Search,
        "nav-search",
        "nav-search",
        &icons::MAGNIFYING_GLASS,
    ),
];

/// The place on screen. `None` inside of something, which has the whole screen and an arrow to leave it.
fn here(s: &State) -> Option<To> {
    if over(s) {
        return None;
    }
    let phone = s.phone.get();
    if s.list {
        (!phone || s.within.is_none()).then_some(To::List)
    } else if crate::hub::is_open(s) && !s.model.create.shown {
        Some(To::Hub)
    } else if s.home {
        Some(To::Home)
    } else if s.model.create.shown {
        None
    } else if s.model.board.is_some() {
        (!phone).then_some(To::Issues)
    } else {
        s.model.conversation().is_none().then_some(To::Home)
    }
}

/// Something has the place of the page, with an arrow to leave it.
fn over(s: &State) -> bool {
    board::page(s).is_some()
        || s.files.shelf.is_some()
        || s.settings.page.is_some()
        || s.board.settings.is_some()
        || s.inbox
        || s.views.page
}

/// On a phone, in the page of a project.
fn in_project(s: &State) -> bool {
    s.phone.get() && s.list && s.within.is_some() && !over(s)
}

/// The project of what is on screen: of the issues, or of the conversation.
fn project(s: &State) -> Option<String> {
    let talk = || {
        let open = s.model.open.as_deref()?;
        let info = s.model.session(open).filter(|i| !in_chats(i))?;
        Some(project_of(info, s.model.grouped()))
    };
    s.model.board.clone().or_else(talk)
}

/// Opens the page of this project.
pub(super) fn enter(s: &mut State, tx: &mut Tx, project: String) {
    s.send(tx.clock(), Event::Focus(Some(project.clone())));
    (s.home, s.list, s.within) = (false, true, Some(project));
}

fn go(s: &mut State, tx: &mut Tx, to: To) {
    s.from_keys = false;
    match to {
        To::Home => {
            s.send(tx.clock(), Event::Focus(None));
            s.home = true;
        }
        To::List => (s.home, s.list, s.within) = (false, true, None),
        // It is no place of the bar.
        To::Issues => {}
        To::Hub => crate::hub::open(s, tx),
        To::Search => s.surface = Some(Surface::Search),
    }
}

pub(super) fn places(s: &State, k: &Kit, under: f32) -> Option<El> {
    // The page of a project is still in the projects: the bar stays, and an arrow goes up.
    let on = here(s).or_else(|| in_project(s).then_some(To::List))?;
    let hub = crate::hub::mark(s).is_some_and(|m| m.waits + m.new > 0);
    let places = ALL.iter().map(|&(to, key, name, icon)| Place {
        key,
        name: s.i18n.t(name),
        icon,
        on: to == on,
        waits: match to {
            To::Home => s
                .machines()
                .iter()
                .any(|(_, m)| m.in_projects().any(|g| !g.waits.is_empty())),
            To::Hub => hub,
            _ => false,
        },
    });
    Some(nav_bar(k, places.collect(), under, |n, place| {
        let to = ALL[n].0;
        place.on_press(move |s: &mut State, tx: &mut Tx| go(s, tx, to))
    }))
}

/// What a narrow window has before a title: the arrow of what is inside of something, or, where no bar is at the foot, the list.
pub(super) fn lead(s: &State, k: &Kit) -> Option<El> {
    let list = || {
        let name = s.i18n.t("nav-list");
        let look = IconButton::new(&icons::SIDEBAR_SIMPLE)
            .label(name.clone())
            .on_press(|s: &mut State| (s.home, s.list, s.views.page) = (false, true, false));
        quiet_icon(k, "nav-talks", look).help(name)
    };
    let list = || (!s.phone.get() && !s.tabs.wide.get()).then(list);
    up(s, k).or_else(list)
}

/// The arrow of a page that is inside of another.
pub(super) fn up(s: &State, k: &Kit) -> Option<El> {
    let here = here(s).is_some() || is_beneath(k);
    if here || s.tabs.room.get().is_some() && !crate::tabs::has_up(s) {
        return None;
    }
    let name = s.i18n.t("nav-up");
    let look = IconButton::new(&icons::CARET_LEFT)
        .label(name.clone())
        .on_press(leave);
    Some(quiet_icon(k, "nav-up", look).help(name))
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
        Some(To::Home) => return false,
        Some(_) => go(s, tx, To::Home),
    }
    true
}

/// The page that [`back`] comes to, to be drawn under the one a finger takes away. `None`: it is not one of the places, and shows when it comes.
pub(super) fn beneath(s: &State, k: &Kit) -> Option<El> {
    let issues = || s.model.board.is_some().then_some(To::Issues);
    let to = match here(s) {
        Some(_) => To::Home,
        None if s.settings.page.is_some() || s.files.path.is_some() => return None,
        None if crate::code::talk_is_over(s) => return None,
        // The list of them is under it.
        None if s.views.page && s.views.inside() => return None,
        None if board::page(s).is_some() && s.inbox => return None,
        None if s.inbox || s.model.create.shown => To::Home,
        None if board::page(s).is_some() || s.files.shelf.is_some() || s.views.page => {
            match (s.list, s.home) {
                (true, _) => To::List,
                (_, true) => To::Home,
                _ => issues()?,
            }
        }
        None if s.board.settings.is_some() => issues()?,
        None => To::List,
    };
    // One project is over all of them, and what is in it is over it.
    let within = match (s.list, over(s)) {
        (true, true) => s.within.clone(),
        (true, false) => None,
        _ => project(s),
    };
    // What would open over it is not for now.
    let mut layer = Vec::new();
    let k = &moe_kit::swipe::beneath(k);
    Some(match to {
        To::Home => super::home::page(s, k, &mut layer),
        To::Issues => super::board::board(s, k, &mut layer),
        To::List if width(k) == Width::Compact => {
            super::projects::page(s, k, &mut layer, within.as_deref())
        }
        To::List => super::sidebar::sidebar(s, k, &mut layer),
        To::Hub | To::Search => return None,
    })
}

/// How many times [`back`] can be done.
pub(crate) fn depth(s: &State) -> usize {
    // On a phone what a project has is in the page of that project.
    let deep = usize::from(s.phone.get() && !s.home);
    let place = if s.home {
        0
    } else if s.list {
        1 + usize::from(s.within.is_some()) * deep
    } else if s.inbox || s.model.create.shown || crate::hub::is_open(s) {
        1
    } else if s.model.board.is_some() {
        1 + 2 * deep
    } else if s.model.conversation().is_none() {
        0
    } else {
        2 + deep * usize::from(project(s).is_some())
    };
    let over = [
        s.surface.is_some_and(is_over),
        s.settings.page.is_some(),
        s.settings.page.is_some() && s.settings.inside,
        board::page(s).is_some(),
        s.files.shelf.is_some(),
        s.files.path.is_some(),
        crate::code::talk_is_over(s),
        s.views.page,
        s.views.page && s.views.inside(),
        s.board.settings.is_some(),
    ];
    place + over.into_iter().filter(|is| *is).count() + s.files.followed()
}

/// To what this page is in: the issues for an issue, the project for its issues and its conversations, the start for the rest.
fn leave(s: &mut State, tx: &mut Tx) {
    if std::mem::take(&mut s.settings.inside) {
    } else if s.settings.page.is_some() {
        crate::settings::form::close(s);
    } else if board::leave(s) || crate::files::leave(s) || crate::views::leave(s) {
    } else if s.board.settings.is_some() {
        board::turn_settings(s, tx.clock(), None);
    } else if std::mem::take(&mut s.inbox) || s.model.create.shown {
        s.home = true;
    } else if crate::tabs::has_tabs(s) {
        // What was there before in this tab, or the conversation its page is about.
        if !crate::panel::leave_page(s) {
            s.send(tx.clock(), Event::LeavePane);
        }
    } else {
        // From a project to all of them, or into the project of what was on screen.
        s.within = if s.list { None } else { project(s) };
        s.list = true;
    }
}
