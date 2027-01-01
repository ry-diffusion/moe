//! The conversations that share the window, side by side (docs/specs/2027-01-01-split-view.md and docs/state-machines/columns.md). One of them is
//! the active one, which is [`Model::open`]: what every action, key and question is about. What the window keeps of the others while they are on
//! screen waits in an [`Aside`], and is put in the place of the active one's for as long as something happens to them.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use moe_core::Img;
use moe_proto::{
    Composer, Item, QueuedMessage, SessionInfo, SessionStatus, TaskOutput, TasksReply, Watch,
};
use rune::Tx;
use rune::machine::{Attempt, Effects};

use moe_kit::columns::EVEN;

use crate::app::State;
use crate::composer::Draft;
use crate::load::Load;
use crate::model::{Conversation, Effect, Event, Fetch, Found, Model, Read, TURN_SAID};
use crate::panes::Panes;
use crate::talk::{self, Mark, Picture};
use crate::tree::archived;
use crate::writes::Pending;

/// How many there may be.
pub const MOST: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// The session it shows.
    pub key: String,
    /// Its part of the width, against the parts of the others.
    pub share: f32,
}

/// From the left. None at all while there is only the conversation, which is how the window starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Columns {
    pub all: Vec<Column>,
    /// Which one is active. It stays while a board or another page is over them.
    pub at: usize,
    /// The first one that shows, while there is no room for all.
    from: usize,
    /// The ones that were in the list while they had a column: when they are archived they leave it. One that was opened from the archive stays.
    live: HashSet<String>,
}

impl Columns {
    /// As they were left.
    pub fn kept(all: Vec<Column>, at: usize) -> Self {
        Self {
            all,
            at,
            ..Self::default()
        }
    }

    pub fn place(&self, key: &str) -> Option<usize> {
        self.all.iter().position(|c| c.key == key)
    }

    pub fn has(&self, key: &str) -> bool {
        self.place(key).is_some()
    }

    /// The ones that show when there is room for `room`: always the active one, and the same as before for as long as it is one of them, so
    /// that a press in one never moves it.
    pub fn shown(&self, room: usize) -> Range<usize> {
        let many = room.clamp(1, self.all.len().max(1));
        let least = (self.at + 1).saturating_sub(many);
        let most = self.at.min(self.all.len().saturating_sub(many));
        let from = self.from.clamp(least.min(most), most);
        from..(from + many).min(self.all.len())
    }

    pub(crate) fn keep_in_sight(&mut self, room: usize) {
        self.from = self.shown(room).start;
    }

    /// With one left there are no columns: the conversation has the window.
    fn settle(&mut self) {
        if self.all.len() < 2 {
            self.all.clear();
        }
        self.at = self.at.min(self.all.len().saturating_sub(1));
    }
}

/// What the window keeps of a conversation only while it is on screen.
#[derive(Debug)]
pub(crate) struct Aside {
    pictures: HashMap<Picture, Load<Img>>,
    tasks: Load<TasksReply>,
    tasks_at: Option<f64>,
    queue: Load<Vec<QueuedMessage>>,
    queue_at: Option<f64>,
    pub(crate) landing: Vec<(Pending, Option<Attempt>)>,
    found: Option<Found>,
    seek: Option<usize>,
    back_to_item: Option<usize>,
    output: Option<(String, Fetch<TaskOutput>)>,
    output_at: Option<f64>,
    about: Option<Composer>,
    hub_line: Option<usize>,
    hub_marked: usize,
    pub(crate) seen: Range<usize>,
    pub(crate) near_top: bool,
    pub(crate) at_end: bool,
    verb: u64,
    verb_at: Option<f64>,
    turn_at: Option<f64>,
    pub(crate) panes: Panes,
}

impl Default for Aside {
    fn default() -> Self {
        Self {
            pictures: HashMap::new(),
            tasks: Load::default(),
            tasks_at: None,
            queue: Load::default(),
            queue_at: None,
            landing: Vec::new(),
            found: None,
            seek: None,
            back_to_item: None,
            output: None,
            output_at: None,
            about: None,
            hub_line: None,
            hub_marked: 0,
            seen: 0..0,
            near_top: false,
            at_end: true,
            verb: 0,
            verb_at: None,
            turn_at: None,
            panes: Panes::default(),
        }
    }
}

