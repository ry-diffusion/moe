//! The overview of a project (MOE-1584): the line that is always in sight, and the page it opens. What goes on is counted in `glance.rs`, and
//! what this looks like is in `view/overview.rs`. When it opens and closes is in docs/state-machines/columns.md.

use std::collections::BTreeSet;

use moe_proto::Lane;
use rune::{LiveRegion, Tx};

use crate::app::State;
use crate::columns::{self, Place};
use crate::files::{self, Shelf};
use crate::glance::Wait;
use crate::model::{Event, Read};
use crate::tree::Tool;
use crate::{board, issue, panel, tabs};

/// It starts open by itself where this many tabs have room.
const ROOM: usize = 3;

/// An agent that says the same for longer than this has no news. In seconds.
pub const QUIET: i64 = 10 * 60;

#[derive(Default)]
pub struct Overview {
    /// The person turned it off: there is no line and no page.
    pub off: bool,
    /// The projects where it was open once, by itself or not. It never opens by itself there again, so one that was closed stays closed.
    pub opened: BTreeSet<String>,
    /// What waited for the person in the project on the screen when it was last looked at.
    told: Option<(String, Vec<Wait>)>,
}

/// The project the line is of: the one of what is on the screen, or of the list.
pub(crate) fn here(s: &State) -> Option<String> {
    let of = tabs::project(s).or_else(|| s.model.focused().map(String::from));
    of.filter(|_| !s.overview.off && s.model.sessions.load.shown().is_some())
}

/// Where the overview of this project is among the tabs.
fn tab_of(s: &State, of: &str) -> Option<usize> {
    let is = |c: &columns::Column| {
        if let Some(left) = s.pages_left.get(&c.key) {
            return left.is(Shelf::Overview, of);
        }
        let here = s.tab_of(c.no);
        here.files.shelf == Some(Shelf::Overview) && here.card.is_none() && here.of == Some(of)
    };
    s.model.columns.all.iter().position(is)
}

/// The person asks for it: it opens in a tab beside, and where it is open already that is where they go.
pub(crate) fn go(s: &mut State, tx: &mut Tx, of: String) {
    let now = tx.clock();
    if s.phone.get() {
        if s.model.focused() != Some(&of) {
            s.send(now, Event::Focus(Some(of)));
        }
        return files::open(s, now, Shelf::Overview);
    }
    if let Some(at) = tab_of(s, &of) {
        columns::uncover(s, now);
        return columns::go(s, tx, Some(at));
    }
    columns::open_place(s, tx, Place::Tool(Tool::OVERVIEW, of));
}

/// By the keys: the keyboard goes to the first thing on the page.
pub(crate) fn go_by_keys(s: &mut State, tx: &mut Tx, of: String) {
    go(s, tx, of.clone());
    if let Some(first) = crate::view::overview::first(s, &of) {
        tabs::focus_when_shown(s, tx, first, true);
    }
}

/// The same from the tab that asks what to open.
pub(crate) fn pick(s: &mut State, tx: &mut Tx, of: String) {
    if tab_of(s, &of).is_some() {
        return columns::in_new(s, tx, |s, tx| go(s, tx, of));
    }
    columns::open_place(s, tx, Place::Tool(Tool::OVERVIEW, of));
}

/// Goes from a line of the page to what it is about. The page stays where it is: what opens goes to the tab beside it.
pub(crate) fn lead(s: &mut State, tx: &mut Tx, place: Place) {
    if !tabs::has_tabs(s) {
        return columns::open_here(s, tx, place);
    }
    let all = &s.model.columns;
    if let Place::Talk(id) = &place
        && let Some(at) = all.place(id)
    {
        return columns::go(s, tx, Some(at));
    }
    // The one at its left is where the person came from, when the page opened from there.
    let beside = all.at.checked_sub(1).unwrap_or(all.at + 1);
    if beside < all.all.len() {
        columns::go(s, tx, Some(beside));
    }
    columns::open_here(s, tx, place);
}

