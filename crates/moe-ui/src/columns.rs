//! The tabs that share the window, side by side (ADR 0234 and docs/state-machines/columns.md). One of them is the active one, which is what the
//! model has in hand: what every action, key and question is about. What is kept of the others waits in an [`Aside`], and is put in the place of
//! the active one's for as long as something happens to them. What only the window keeps of each is in [`tabs`](crate::tabs).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use moe_core::Img;
use moe_proto::{
    BoardSettings, Composer, DesignFrames, Item, QueuedMessage, SessionInfo, SessionStatus,
    TaskOutput, TasksReply, Watch,
};
use rune::Tx;
use rune::machine::{Attempt, Effects};

use moe_kit::columns::EVEN;

use moe_core::tiles::Pane;

use crate::app::{State, Surface};
use crate::board::{Lanes, OpenCard};
use crate::composer::Draft;
use crate::files::Shelf;
use crate::load::Load;
use crate::model::{Conversation, Effect, Event, Fetch, Found, Model, Read, Saved, TURN_SAID};
use crate::panes::Panes;
use crate::sheets::Sheets;
use crate::talk::{self, Mark, Picture};
use crate::tree::{Tool, ViewId, archived};
use crate::view::go_to;
use crate::writes::Pending;

/// How many there may be.
pub const MOST: usize = 8;

/// What the key of a tab that is of no conversation starts with.
const PAGE: &str = "page-";

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// Given once, and the same whatever the tab goes to show.
    pub no: u32,
    /// The session it shows, or a name of its own when what it shows is no conversation.
    pub key: String,
    /// Its part of the width, against the parts of the others.
    pub share: f32,
}

impl Column {
    pub fn new(key: String, share: f32) -> Self {
        Self { no: 0, key, share }
    }

    /// One of no conversation, the `n`th of those that were kept.
    pub(crate) fn page(n: usize, share: f32) -> Self {
        Self::new(format!("{PAGE}kept-{n}"), share)
    }

    pub fn is_page(&self) -> bool {
        is_page(&self.key)
    }
}

pub(crate) fn is_page(key: &str) -> bool {
    key.starts_with(PAGE)
}

/// From the left. None at all while there is only one tab, which is how the window starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Columns {
    pub all: Vec<Column>,
    /// Which one is active.
    pub at: usize,
    /// The number of what the model has in hand: of the active one, also while it is alone, or of the Hub over all of them.
    pub(crate) now: u32,
    /// The last number that was given.
    given: u32,
    /// The Hub is over them, and each of them is beside.
    pub(crate) away: bool,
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

    fn number(&self, no: u32) -> Option<&Column> {
        self.all.iter().find(|c| c.no == no)
    }

    fn give(&mut self) -> u32 {
        self.given += 1;
        self.given
    }

    /// Nothing that was of a tab before is of one now.
    pub(crate) fn start_again(&mut self) {
        let given = self.given + 1;
        *self = Self {
            now: given,
            given,
            ..Self::default()
        };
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

    /// With one left it is alone: it has the window, and is no column.
    fn settle(&mut self) {
        if self.all.len() < 2 && !self.away {
            self.all.clear();
        }
        self.at = self.at.min(self.all.len().saturating_sub(1));
    }
}