/// A conversation on screen, the active one or another: what is asked of the model about it.
#[derive(Clone, Copy)]
pub struct Of<'a> {
    m: &'a Model,
    key: &'a str,
    aside: Option<&'a Aside>,
}

/// What is the model's for the active one and the aside's for another.
macro_rules! kept {
    ($($name:ident: $is:ty),* $(,)?) => {
        $(pub fn $name(self) -> &'a $is {
            self.aside.map_or(&self.m.$name, |a| &a.$name)
        })*
    };
}

impl<'a> Of<'a> {
    kept! {
        pictures: HashMap<Picture, Load<Img>>,
        tasks: Load<TasksReply>,
        queue: Load<Vec<QueuedMessage>>,
        found: Option<Found>,
        about: Option<Composer>,
        hub_line: Option<usize>,
        seen: Range<usize>,
        at_end: bool,
        verb: u64,
        panes: Panes,
    }

    pub(crate) fn landing(self) -> &'a [(Pending, Option<Attempt>)] {
        self.aside.map_or(&self.m.landing, |a| &a.landing)
    }

    pub(crate) fn model(self) -> &'a Model {
        self.m
    }

    /// What is written in its box.
    pub fn draft(self) -> Option<&'a Draft> {
        let key = (self.m.connection, self.key.to_string());
        self.m.boxes.drafts.get(&key)
    }

    /// Whether this part of it is open. A thought is while it is written, unless the person closed it.
    pub fn is_open(self, mark: Mark, item: Option<&Item>) -> bool {
        let marks = self.m.marks.get(self.key);
        let turned = marks.is_some_and(|m| m.contains(&mark));
        match (mark, item) {
            (Mark::Item(at), Some(Item::Thought { .. })) => {
                self.m.view.thought_is_open(self.is_thinking(at), turned)
            }
            (Mark::Group(_), _) => self.m.view.steps_are_open(turned),
            _ => turned,
        }
    }

    /// It is the one that actions are about.
    pub fn is_active(self) -> bool {
        self.m.open.as_deref() == Some(self.key)
    }

    pub fn key(self) -> &'a str {
        self.key
    }

    pub fn info(self) -> Option<&'a SessionInfo> {
        self.m.session(self.key)
    }

    pub fn shown(self) -> Option<&'a Conversation> {
        self.m.conversations.get(self.key)?.load.shown()
    }

    fn is(self, status: SessionStatus) -> bool {
        self.info().is_some_and(|s| s.status == status)
    }

    /// Its agent is at work.
    pub fn running(self) -> bool {
        self.is(SessionStatus::Running)
    }

    /// The thought at `at` is still being written.
    pub fn is_thinking(self, at: usize) -> bool {
        self.running() && self.shown().is_some_and(|c| c.end() == at + 1)
    }

    /// The agent works and nothing else on screen says so. A conversation with nothing in it says that instead.
    pub fn works_in_silence(self) -> bool {
        let last = self.shown().and_then(|c| c.items.last());
        self.running() && last.is_some_and(talk::is_silent)
    }

    /// Its agent is starting, which only this says: nothing in the conversation is being written yet.
    pub fn starts(self) -> bool {
        let last = self.shown().map(|c| c.items.last());
        self.is(SessionStatus::Connecting)
            && last.is_some_and(|last| last.is_none_or(talk::is_past))
    }

    /// For how long its agent has been in its turn, in seconds, while a line has room for it, as in the current interface: the one that says
    /// that the agent starts or thinks, and the last row when it is several steps together. The Host tells when the turn started, so it is
    /// right for who connects in the middle of it.
    pub fn turn_secs(self) -> Option<u64> {
        let c = self.shown()?;
        let at_steps = || {
            let last = c.rows().last();
            self.running()
                && last.is_some_and(|&(from, to)| {
                    let Some(Item::Tool(step)) = c.window().get(from) else {
                        return false;
                    };
                    // With a row for each step, the one that runs says it.
                    let many = to - from > 1 || self.m.steps_apart() && step.status.is_live();
                    many && to == c.end()
                })
        };
        if !(self.starts() || self.works_in_silence() || at_steps()) {
            return None;
        }
        let since = self.info()?.place.as_ref()?.turn_started?;
        // The clock of another computer may be ahead of this one.
        Some(u64::try_from(crate::tree::unix_now() - since).unwrap_or(0))
    }

    /// The same when it is long enough to be said.
    pub fn turn_said(self) -> Option<u64> {
        self.turn_secs().filter(|secs| *secs >= TURN_SAID)
    }

    /// The pull requests it waits for.
    pub fn watches(self) -> &'a [Watch] {
        self.about().as_ref().map_or(&[], |a| &a.watches)
    }
}