/// It opens beside the conversation, once in each project, and the conversation stays the active one.
fn starts(s: &mut State, tx: &mut Tx) -> bool {
    let fits = s.columns_fit.get();
    let busy = s.surface.is_some() || s.split_left.is_some() || s.model.parked;
    if s.overview.off || s.phone.get() || fits < ROOM || busy {
        return false;
    }
    if tabs::is_page(s) || panel::covers_all(s) || s.model.cards.shown().is_none() {
        return false;
    }
    let Some(talk) = s.model.open.clone() else {
        return false;
    };
    let of = tabs::project_of_talk(s, &talk);
    let Some(of) = of.filter(|of| s.model.focused() == Some(of)) else {
        return false;
    };
    let all = &s.model.columns.all;
    // One at a time: going through the projects does not fill the window with them.
    let some = |c: &columns::Column| s.tab_of(c.no).files.shelf == Some(Shelf::Overview);
    if s.overview.opened.contains(&of) || all.len().max(1) >= fits || all.iter().any(some) {
        return false;
    }
    tracing::info!(fits, "the overview opens by itself, once in this project");
    columns::open_place(s, tx, Place::Tool(Tool::OVERVIEW, of));
    let at = s.model.columns.place(&talk);
    columns::go(s, tx, at);
    true
}

/// Who listens to the screen hears the line when somebody starts to wait for the person.
fn tells(s: &mut State, tx: &mut Tx) {
    let known = s.model.cards.shown().is_some();
    let Some(of) = here(s).filter(|_| known) else {
        return;
    };
    let waits = &s.model.glance(&of).waits;
    let was = s.overview.told.as_ref().filter(|t| t.0 == of);
    if was.is_some_and(|t| t.1 == *waits) {
        return;
    }
    let new = was.is_some_and(|t| waits.iter().any(|w| !t.1.iter().any(|old| old.is(w))));
    if new {
        let n = waits.len().into();
        tx.announce(s.i18n.ta("overview-waits", &[("n", n)]), LiveRegion::Polite);
    }
    s.overview.told = Some((of, waits.clone()));
}

/// Before each frame. True when something else is on the screen.
pub(crate) fn follow(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let listed = !s.overview.off;
    let mut changed = s.model.has_overview(listed);
    changed |= starts(s, tx);
    tells(s, tx);
    if !panel::covers_all(s) {
        changed |= page(s, now);
    }
    changed
}

/// What the page of the tab in hand still waits for, while it is in sight: the deliveries again when an issue ended, and the whole text of what
/// the person put off.
pub(crate) fn page(s: &mut State, now: f64) -> bool {
    let changed = puts_off(s, now);
    if s.files.shelf != Some(Shelf::Overview) {
        return changed;
    }
    let Some(of) = s.model.focused().map(String::from) else {
        return changed;
    };
    let Some(cards) = s.model.cards.shown() else {
        return changed;
    };
    let ended = |c: &&crate::cards::Card| c.lane == Lane::Done && c.project == of;
    let ended = cards.values().filter(ended).count();
    // With no connection it is asked for when there is one.
    if s.model.cut_off() {
        return changed;
    }
    let was = s.files.ended.replace((of.clone(), ended));
    let more = was.is_some_and(|(p, was)| p == of && ended > was);
    // The page may have come to another project, which nobody asked about.
    if !more && s.model.sheets.diary(&of).is_some() {
        return changed;
    }
    tracing::debug!(
        asks = "the diary, once",
        more,
        "an issue ended, or the project is another"
    );
    s.send(now, Event::Again(Read::Diary(of))) | changed
}

fn puts_off(s: &mut State, now: f64) -> bool {
    let Some(id) = s.board.later else {
        return false;
    };
    let Some(open) = s.model.card.as_ref().filter(|c| c.id == id) else {
        return false;
    };
    if open.full.shown().is_some() {
        s.board.later = None;
        issue::answer(s, now, id, Some(false));
    } else if open.full.load.error().is_some() {
        s.board.later = None;
        let why = s.i18n.t("write-not-sent");
        s.send(now, Event::Failed("write-plan", why));
    } else {
        return false;
    }
    true
}

/// "Not now" to this draft, from its line.
pub(crate) fn put_off(s: &mut State, id: i64) {
    s.board.later = Some(id);
}

/// That answer is on its way, or is about to be.
pub(crate) fn answering(s: &State, of: &board::Form, id: i64) -> bool {
    of.later == Some(id) || issue::going(s, id)
}

#[cfg(test)]
#[path = "overview_tests.rs"]
mod tests;