/// What is kept of a tab only while there is one: of its conversation, and of the page it is at.
#[derive(Debug)]
pub(crate) struct Aside {
    /// The conversation that is open in it, which may be under a page.
    pub(crate) open: Option<String>,
    pub(crate) board: Option<String>,
    pub(crate) lanes: Arc<Lanes>,
    pub(crate) settings: Fetch<BoardSettings>,
    pub(crate) card: Option<OpenCard>,
    pub(crate) sheets: Sheets,
    pub(crate) frames: Option<(String, Fetch<DesignFrames>)>,
    saved: Saved,
    pub(crate) back: Vec<String>,
    pub(crate) forward: Vec<String>,
    /// The project the list is of while it is the active one. `None`: it never was.
    focus: Option<Option<String>>,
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

impl Aside {
    /// The project of its page.
    pub(crate) fn project(&self) -> Option<&str> {
        let focus = self.focus.as_ref().and_then(Option::as_deref);
        self.board.as_deref().or(focus)
    }
}

impl Default for Aside {
    fn default() -> Self {
        Self {
            open: None,
            board: None,
            lanes: Arc::default(),
            settings: Fetch::default(),
            card: None,
            sheets: Sheets::default(),
            frames: None,
            saved: Saved::default(),
            back: Vec::new(),
            forward: Vec::new(),
            focus: None,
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

/// What the active tab has, while another is in its place.
pub(crate) struct Swapped {
    active: Aside,
    no: u32,
    now: u32,
    parked: bool,
}

/// A conversation on screen, the active one or another: what is asked of the model about it.
#[derive(Clone, Copy)]
pub struct Of<'a> {
    m: &'a Model,
    key: &'a str,
    /// The tab it is in.
    tab: &'a str,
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
        self.m.tab_key() == Some(self.tab)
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
    /// The key of the active tab, which is the one of its conversation unless it shows another place.
    pub(crate) fn tab_key(&self) -> Option<&str> {
        let tab = self.columns.number(self.columns.now);
        tab.map(|c| c.key.as_str()).or(self.open.as_deref())
    }

    /// What is known of the conversation of a tab, by the key of any of the two.
    pub fn of<'a>(&'a self, key: &'a str) -> Of<'a> {
        let aside = self.asides.get(key);
        let here = || (self.tab_key() == Some(key)).then_some(self.open.as_deref());
        let session = aside.map(|a| a.open.as_deref()).or_else(here).flatten();
        let tab = match self.tab_key() {
            Some(tab) if aside.is_none() && self.open.as_deref() == Some(key) => tab,
            _ => key,
        };
        Of {
            m: self,
            key: session.unwrap_or(key),
            tab,
            aside,
        }
    }

    /// The issue that is open in the tab with this number, which may not be the active one. For what is built after the tab was drawn,
    /// when the active one has its place again: the rows of a long list.
    pub(crate) fn card_in(&self, no: u32) -> Option<&crate::board::OpenCard> {
        match self.columns.number(no) {
            Some(tab) if no != self.columns.now => self.asides.get(&tab.key)?.card.as_ref(),
            _ => self.card.as_ref(),
        }
    }

    /// The same of the active one, while a conversation is open.
    pub(crate) fn here(&self) -> Option<Of<'_>> {
        self.open.as_deref()?;
        self.tab_key().map(|key| self.of(key))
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
        if self.asides.contains_key(key) {
            return self.as_open(key, does).unwrap_or(false);
        }
        (self.of(key).is_active()) && does(self)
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

    /// The keys of the tabs that are not the active one.
    pub(crate) fn beside_open(&self) -> Vec<String> {
        self.asides.keys().cloned().collect()
    }

    /// The same of the ones of conversations.
    pub(crate) fn talks_beside(&self) -> Vec<String> {
        let all = self.asides.keys().filter(|k| !is_page(k));
        all.cloned().collect()
    }

    fn trade(&mut self, a: &mut Aside) {
        use std::mem::swap;
        swap(&mut self.open, &mut a.open);
        swap(&mut self.board, &mut a.board);
        swap(&mut self.lanes, &mut a.lanes);
        swap(&mut self.settings, &mut a.settings);
        swap(&mut self.card, &mut a.card);
        swap(&mut self.sheets, &mut a.sheets);
        swap(&mut self.frames, &mut a.frames);
        swap(&mut self.saved, &mut a.saved);
        swap(&mut self.back, &mut a.back);
        swap(&mut self.forward, &mut a.forward);
        let focus = a.focus.take().unwrap_or_else(|| self.focus.clone());
        a.focus = Some(std::mem::replace(&mut self.focus, focus));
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

    /// Does this as if this tab were the active one. `None` when there is no such tab, or it is the active one.
    pub(crate) fn as_open<T>(&mut self, key: &str, does: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let swapped = self.swap_in(key)?;
        let out = does(self);
        self.swap_out(swapped);
        Some(out)
    }

    /// This tab has the place of the active one until [`Model::swap_out`].
    pub(crate) fn swap_in(&mut self, key: &str) -> Option<Swapped> {
        let no = self.columns.all.iter().find(|c| c.key == key)?.no;
        let mut active = self.asides.remove(key)?;
        self.trade(&mut active);
        Some(Swapped {
            active,
            no,
            now: std::mem::replace(&mut self.columns.now, no),
            parked: std::mem::replace(&mut self.parked, true),
        })
    }

    pub(crate) fn swap_out(&mut self, was: Swapped) {
        let mut aside = was.active;
        (self.columns.now, self.parked) = (was.now, was.parked);
        self.trade(&mut aside);
        // It may have gone to another place meanwhile.
        if let Some(tab) = self.columns.number(was.no) {
            self.asides.insert(tab.key.clone(), aside);
        }
    }

    /// Makes this tab the active one, without changing where it is. What is shown of the two stays as it was.
    fn turn_to(&mut self, at: usize) {
        let Some((key, no)) = self.columns.all.get(at).map(|c| (c.key.clone(), c.no)) else {
            return;
        };
        if self.columns.now == no {
            return;
        }
        // The search is of whoever looks for something, and the log is of a pane that closes with this.
        (self.found, self.seek, self.output, self.output_at) = (None, None, None, None);
        let mut aside = self.asides.remove(&key).unwrap_or_else(|| Aside {
            open: (!is_page(&key)).then(|| key.clone()),
            ..Aside::default()
        });
        self.panes.hands_over(&mut aside.panes);
        let was = self.focus.clone();
        self.trade(&mut aside);
        if !is_page(&key) {
            // The list goes after the conversation, and only when it is of one project.
            self.focus = was;
        }
        if let Some(left) = self.columns.number(self.columns.now) {
            // A new app was over its conversation, which was let go of: it is read again when it is asked for.
            if aside.open.is_none() && !left.is_page() {
                aside.open = Some(left.key.clone());
                aside.back.pop_if(|last| *last == left.key);
            }
            self.asides.insert(left.key.clone(), aside);
        }
        if let Some(open) = &self.open {
            self.finished.remove(open);
        }
        (self.columns.at, self.columns.now, self.columns.away) = (at, no, false);
        self.columns.settle();
    }

    /// The Hub goes over the tabs: each of them is beside, and none is the active one.
    fn lift(&mut self) {
        let Some(key) = self.columns.number(self.columns.now).map(|c| c.key.clone()) else {
            return;
        };
        let (mut aside, focus) = (Aside::default(), self.focus.clone());
        self.panes.hands_over(&mut aside.panes);
        self.trade(&mut aside);
        self.focus = focus;
        self.asides.insert(key, aside);
        self.columns.now = self.columns.give();
        self.columns.away = true;
    }

    /// What is over the tabs gives them their place back.
    pub(crate) fn land(&mut self) {
        if self.columns.away {
            self.turn_to(self.columns.at);
        }
    }

    /// A page is over the conversation of the active tab, or is not any more. While it is the tab is of the page, and the conversation may have
    /// another.
    pub(crate) fn is_under(&mut self, paged: bool) {
        self.paged = paged;
        if paged && self.tab_key().is_some_and(|key| !is_page(key)) {
            self.name_tab(None);
        }
    }

    /// Before this conversation is open: the Hub goes over the tabs, and any other goes in the active one.
    pub(crate) fn make_way(&mut self, hub: bool) {
        if !hub {
            self.land();
        } else if !self.columns.all.is_empty() && !self.columns.away {
            self.lift();
        }
    }

    /// The active tab is of this conversation, or of no conversation.
    pub(crate) fn name_tab(&mut self, open: Option<&str>) {
        let now = self.columns.now;
        let free = |key: &&str| {
            !self
                .columns
                .all
                .iter()
                .any(|c| c.key == **key && c.no != now)
        };
        let other = open.filter(free).map(String::from);
        if let Some(tab) = self.columns.all.iter_mut().find(|c| c.no == now) {
            tab.key = other.unwrap_or_else(|| format!("{PAGE}{now}"));
        }
    }

    /// This tab is the active one.
    pub(crate) fn enter_column(&mut self, now: f64, key: &str) -> Effects<Effect> {
        let Some(at) = self.columns.place(key) else {
            return Effects::none();
        };
        let known = self.asides.contains_key(key) || is_page(key);
        // A new app was over the one that is left.
        let under = self.tab_key().filter(|k| !is_page(k));
        let under = under.filter(|_| self.open.is_none()).map(String::from);
        self.leave_create();
        self.turn_to(at);
        self.follow_open();
        self.draft_mut();
        let mut effects = Effects::one(Effect::Redraw);
        if !known {
            self.hub_opened();
            effects.extend(self.ask(now, Read::Conversation(key.to_string())));
        }
        if let Some(under) = under {
            effects.extend(self.wake(now, &under));
        }
        effects.extend(self.look_at_places(now, false));
        effects
    }

    /// Reads a conversation that is beside the open one from the start.
    fn wake(&mut self, now: f64, key: &str) -> Effects<Effect> {
        let read = |m: &mut Self| {
            m.hub_opened();
            m.draft_mut();
            let open = m.open.clone();
            open.map_or_else(Effects::none, |key| m.ask(now, Read::Conversation(key)))
        };
        self.as_open(key, read).unwrap_or_else(Effects::none)
    }

    /// Whether there may be one more.
    pub fn may_add(&self) -> bool {
        self.columns.all.len() < MOST
    }

    /// Opens this conversation in a tab of its own, at the right of the active one, and goes to it. One that is in a tab already is gone to.
    pub(crate) fn open_beside(&mut self, now: f64, key: String) -> Effects<Effect> {
        let at = self.columns.at + 1;
        self.open_at(now, key, at)
    }

    /// The same at this place, or as near to it as there is.
    pub(crate) fn open_at(&mut self, now: f64, key: String, at: usize) -> Effects<Effect> {
        self.land();
        if self.columns.has(&key) {
            return self.enter_column(now, &key);
        }
        if self.tab_key() == Some(&key) || !self.may_add() {
            return Effects::none();
        }
        self.back.retain(|k| *k != key);
        self.add(Some(key.clone()), at);
        self.enter_column(now, &key)
    }

    /// Opens a tab with nothing in it at this place, and goes to it: what it shows is opened in it next. `under` is the conversation its page is
    /// about, which may be in a tab of its own too.
    pub(crate) fn open_page(
        &mut self,
        now: f64,
        at: usize,
        under: Option<String>,
    ) -> Effects<Effect> {
        self.land();
        if !self.may_add() {
            return Effects::none();
        }
        let key = self.add(None, at);
        let aside = Aside {
            open: under,
            ..Aside::default()
        };
        self.asides.insert(key.clone(), aside);
        self.enter_column(now, &key)
    }

    /// One more, which is not gone to.
    fn add(&mut self, key: Option<String>, at: usize) -> String {
        if self.columns.all.is_empty() {
            let no = self.columns.now;
            let key = self.open.clone().filter(|_| !self.paged);
            let key = key.unwrap_or_else(|| format!("{PAGE}{no}"));
            let share = EVEN;
            self.columns.all.push(Column { no, key, share });
            self.columns.at = 0;
        }
        let no = self.columns.give();
        let key = key.unwrap_or_else(|| format!("{PAGE}{no}"));
        let all = &mut self.columns.all;
        // As wide as the others are between them.
        let wide: f32 = all.iter().map(|c| c.share).sum();
        let many = all.iter().fold(0.0, |n, _| n + EVEN);
        let share = wide / many;
        let at = at.min(all.len());
        all.insert(
            at,
            Column {
                no,
                key: key.clone(),
                share,
            },
        );
        if at <= self.columns.at {
            self.columns.at += 1;
        }
        key
    }

    /// A tab leaves. When it is the active one, the one at its right is, or at its left when there is none. The last one stays.
    pub(crate) fn close_column(&mut self, key: &str) -> Effects<Effect> {
        let Some(at) = self.columns.place(key) else {
            return Effects::none();
        };
        let no = self.columns.all[at].no;
        if no == self.columns.now {
            let next = if at + 1 < self.columns.all.len() {
                at + 1
            } else {
                at - 1
            };
            self.turn_to(next);
            self.follow_open();
        }
        self.drop_column(no);
        Effects::one(Effect::Redraw)
    }

    fn drop_column(&mut self, no: u32) {
        let Some(at) = self.columns.all.iter().position(|c| c.no == no) else {
            return;
        };
        let gone = self.columns.all.remove(at);
        self.asides.remove(&gone.key);
        if at < self.columns.at {
            self.columns.at -= 1;
        }
        self.columns.settle();
        // With one left nothing is kept beside it.
        self.asides.retain(|k, _| self.columns.has(k));
    }

    /// The active tab shows a page about this conversation, which is not in it.
    pub(crate) fn be_about(&mut self, key: String) -> Effects<Effect> {
        self.land();
        self.put_away();
        self.leave_create();
        self.name_tab(None);
        self.open = Some(key);
        self.follow_open();
        Effects::one(Effect::Redraw)
    }

    /// The page of the active tab was left, and nothing is under it. What was there before comes back; or the conversation the page was about, in
    /// the tab it has or else in this one; and a tab that has neither closes.
    pub(crate) fn leave_pane(&mut self, now: f64) -> Effects<Effect> {
        let Some(tab) = self.tab_key().filter(|k| is_page(k)).map(String::from) else {
            return Effects::none();
        };
        let about = self.open.clone();
        if let Some(open) = about.clone().filter(|open| !self.columns.has(open)) {
            self.name_tab(Some(&open));
            self.hub_opened();
            self.draft_mut();
            return self.ask(now, Read::Conversation(open));
        }
        while let Some(before) = self.back.pop() {
            if !self.columns.has(&before) && self.session(&before).is_some() {
                return self.show(now, before);
            }
        }
        let effects = match about {
            Some(open) => self.enter_column(now, &open),
            None => Effects::one(Effect::Redraw),
        };
        self.close_column(&tab);
        effects
    }

    /// The list is of this project, when it is one of the Host's.
    fn looks_at(&mut self, of: Option<&String>) {
        if let Some(of) = of.filter(|of| self.lists(of)) {
            self.focus = Some(of.clone());
        }
    }

    /// Only the active one stays.
    pub(crate) fn only_column(&mut self) -> Effects<Effect> {
        self.land();
        self.asides.clear();
        self.columns.all.clear();
        self.columns.settle();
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

    /// The tabs the last run ended with, without the conversations that are gone. The ones that are no conversation are empty: who kept what they
    /// showed opens it in them.
    pub(crate) fn bring_columns(&mut self, now: f64, kept: Columns) -> Effects<Effect> {
        let active = kept.all.get(kept.at).map(|c| c.key.clone());
        let mut all = kept.all;
        all.retain(|c| c.is_page() || self.session(&c.key).is_some_and(|s| !archived(s)));
        all.truncate(MOST);
        let of = |key: &String| all.iter().position(|c| c.key == *key);
        // What is open was opened otherwise, and it is what the person sees.
        // Unless the active one was a page: this is what was under it.
        let paged = active.as_ref().filter(|key| is_page(key)).and_then(of);
        let at = self.open.as_ref().or(active.as_ref()).and_then(of);
        let at = at.or(paged);
        let Some(at) = at.filter(|_| all.len() > 1 && self.columns.all.is_empty()) else {
            return Effects::none();
        };
        for (n, c) in all.iter_mut().enumerate() {
            c.no = if n == at {
                self.columns.now
            } else {
                self.columns.give()
            };
        }
        (self.columns.all, self.columns.at) = (all, at);
        let others = self.columns.all.iter().enumerate();
        let others = others.filter(|(n, _)| *n != at).map(|(_, c)| c.key.clone());
        let mut effects = Effects::one(Effect::Redraw);
        for key in others.collect::<Vec<_>>() {
            let aside = Aside {
                open: (!is_page(&key)).then(|| key.clone()),
                ..Aside::default()
            };
            self.asides.insert(key.clone(), aside);
            effects.extend(self.wake(now, &key));
        }
        effects
    }

    /// The tabs of these sessions leave: nothing leads to them any more.
    pub(crate) fn forget_columns(&mut self, ids: &[String]) {
        for key in self.tabs_of(|id| ids.iter().any(|i| i == id)) {
            self.close_column(&key);
        }
        for a in self.asides.values_mut() {
            a.open.take_if(|k| ids.contains(k));
            a.back.retain(|k| !ids.contains(k));
            a.forward.retain(|k| !ids.contains(k));
        }
    }

    /// The tabs of the conversations of these sessions. A page that is about one stays, and says what it can.
    fn tabs_of(&self, is: impl Fn(&str) -> bool) -> Vec<String> {
        let all = self.columns.all.iter().filter(|c| !c.is_page());
        let all = all.filter(|c| is(&c.key));
        all.map(|c| c.key.clone()).collect()
    }

    /// The ones that the list does not have any more.
    pub(crate) fn gone_columns(&mut self) {
        if self.columns.all.is_empty() || self.sessions.load.shown().is_none() {
            return;
        }
        let gone =
            self.tabs_of(|id| self.open.as_deref() != Some(id) && self.session(id).is_none());
        for key in gone {
            self.close_column(&key);
        }
    }

    /// The ones that were archived since they have a tab. Whether any was.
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

    /// The tab this answer is for, when it is not the active one.
    pub(crate) fn asker(&mut self, read: &Read, attempt: Attempt) -> Option<String> {
        let tab = self.askers.remove(&attempt);
        if let Read::Conversation(of) | Read::Older(of, _) = read {
            return self.asides.contains_key(of).then(|| of.clone());
        }
        let tab = self.columns.number(tab?)?;
        self.asides.contains_key(&tab.key).then(|| tab.key.clone())
    }

    /// The clock, for the ones that are not active: what they wait for, what they show of the time and what the rows in sight need.
    pub(crate) fn tick_columns(&mut self, now: f64) -> (bool, Effects<Effect>) {
        let (mut changed, mut effects) = (self.archived_columns(), Effects::none());
        for key in self.beside_open() {
            let ticked = self.as_open(&key, |m| {
                let changed = m.tick_talk(now);
                let changed = changed | m.tick_page(now);
                let mut effects = m.ask_for_seen(now);
                effects.extend(m.ask_for_panes(now));
                effects.extend(m.look_for_views(now));
                if let Some(read) = m.sheets.map_again(now).filter(|_| !m.cut_off()) {
                    effects.extend(m.ask(now, read));
                }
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
            let held = self.conversations.get(a.open.as_ref().unwrap_or(key));
            let up = !self.cut_off();
            [
                held.and_then(Fetch::due),
                held.and_then(|f| f.load.shown()?.rests_until()),
                a.tasks_at.filter(|_| up && a.tasks.waiting_for().is_none()),
                a.queue_at.filter(|_| up && a.queue.waiting_for().is_none()),
                a.verb_at,
                a.turn_at,
                a.panes.due().filter(|_| up),
                a.settings.due(),
                a.sheets.due(),
                a.sheets.map_at.filter(|_| up),
                a.frames.as_ref().and_then(|f| f.1.due()),
                a.card.as_ref().and_then(|c| c.full.due()),
                a.card.as_ref().and_then(|c| c.log.due()),
            ]
            .into_iter()
            .flatten()
            .min_by(f64::total_cmp)
        };
        self.asides.iter().filter_map(one).min_by(f64::total_cmp)
    }
}

/// The tab with this key is the one the next thing is about. Nothing happens when it is that already, or there is none.
pub(crate) fn enter(s: &mut State, now: f64, key: &str) -> bool {
    let other = s.model.tab_key() != Some(key) && s.model.columns.has(key);
    other && s.send(now, Event::Column(key.to_string()))
}

/// The same from a part of this conversation, which the active tab may show beside its page.
pub(crate) fn enter_talk(s: &mut State, now: f64, key: &str) -> bool {
    s.model.open.as_deref() != Some(key) && enter(s, now, key)
}

/// A place of Moe that has a tab.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Place {
    Talk(String),
    /// A page of a project.
    Tool(Tool, String),
    /// The page of a pane, about this conversation.
    Pane(Pane, String),
    /// A View of a project, or all of its results.
    View(Option<ViewId>, String),
    /// The page of an issue of a project.
    Issue(i64, String),
    /// A file of a project, in the page it was pressed in.
    File(Shelf, String, String),
}

impl Place {
    /// The project it is of, when that is said in it.
    fn project(&self) -> Option<&String> {
        match self {
            Place::Talk(_) | Place::Pane(..) => None,
            Place::Tool(_, of) | Place::View(_, of) => Some(of),
            Place::Issue(_, of) | Place::File(_, _, of) => Some(of),
        }
    }
}

/// What a press of the row of this place does: it opens in the active tab.
pub(crate) fn open_here(s: &mut State, tx: &mut Tx, place: Place) {
    let now = tx.clock();
    match place {
        Place::Talk(id) => {
            s.send(now, Event::Open(id));
        }
        Place::Tool(tool, of) => go_to(s, tx, tool, &of),
        Place::Pane(pane, _) => crate::panel::show(s, pane),
        Place::View(Some(id), _) => crate::views::show(s, now, id),
        Place::View(None, _) => crate::views::results(s, now),
        Place::Issue(id, of) => {
            if s.model.board.as_ref() != Some(&of) {
                crate::board::open(s, now, of);
            }
            crate::board::go_to(s, id);
        }
        Place::File(shelf, path, _) => {
            if s.files.shelf != Some(shelf) {
                crate::files::open(s, now, shelf);
            }
            crate::files::read(s, now, path);
        }
    }
}

/// Asks where this place opens, at this point.
pub(crate) fn ask(s: &mut State, place: Place, at: (f32, f32), part: String) {
    (s.place, s.peek, s.from_keys) = (Some((place, at, part)), None, false);
    s.surface = Some(Surface::Place);
}

/// Opens this place in a new tab at the right of the active one, and goes to it. Where there are no tabs it is opened as with a simple press.
pub(crate) fn open_place(s: &mut State, tx: &mut Tx, place: Place) {
    let at = s.model.columns.at + 1;
    open_place_at(s, tx, place, at);
}

fn open_place_at(s: &mut State, tx: &mut Tx, place: Place, at: usize) {
    let now = tx.clock();
    if s.asks {
        // It is the new one already.
        return in_new(s, tx, |s, tx| {
            if let Place::Pane(_, id) = &place {
                s.send(now, Event::About(id.clone()));
            }
            s.model.looks_at(place.project());
            open_here(s, tx, place);
        });
    }
    let place = match place {
        Place::Talk(id) => return open_at(s, tx, id, at),
        // What waits for the person is over the whole window.
        Place::Tool(Tool::Inbox, of) => return go_to(s, tx, Tool::Inbox, &of),
        Place::Tool(Tool::Pane(pane), of) => {
            // Of a project with no orchestrator it is about the conversation that is open.
            let open = || {
                let open = s.model.open.clone()?;
                (crate::tabs::project_of_talk(s, &open).as_ref() == Some(&of)).then_some(open)
            };
            let talk = crate::project::orchestrator(s, &of).map(|i| i.session_id.clone());
            match talk.or_else(open) {
                Some(id) => Place::Pane(pane, id),
                None => return go_to(s, tx, Tool::Pane(pane), &of),
            }
        }
        other => other,
    };
    uncover(s, now);
    s.model.is_under(crate::tabs::is_page(s));
    let alone = has_nothing(s);
    if !alone && !s.model.may_add() {
        return full(s, now, Some(place));
    }
    let about = match &place {
        Place::Pane(_, id) => Some(id.clone()),
        _ => None,
    };
    if !alone {
        s.send(now, Event::PageAt(at, about.clone()));
    } else if let Some(id) = about {
        s.send(now, Event::Open(id));
    }
    s.model.looks_at(place.project());
    open_here(s, tx, place);
    crate::view::composer::focus_box(s, tx);
}

/// Nothing is open that something could be beside.
fn has_nothing(s: &State) -> bool {
    s.model.open.is_none() && s.model.columns.all.is_empty() && !crate::tabs::is_page(s)
}

/// There is no room for one more: asks whether the oldest one that waits for nobody closes for it. Nothing closes by itself.
fn full(s: &mut State, now: f64, place: Option<Place>) {
    let all = s.model.columns.all.iter();
    let idle = all.filter(|c| c.no != s.model.columns.now);
    let idle = idle.filter(|c| !crate::view::waits_in(s, &c.key));
    let Some(key) = idle.min_by_key(|c| c.no).map(|c| c.key.clone()) else {
        let why = s.i18n.t("act-columns-full");
        s.send(now, Event::Failed("write-column", why));
        return;
    };
    s.full = Some((key, place));
    s.surface = Some(Surface::TabsFull);
}

/// The person closes that one for it.
pub(crate) fn make_room(s: &mut State, tx: &mut Tx) {
    s.surface = None;
    let Some((key, place)) = s.full.take() else {
        return;
    };
    shut(s, tx.clock(), key);
    match place {
        Some(place) => open_place(s, tx, place),
        None => ask_new(s, tx),
    }
}

/// Opens this conversation in a tab beside the active one, and gives it the keyboard.
pub(crate) fn beside(s: &mut State, tx: &mut Tx, id: String) {
    open_place(s, tx, Place::Talk(id));
}

/// The same beside the one of `onto`, at its right or at its left.
pub(crate) fn put(s: &mut State, tx: &mut Tx, id: String, onto: &str, right: bool) {
    let at = s.model.columns.place(onto).unwrap_or(0);
    open_at(s, tx, id, if right { at + 1 } else { at });
}

/// What is over the whole window gives the tabs their place back, to open one beside them.
pub(crate) fn uncover(s: &mut State, now: f64) {
    if !crate::panel::covers_all(s) {
        return;
    }
    (s.inbox, s.home, s.list) = (false, false, false);
    s.board.settings = None;
    crate::settings::form::close(s);
    s.model.land();
    if s.model.create.shown && !s.model.back.is_empty() {
        s.send(now, Event::Back);
    }
}

fn open_at(s: &mut State, tx: &mut Tx, id: String, at: usize) {
    let now = tx.clock();
    uncover(s, now);
    s.model.is_under(crate::tabs::is_page(s));
    if has_nothing(s) {
        s.send(now, Event::Open(id));
    } else if s.model.may_add() || s.model.columns.has(&id) {
        s.send(now, Event::PutAt(id, at));
    } else {
        return full(s, now, Some(Place::Talk(id)));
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

/// A new tab that asks what to open in it. With nothing open, or on a phone, the search asks.
pub(crate) fn ask_new(s: &mut State, tx: &mut Tx) {
    let now = tx.clock();
    uncover(s, now);
    s.model.is_under(crate::tabs::is_page(s));
    let alone = has_nothing(s);
    if !alone && !s.asks {
        if !s.model.may_add() {
            return full(s, now, None);
        }
        s.send(now, Event::PageAt(s.model.columns.at + 1, None));
        s.asks = true;
    }
    s.query.replace_text("");
    s.send(now, Event::Find(String::new()));
    (s.pointed, s.only_sessions) = (None, false);
    if alone {
        s.surface = Some(Surface::Search);
    } else {
        crate::tabs::focus_when_shown(s, tx, crate::view::NEW_TAB, true);
    }
}

/// Opens something in the tab that asked. When that went to where it already is, in another one, this has nothing to say and goes.
pub(crate) fn in_new(s: &mut State, tx: &mut Tx, opens: impl FnOnce(&mut State, &mut Tx)) {
    let no = s.model.columns.now;
    opens(s, tx);
    // The field goes, and the keyboard would fall in the tab beside, which is the person going there.
    tx.blur();
    crate::view::composer::focus_box(s, tx);
    if s.model.columns.now == no {
        return;
    }
    let all = s.model.columns.all.iter();
    let left = all.filter(|c| c.no == no).map(|c| c.key.clone()).next();
    if let Some(key) = left.filter(|_| s.tabs.desk(no).is_some_and(|d| d.asks)) {
        s.send(tx.clock(), Event::CloseColumn(key));
    }
}

/// What was in the last one that was closed comes back, where it was.
pub(crate) fn open_closed(s: &mut State, tx: &mut Tx) {
    while let Some((place, at)) = s.closed.pop() {
        // What is gone meanwhile has nothing to come back to.
        let there = match &place {
            Place::Talk(id) | Place::Pane(_, id) => {
                s.model.session(id).is_some_and(|i| !archived(i))
            }
            Place::Issue(id, _) => s.model.card_of(*id).is_some(),
            _ => true,
        };
        if there {
            return open_place_at(s, tx, place, at);
        }
    }
}

/// How many of the closed ones are remembered.
const CLOSED: usize = 10;

/// The person closes this one.
pub(crate) fn shut(s: &mut State, now: f64, key: String) {
    let at = s.model.columns.place(&key);
    if let Some(was) = crate::tabs::place(s, &key).zip(at) {
        s.closed.push(was);
        let more = s.closed.len().saturating_sub(CLOSED);
        s.closed.drain(..more);
    }
    s.send(now, Event::CloseColumn(key));
}

pub(crate) fn close(s: &mut State, tx: &mut Tx) {
    if let Some(key) = s.model.tab_key().map(String::from) {
        shut(s, tx.clock(), key);
        crate::view::composer::focus_box(s, tx);
    }
}

/// How many times the page of a tab that is not the active one was drawn since the app opened, for what tells that a still window draws none.
pub fn pages_drawn(s: &State) -> u64 {
    s.tabs.draws
}

/// How many wait for a wider window.
pub(crate) fn hidden(s: &State) -> usize {
    let all = &s.model.columns;
    all.all.len() - all.shown(s.columns_fit.get()).len()
}