impl Model {
    /// What is known of the conversation of a column.
    pub fn of<'a>(&'a self, key: &'a str) -> Of<'a> {
        Of {
            m: self,
            key,
            aside: self.asides.get(key),
        }
    }

    /// The same of the active one, while a conversation is open.
    pub(crate) fn here(&self) -> Option<Of<'_>> {
        self.open.as_deref().map(|key| self.of(key))
    }

    /// The same of this one, while it is on screen: only then is anything kept of it.
    pub(crate) fn on_screen<'a>(&'a self, key: &'a str) -> Option<Of<'a>> {
        let of = self.of(key);
        (of.aside.is_some() || of.is_active()).then_some(of)
    }

    /// This picture, of whichever column shows it.
    pub(crate) fn picture(&self, of: &Picture) -> Option<&Load<Img>> {
        let beside = || self.asides.values().find_map(|a| a.pictures.get(of));
        self.pictures.get(of).or_else(beside)
    }

    pub(crate) fn pictures_beside(&self) -> impl Iterator<Item = &Picture> {
        self.asides.values().flat_map(|a| a.pictures.keys())
    }

    /// These rows of it are on screen. True when one needs something.
    pub(crate) fn saw(&mut self, key: &str, seen: Range<usize>) -> bool {
        self.in_place(key, |m| {
            m.seen = seen;
            m.wants()
        })
    }

    /// Its first row is about to show, or is not.
    pub(crate) fn near_top(&mut self, key: &str, near: bool) -> bool {
        self.in_place(key, |m| {
            m.near_top = near;
            m.wants()
        })
    }

    /// Its end is in sight, or is not.
    pub(crate) fn ends(&mut self, key: &str, at: bool) {
        self.in_place(key, |m| {
            m.at_end = at;
            false
        });
    }

    fn in_place(&mut self, key: &str, does: impl FnOnce(&mut Self) -> bool) -> bool {
        if self.open.as_deref() == Some(key) {
            return does(self);
        }
        self.as_open(key, does).unwrap_or(false)
    }

    /// The box of this conversation.
    pub(crate) fn draft_in(&mut self, key: &str) -> Option<&mut Draft> {
        self.boxes
            .drafts
            .get_mut(&(self.connection, key.to_string()))
    }

    /// The panes of this conversation.
    pub(crate) fn panes_in(&mut self, key: &str) -> &mut Panes {
        match self.asides.get_mut(key) {
            Some(a) => &mut a.panes,
            None => &mut self.panes,
        }
    }

    /// The keys of the columns that are not the active one.
    pub(crate) fn beside_open(&self) -> Vec<String> {
        self.asides.keys().cloned().collect()
    }

    fn trade(&mut self, a: &mut Aside) {
        use std::mem::swap;
        swap(&mut self.pictures, &mut a.pictures);
        swap(&mut self.tasks, &mut a.tasks);
        swap(&mut self.tasks_at, &mut a.tasks_at);
        swap(&mut self.queue, &mut a.queue);
        swap(&mut self.queue_at, &mut a.queue_at);
        swap(&mut self.landing, &mut a.landing);
        swap(&mut self.found, &mut a.found);
        swap(&mut self.seek, &mut a.seek);
        swap(&mut self.back_to_item, &mut a.back_to_item);
        swap(&mut self.output, &mut a.output);
        swap(&mut self.output_at, &mut a.output_at);
        swap(&mut self.about, &mut a.about);
        swap(&mut self.hub_line, &mut a.hub_line);
        swap(&mut self.hub_marked, &mut a.hub_marked);
        swap(&mut self.seen, &mut a.seen);
        swap(&mut self.near_top, &mut a.near_top);
        swap(&mut self.at_end, &mut a.at_end);
        swap(&mut self.verb, &mut a.verb);
        swap(&mut self.verb_at, &mut a.verb_at);
        swap(&mut self.turn_at, &mut a.turn_at);
        swap(&mut self.panes, &mut a.panes);
    }

    /// Does this as if the conversation of this column were the open one. `None` when it is in none, or is the active one.
    pub(crate) fn as_open<T>(&mut self, key: &str, does: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let mut aside = self.asides.remove(key)?;
        let open = self.open.replace(key.to_string());
        self.trade(&mut aside);
        let out = does(self);
        self.trade(&mut aside);
        self.open = open;
        self.asides.insert(key.to_string(), aside);
        Some(out)
    }

    /// Makes this column the active one, without changing where it is. What is shown of the two stays as it was.
    fn turn_to(&mut self, at: usize) {
        let Some(key) = self.columns.all.get(at).map(|c| c.key.clone()) else {
            return;
        };
        if self.open.as_ref() == Some(&key) {
            return;
        }
        let left = self.open.take();
        // Over a board nobody is open, and the one that was has nothing kept of it.
        let left = left.or_else(|| Some(self.columns.all.get(self.columns.at)?.key.clone()));
        // The search is of whoever looks for something, and the log is of a pane that closes with this.
        (self.found, self.seek, self.output, self.output_at) = (None, None, None, None);
        let mut aside = self.asides.remove(&key).unwrap_or_default();
        self.panes.hands_over(&mut aside.panes);
        self.trade(&mut aside);
        if let Some(left) = left.filter(|left| *left != key) {
            self.asides.insert(left, aside);
        }
        self.finished.remove(&key);
        self.columns.at = at;
        self.open = Some(key);
    }

    /// The active column is the one of this conversation, which is in one.
    pub(crate) fn enter_column(&mut self, now: f64, key: &str) -> Effects<Effect> {
        let Some(at) = self.columns.place(key) else {
            return Effects::none();
        };
        let covered = self.open.is_none();
        let known = self.asides.contains_key(key);
        self.board = None;
        self.leave_create();
        self.turn_to(at);
        self.follow_open();
        self.draft_mut();
        let mut effects = Effects::one(Effect::Redraw);
        if !known {
            self.hub_opened();
            effects.extend(self.ask(now, Read::Conversation(key.to_string())));
        }
        // What was under the board was let go of.
        if covered {
            for key in self.beside_open() {
                effects.extend(self.wake(now, &key));
            }
        }
        effects.extend(self.look_at_places(now, false));
        effects
    }

    /// Reads a conversation that is beside the open one from the start.
    fn wake(&mut self, now: f64, key: &str) -> Effects<Effect> {
        let read = |m: &mut Self| {
            m.hub_opened();
            m.draft_mut();
            m.ask(now, Read::Conversation(key.to_string()))
        };
        self.as_open(key, read).unwrap_or_else(Effects::none)
    }

    /// Whether one more may be put beside the active one.
    pub fn may_add(&self) -> bool {
        self.open.is_some() && self.columns.all.len() < MOST
    }

    /// Opens this conversation in a column of its own, at the right of the active one, and goes to it. One that is in a column already is gone to.
    pub(crate) fn open_beside(&mut self, now: f64, key: String) -> Effects<Effect> {
        let at = self.columns.at + 1;
        self.open_at(now, key, at)
    }

    /// The same at this place, or as near to it as there is.
    pub(crate) fn open_at(&mut self, now: f64, key: String, at: usize) -> Effects<Effect> {
        if self.open.as_ref() == Some(&key) {
            return Effects::none();
        }
        if self.columns.has(&key) {
            return self.enter_column(now, &key);
        }
        if !self.may_add() {
            return Effects::none();
        }
        let (Some(open), all) = (&self.open, &mut self.columns.all) else {
            return Effects::none();
        };
        if all.is_empty() {
            let key = open.clone();
            all.push(Column { key, share: EVEN });
        }
        // As wide as the others are between them.
        let wide: f32 = all.iter().map(|c| c.share).sum();
        let many = all.iter().fold(0.0, |n, _| n + EVEN);
        let share = wide / many;
        let at = at.min(all.len());
        all.insert(
            at,
            Column {
                key: key.clone(),
                share,
            },
        );
        if at <= self.columns.at {
            self.columns.at += 1;
        }
        self.back.retain(|k| *k != key);
        self.enter_column(now, &key)
    }

    /// The column of a conversation leaves. When it is the active one, the one at its right is, or at its left when there is none. The last one
    /// stays.
    pub(crate) fn close_column(&mut self, key: &str) -> Effects<Effect> {
        let Some(at) = self.columns.place(key) else {
            return Effects::none();
        };
        if at == self.columns.at && self.open.is_none() {
            return self.close_under(at);
        }
        if at == self.columns.at {
            let next = if at + 1 < self.columns.all.len() {
                at + 1
            } else {
                at - 1
            };
            self.turn_to(next);
            self.follow_open();
        }
        self.drop_column(at);
        Effects::one(Effect::Redraw)
    }

    /// The active one leaves while a board is over them: the next is the active one when they are seen again, and nobody is opened meanwhile.
    fn close_under(&mut self, at: usize) -> Effects<Effect> {
        let all = &self.columns.all;
        let next = all.get(at + 1).or_else(|| all.get(at.checked_sub(1)?));
        let next = next.map(|c| c.key.clone());
        let gone = all[at].key.clone();
        if let Some(next) = next {
            let mut aside = self.asides.remove(&next).unwrap_or_default();
            self.panes.hands_over(&mut aside.panes);
            self.panes = aside.panes;
            // The way back from the board is to it.
            if let Some(last) = self.back.last_mut().filter(|k| **k == gone) {
                *last = next;
            }
        }
        self.drop_column(at);
        Effects::one(Effect::Redraw)
    }

    fn drop_column(&mut self, at: usize) {
        let gone = self.columns.all.remove(at);
        self.asides.remove(&gone.key);
        if at < self.columns.at {
            self.columns.at -= 1;
        }
        self.columns.settle();
        // With one left nothing is kept beside it.
        self.asides.retain(|k, _| self.columns.has(k));
    }

    /// Only the active one stays.
    pub(crate) fn only_column(&mut self) -> Effects<Effect> {
        self.asides.clear();
        self.columns = Columns::default();
        Effects::one(Effect::Redraw)
    }

    /// The active one goes one place to a side.
    pub(crate) fn move_column(&mut self, right: bool) -> Effects<Effect> {
        let Some(to) = self.next_to(right) else {
            return Effects::none();
        };
        self.columns.all.swap(self.columns.at, to);
        self.columns.at = to;
        Effects::one(Effect::Redraw)
    }

    /// The place beside the active one, when there is a column there.
    pub(crate) fn next_to(&self, right: bool) -> Option<usize> {
        let at = self.columns.at;
        let to = if right {
            at.checked_add(1)
        } else {
            at.checked_sub(1)
        };
        to.filter(|to| *to < self.columns.all.len())
    }

    /// This column takes `to` of `both`, which is its part with the ones of all that show at its right: those keep what each is of the rest.
    pub(crate) fn share_column(&mut self, key: &str, both: f32, to: f32) {
        let Some(at) = self.columns.place(key) else {
            return;
        };
        let was = self.columns.all[at].share;
        let (is, rest) = (both * to, both - was);
        if rest <= 0.0 || is <= 0.0 || is >= both {
            return;
        }
        self.columns.all[at].share = is;
        // The ones further than what shows are not of this line, and nobody sees them change.
        for c in &mut self.columns.all[at + 1..] {
            c.share *= (both - is) / rest;
        }
    }

    pub(crate) fn even_columns(&mut self) {
        for c in &mut self.columns.all {
            c.share = EVEN;
        }
    }

    /// The columns the last run ended with, without the conversations that are gone.
    pub(crate) fn bring_columns(&mut self, now: f64, kept: Columns) -> Effects<Effect> {
        let active = kept.all.get(kept.at).map(|c| c.key.clone());
        let mut all = kept.all;
        all.retain(|c| self.session(&c.key).is_some_and(|s| !archived(s)));
        all.truncate(MOST);
        let of = |key: &String| all.iter().position(|c| c.key == *key);
        let at = self.open.as_ref().or(active.as_ref()).and_then(of);
        // What is open was opened otherwise, and it is what the person sees.
        let Some(at) = at.filter(|_| all.len() > 1) else {
            return Effects::none();
        };
        self.columns = Columns::kept(all, at);
        let others = self.columns.all.iter().enumerate();
        let others = others.filter(|(n, _)| *n != at).map(|(_, c)| c.key.clone());
        let mut effects = Effects::one(Effect::Redraw);
        for key in others.collect::<Vec<_>>() {
            self.asides.insert(key.clone(), Aside::default());
            effects.extend(self.wake(now, &key));
        }
        effects
    }

    /// The columns of these sessions leave: nothing leads to them any more.
    pub(crate) fn forget_columns(&mut self, ids: &[String]) {
        for id in ids {
            if self.columns.has(id) {
                self.close_column(id);
            }
        }
    }

    /// The ones that the list does not have any more.
    pub(crate) fn gone_columns(&mut self) {
        if self.columns.all.is_empty() || self.sessions.load.shown().is_none() {
            return;
        }
        let all = self.columns.all.iter().map(|c| c.key.clone());
        let gone: Vec<_> = all
            .filter(|k| self.open.as_ref() != Some(k) && self.session(k).is_none())
            .collect();
        self.forget_columns(&gone);
    }

    /// The ones that were archived since they have a column. Whether any was.
    fn archived_columns(&mut self) -> bool {
        let (mut live, mut gone) = (HashSet::new(), Vec::new());
        for Column { key, .. } in &self.columns.all {
            match self.session(key).map(archived) {
                Some(false) => drop(live.insert(key.clone())),
                Some(true) if self.columns.live.contains(key) => gone.push(key.clone()),
                _ => {}
            }
        }
        self.columns.live = live;
        self.forget_columns(&gone);
        !gone.is_empty()
    }

    /// The column whose question this answer is of, when it is not the active one.
    pub(crate) fn asker(&self, read: &Read, attempt: Attempt) -> Option<String> {
        let waits = |key: &&String| {
            let a = &self.asides[*key];
            match read {
                Read::Picture(p) => a.pictures.get(p).and_then(Load::waiting_for) == Some(attempt),
                Read::Panel(ask) => a.panes.waits_for(ask, attempt),
                Read::Tasks(of)
                | Read::Queue(of)
                | Read::Conversation(of)
                | Read::Older(of, _)
                | Read::Found(of, _)
                | Read::Output(of, _) => of == *key,
                _ => false,
            }
        };
        self.asides.keys().find(waits).cloned()
    }

    /// The clock, for the ones that are not active: what they wait for, what they show of the time and what the rows in sight need.
    pub(crate) fn tick_columns(&mut self, now: f64) -> (bool, Effects<Effect>) {
        let (mut changed, mut effects) = (self.archived_columns(), Effects::none());
        for key in self.beside_open() {
            let ticked = self.as_open(&key, |m| {
                let changed = m.tick_talk(now);
                let mut effects = m.ask_for_seen(now);
                effects.extend(m.ask_for_panes(now));
                effects.extend(m.look_at_places(now, false));
                effects.extend(m.see_hub(now));
                (changed, effects)
            });
            if let Some((moved, asked)) = ticked {
                changed |= moved;
                effects.extend(asked);
            }
        }
        (changed, effects)
    }

    /// When the clock matters to one of them.
    pub(crate) fn columns_due(&self) -> Option<f64> {
        let one = |(key, a): (&String, &Aside)| {
            let held = self.conversations.get(key);
            let up = !self.cut_off();
            [
                held.and_then(Fetch::due),
                held.and_then(|f| f.load.shown()?.rests_until()),
                a.tasks_at.filter(|_| up && a.tasks.waiting_for().is_none()),
                a.queue_at.filter(|_| up && a.queue.waiting_for().is_none()),
                a.verb_at,
                a.turn_at,
                a.panes.due().filter(|_| up),
            ]
            .into_iter()
            .flatten()
            .min_by(f64::total_cmp)
        };
        self.asides.iter().filter_map(one).min_by(f64::total_cmp)
    }
}

