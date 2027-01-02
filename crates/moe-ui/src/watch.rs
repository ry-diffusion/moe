//! What the window tells whoever runs it, each time it changes: whether the person is in the middle of something, which a restart would lose, and
//! what is on the screen, to come back to it.

use moe_core::last_view::ScrollMark;

use crate::app::State;
use crate::model::{COME_BACK_AFTER, Event, Model};
use crate::tree;

/// What is on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Session(String),
    /// The board of a project, by its path.
    Board(String),
    /// Nothing is open yet.
    New,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// Something is written that was not sent.
    pub writing: bool,
    /// Something is open over the window, or a name is being changed.
    pub busy: bool,
    /// `None` until the list of sessions came: what the last run left on the screen still stands.
    pub place: Option<Place>,
    /// Where the conversation of `place` is being read.
    pub scroll: Option<ScrollMark>,
    /// The project the list is narrowed to.
    pub focus: Option<String>,
    /// How the pages were left (`kept.rs`), in its own words. `None` until the list came.
    pub pages: Option<String>,
    /// What waits for a machine that is off, and where each project runs (`twins.rs`): a part of `pages`, for who keeps only this.
    pub twins: Option<String>,
    /// What the person wrote in files and did not save (`code.rs`). `None` until something of it changed.
    pub unsaved: Option<std::sync::Arc<str>>,
}

pub type Watch = Box<dyn Fn(&Seen)>;

impl Model {
    pub(crate) fn writes(&self) -> bool {
        let forms = self.boxes.forms.values();
        self.boxes.drafts.values().any(|d| !d.is_empty())
            || forms.into_iter().any(|f| !f.other.text.trim().is_empty())
    }
}

impl State {
    pub fn seen(&self) -> Seen {
        let m = &self.model;
        let words = [&self.board.ask, &self.create.idea];
        let change = crate::changes::draft(self).map(|d| &d.message);
        let typed = words.into_iter().chain(change);
        // A board and a project are told by their path, which another machine may have too: only the ones of the first are gone back to.
        let first = self.in_use() == 0;
        let place = match (&m.board, &m.open) {
            (Some(_), _) if !first => Place::New,
            (Some(project), _) => Place::Board(project.clone()),
            (_, Some(key)) => Place::Session(key.clone()),
            _ => Place::New,
        };
        let scroll = match &place {
            Place::Session(key) => self.reading.of(key).map(|mark| {
                let loaded = m.conversation().and_then(|(_, f)| f.load.shown());
                // While it waits to be gone back to, it says what it was kept with.
                let loaded = loaded.filter(|_| !self.reading.waits_for(key));
                let items = loaded.map_or(mark.items, crate::talk::Conversation::end);
                ScrollMark { items, ..mark }
            }),
            _ => None,
        };
        Seen {
            focus: m.focus.clone().filter(|_| first),
            unsaved: self.unsaved_kept.clone(),
            // What waits for a machine is kept even when a filter, or nothing at all, leaves no rows.
            pages: (!self.first().rows.is_empty()
                || !self.twins.waits.is_empty() && self.first().grouped().is_some())
            .then(|| crate::kept::write(self)),
            twins: crate::twins::kept(self),
            scroll: scroll.filter(|_| !m.rows.is_empty()),
            writing: self.held_write()
                || m.writes()
                || typed.into_iter().any(|t| !t.text.trim().is_empty()),
            busy: self.surface.is_some() || self.renaming.is_some() || self.finding.is_some(),
            place: (!m.rows.is_empty() && self.back_to.is_none()).then_some(place),
        }
    }

    pub(crate) fn tell(&mut self) {
        crate::kept::note(self);
        let Some(watch) = &self.watch else { return };
        let now = self.seen();
        if now != self.told_last {
            watch(&now);
            self.told_last = now;
        }
    }

    /// The notices of the Host that are open now, for the window of the program that owns it. They show in the corner, and the last ones first
    /// when they are many.
    pub fn shows(&mut self, open: Vec<moe_proto::Notice>) {
        self.first_mut().of_host = open;
    }