/// The conversation of this column is the one the next thing is about. Nothing happens when it is that already, or is in none.
pub(crate) fn enter(s: &mut State, now: f64, key: &str) -> bool {
    let other = s.model.open.as_deref() != Some(key) && s.model.columns.has(key);
    other && s.send(now, Event::Column(key.to_string()))
}

/// Opens this conversation in a column beside the active one, and gives it the keyboard.
pub(crate) fn beside(s: &mut State, tx: &mut Tx, id: String) {
    let at = s.model.columns.at + 1;
    open_at(s, tx, id, at);
}

/// The same beside the one of `onto`, at its right or at its left.
pub(crate) fn put(s: &mut State, tx: &mut Tx, id: String, onto: &str, right: bool) {
    let at = s.model.columns.place(onto).unwrap_or(0);
    open_at(s, tx, id, if right { at + 1 } else { at });
}

/// A board or another page over the conversations gives them their place back, to open one beside them.
fn uncover(s: &mut State, now: f64) {
    if !crate::panel::covered(s) {
        return;
    }
    let all = &s.model.columns;
    let active = all.all.get(all.at).map(|c| c.key.clone());
    if s.model.open.is_none() && active.is_none() && !s.model.back.is_empty() {
        s.send(now, Event::Back);
    }
    if let Some(key) = s.model.open.clone().or(active) {
        s.send(now, Event::Open(key));
        crate::settings::form::close(s);
    }
}