    /// The store got slow, or stopped being: the title bar warns of it while its setting is on.
    pub fn slow_io(&mut self, slowest: Option<Vec<(String, u64, usize)>>) {
        self.slowest = slowest;
    }

    /// Goes to this place, if it is still there. Whatever was open over the window closes, or it would cover it.
    pub fn go(&mut self, now: f64, place: Place) -> bool {
        let there = match &place {
            Place::Session(key) => {
                let all = self.machines();
                let mut found = all.iter().filter_map(|(_, m)| m.session(key));
                found.any(|s| !tree::archived(s))
            }
            Place::Board(_) => true,
            Place::New => false,
        };
        if !there {
            return false;
        }
        self.surface = None;
        match place {
            Place::Session(key) => {
                let n = self.machine_of(&key).unwrap_or(self.in_use());
                self.open_at(now, n, key)
            }
            Place::Board(project) => {
                self.take_up(now, 0);
                self.send(now, Event::Board(project))
            }
            Place::New => false,
        }
    }

    /// Once the list is there: what the last run ended on, unless it is gone or the person already went somewhere.
    pub(crate) fn come_back(&mut self, now: f64) -> bool {
        if self.model.rows.is_empty() {
            return false;
        }
        // Against the line of the start it says how long opening takes (MOE-1274).
        if !std::mem::replace(&mut self.listed, true) {
            tracing::info!(rows = self.model.rows.len(), "the list is on screen");
        }
        let nowhere = |m: &Model| m.open.is_none() && m.board.is_none();
        if let Some(Place::Session(key)) = &self.back_to {
            // It may be on a machine that did not answer yet. The person is not kept from going anywhere meanwhile.
            let until = *self.back_until.get_or_insert(now + COME_BACK_AFTER);
            let waits = self.machine_of(key).is_none() && self.one_is_coming();
            if waits && now < until && nowhere(&self.model) {
                return false;
            }
        }
        // Who went somewhere meanwhile stays there.
        let free = nowhere(&self.model);
        let place = self.back_to.take().filter(|_| free);
        let went = place.is_some_and(|place| self.go(now, place));
        let Some(split) = self.split_left.take() else {
            return went;
        };
        // What it ended on is gone, and the ones beside it are not.
        let goes_to = split.all.get(split.at).map(|c| c.key.clone());
        let paged = goes_to.as_deref().is_some_and(crate::columns::is_page);
        let other = |open: &String| !split.has(open);
        if !free && paged && self.model.open.as_ref().is_some_and(other) {
            self.pages_left.clear();
            return went;
        }
        let found = went || !nowhere(&self.model) || {
            let left = split.all.iter().map(|c| Place::Session(c.key.clone()));
            left.into_iter().any(|place| self.go(now, place))
        };
        let brought = self.send(now, Event::BringColumns(split));
        self.fill_tabs(now, goes_to.filter(|_| free));
        brought || found
    }

    /// The tabs that are no conversation came back empty: each has what it showed again, and the one that was the active one is.
    fn fill_tabs(&mut self, now: f64, goes_to: Option<String>) {
        let left = std::mem::take(&mut self.pages_left);
        let all = self.model.columns.all.iter();
        let all: Vec<_> = all.map(|c| (c.no, c.key.clone())).collect();
        let no = goes_to.and_then(|key| all.iter().find(|c| c.1 == key).map(|c| c.0));
        for (_, key) in all {
            let Some(page) = left.get(&key).cloned() else {
                continue;
            };
            let other = page.clone();
            if self
                .as_tab(&key, |s| crate::kept::bring(s, now, other))
                .is_none()
            {
                crate::kept::bring(self, now, page);
            }
        }
        let tab = self.model.columns.all.iter().find(|c| Some(c.no) == no);
        if let Some(key) = tab.map(|c| c.key.clone()) {
            crate::columns::enter(self, now, &key);
        }
    }
}