fn open_at(s: &mut State, tx: &mut Tx, id: String, at: usize) {
    let now = tx.clock();
    uncover(s, now);
    // There is nothing to be beside: the conversation is opened.
    if s.model.open.is_none() {
        s.send(now, Event::Open(id));
    } else if s.model.may_add() || s.model.columns.has(&id) {
        crate::panel::leave_page(s);
        s.send(now, Event::PutAt(id, at));
    } else {
        let why = s.i18n.t("act-columns-full");
        s.send(now, Event::Failed("write-column", why));
        return;
    }
    crate::view::composer::focus_box(s, tx);
}

/// Goes to the column at this place, and the keyboard with it.
pub(crate) fn go(s: &mut State, tx: &mut Tx, at: Option<usize>) {
    let key = at
        .and_then(|at| s.model.columns.all.get(at))
        .map(|c| c.key.clone());
    if let Some(key) = key {
        enter(s, tx.clock(), &key);
        crate::view::composer::focus_box(s, tx);
    }
}

/// Goes to the next one that has no room, which then shows.
pub(crate) fn go_hidden(s: &mut State, tx: &mut Tx) {
    let all = &s.model.columns;
    let shown = all.shown(s.columns_fit.get());
    let next = (shown.end < all.all.len()).then_some(shown.end);
    go(s, tx, next.or(shown.start.checked_sub(1)));
}

pub(crate) fn close(s: &mut State, tx: &mut Tx) {
    if let Some(key) = s.model.open.clone() {
        s.send(tx.clock(), Event::CloseColumn(key));
        crate::view::composer::focus_box(s, tx);
    }
}

/// How many wait for a wider window.
pub(crate) fn hidden(s: &State) -> usize {
    let all = &s.model.columns;
    all.all.len() - all.shown(s.columns_fit.get()).len()
}
