//! What the window knows and how it changes: one state machine, `step(model, now, event) -> effects` (ADR 0135 item 3). Nothing here waits,
//! draws or sends; the effects are carried out by [`crate::app`].

use std::collections::HashMap;
use std::sync::Arc;

use moe_proto::client::Link;
use moe_proto::{
    BoardSnapshotReply, Command, Envelope, ErrorCode, Event as Wire, Item, ProtoError, Reply,
    RequestId, Response, SessionInfo, SessionStatus, SessionsReply, TranscriptPage,
};
use rune::machine::{Attempt, Effects, Seq};

use crate::cards::Cards;
use crate::load::{Load, LoadError};

/// A skeleton shows only when the answer takes longer than this, so a fast one does not flash (plan: a first value, to tune in use).
pub const SKELETON_AFTER: f64 = 0.12;
/// After this long without an answer the screen says what it waits for and offers to try again.
pub const SLOW_AFTER: f64 = 10.0;
/// How long a Host that was asked to open is waited for before the button can be pressed again.
pub const OPEN_AGAIN_AFTER: f64 = 20.0;
/// The most a Host returns in one page.
pub const PAGE: usize = 200;

/// The only things this interface asks for. All are reads: a write has no variant here, so this proof cannot send one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    Sessions,
    Conversation(String),
    /// Every card, for the codes in the words. Without them the words stay plain: no wait and no failure of theirs is shown.
    Cards,
}

impl Read {
    pub fn command(&self, page: usize) -> Command {
        match self {
            Read::Sessions => Command::ListSessions {
                all: Some(true),
                status: None,
                project: None,
                session_id: None,
            },
            Read::Conversation(key) => Command::GetTranscriptPage {
                session_id: key.clone(),
                before: None,
                limit: page,
            },
            Read::Cards => Command::BoardSnapshot {
                project: None,
                card: None,
                lanes: vec![],
                all: Some(true),
            },
        }
    }
}

/// How long the person has waited for a request, in the three steps the screen tells apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Patience {
    #[default]
    Quiet,
    Waiting,
    Slow,
}

/// A [`Load`] and how long its current attempt has been out.
#[derive(Debug, Default)]
pub struct Fetch<T> {
    pub load: Load<T>,
    pub patience: Patience,
    since: f64,
}

impl<T> Fetch<T> {
    fn begin(&mut self, attempt: Attempt, now: f64, patience: Patience) {
        self.load.begin(attempt);
        self.since = now;
        self.patience = patience;
    }

    /// Moves the patience on; true when the screen changes.
    fn tick(&mut self, now: f64) -> bool {
        if self.load.waiting_for().is_none() {
            return false;
        }
        let waited = now - self.since;
        let next = if waited >= SLOW_AFTER {
            Patience::Slow
        } else if waited >= SKELETON_AFTER {
            Patience::Waiting
        } else {
            self.patience
        };
        std::mem::replace(&mut self.patience, next) != next
    }

    fn due(&self) -> Option<f64> {
        self.load.waiting_for()?;
        match self.patience {
            Patience::Quiet => Some(self.since + SKELETON_AFTER),
            Patience::Waiting => Some(self.since + SLOW_AFTER),
            Patience::Slow => None,
        }
    }
}

/// The newest part of a transcript.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conversation {
    /// The index of `items[0]` in the Host's transcript.
    pub base: usize,
    pub items: Vec<Item>,
}

/// What of the list is shown. A view choice: nothing is sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Running,
    Idle,
}

impl Filter {
    pub const ALL: [Filter; 3] = [Filter::All, Filter::Running, Filter::Idle];

    pub fn keeps(self, s: &SessionInfo) -> bool {
        match self {
            Filter::All => true,
            Filter::Running => s.status == SessionStatus::Running,
            Filter::Idle => s.status == SessionStatus::Idle,
        }
    }
}

#[derive(Debug)]
pub struct Model {
    pub sessions: Fetch<Vec<SessionInfo>>,
    /// Every conversation opened since the window appeared: going back to one shows it at once and refreshes over it.
    pub conversations: HashMap<String, Fetch<Conversation>>,
    pub cards: Load<Cards>,
    /// Moves on when [`Model::cards`] changes, and never back: what was drawn from them is kept under it.
    pub cards_rev: u64,
    pub open: Option<String>,
    pub filter: Filter,
    pub page: usize,
    /// Which of the window's connections is in use.
    pub connection: usize,
    /// Where that connection is. `None` for a client that has no link to lose (made-up data, a Host in the same process).
    pub link: Option<Link>,
    /// When the person asked to open the Host, until it answers or [`OPEN_AGAIN_AFTER`] passes.
    pub opening: Option<f64>,
    seq: Seq,
    asked: HashMap<RequestId, (Read, Attempt)>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            sessions: Fetch::default(),
            conversations: HashMap::new(),
            cards: Load::default(),
            cards_rev: 0,
            open: None,
            filter: Filter::All,
            page: PAGE,
            connection: 0,
            link: None,
            opening: None,
            seq: Seq::new(),
            asked: HashMap::new(),
        }
    }
}

#[derive(Debug)]
pub enum Event {
    /// Use this connection: the window's first turn, another one picked, or the same one again after it was refused.
    Connect(usize),
    /// Where the connection is now. Sent every turn, after what arrived in it, so a link that broke and came back between two turns is not missed.
    Link(Link),
    /// Start the Host of this connection, which is not running.
    OpenHost,
    Open(String),
    /// Ask again: the retry button, or the reload button.
    Again(Read),
    /// The request for `attempt` left with this id.
    Sent {
        id: RequestId,
        read: Read,
        attempt: Attempt,
    },
    Arrived(Envelope),
    /// Time passed.
    Tick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Close the client in use and make the one of this connection.
    Connect(usize),
    OpenHost,
    Ask {
        read: Read,
        attempt: Attempt,
    },
    /// What is on screen changed.
    Redraw,
}

impl Model {
    pub fn conversation(&self) -> Option<(&str, &Fetch<Conversation>)> {
        let key = self.open.as_deref()?;
        Some((key, self.conversations.get(key)?))
    }

    /// The sessions the filter keeps, as indices into the list.
    pub fn visible(&self) -> Vec<usize> {
        let list = self
            .sessions
            .load
            .shown()
            .map(Vec::as_slice)
            .unwrap_or_default();
        list.iter()
            .enumerate()
            .filter(|(_, s)| self.filter.keeps(s))
            .map(|(i, _)| i)
            .collect()
    }

    /// When the screen has to look at the clock again. `None` when nothing is awaited, so a still window asks for no frame.
    pub fn due(&self) -> Option<f64> {
        let open = self.conversation().and_then(|(_, f)| f.due());
        let opening = self.opening.map(|since| since + OPEN_AGAIN_AFTER);
        [self.sessions.due(), open, opening]
            .into_iter()
            .flatten()
            .min_by(f64::total_cmp)
    }

    fn ask(&mut self, now: f64, read: Read) -> Effects<Effect> {
        let attempt = self.seq.next();
        match &read {
            // The list is the window's own structure: its skeleton is there from the first frame.
            Read::Sessions => self.sessions.begin(attempt, now, Patience::Waiting),
            Read::Conversation(key) => self.conversations.entry(key.clone()).or_default().begin(
                attempt,
                now,
                Patience::Quiet,
            ),
            Read::Cards => self.cards.begin(attempt),
        }
        Effects::two(Effect::Ask { read, attempt }, Effect::Redraw)
    }

    /// Another connection, or the same one from the start. Nothing read from the old one stays: it may be another Host, and the ids of its
    /// requests start again from 1. The attempts go on counting, so no answer to an old one can fit.
    fn connect(&mut self, now: f64, to: usize) -> Effects<Effect> {
        self.connection = to;
        self.link = None;
        self.opening = None;
        self.open = None;
        self.sessions = Fetch::default();
        self.conversations.clear();
        self.cards = Load::default();
        self.cards_rev += 1;
        self.asked.clear();
        let mut effects = Effects::one(Effect::Connect(to));
        effects.extend(self.ask(now, Read::Sessions));
        effects
    }

    fn linked(&mut self, now: f64, link: Link) -> Effects<Effect> {
        let up = matches!(link, Link::Connected { .. });
        let mut effects = Effects::none();
        if self.link.as_ref() != Some(&link) {
            tracing::info!(?link, "the connection changed");
            self.link = Some(link);
            effects.push(Effect::Redraw);
        }
        if !up {
            return effects;
        }
        self.opening = None;
        // Only reads are asked again by themselves (ADR 0138 item 6).
        if self.sessions.load.is_offline() {
            effects.extend(self.ask(now, Read::Sessions));
        } else if self.cards.is_offline() {
            effects.extend(self.ask(now, Read::Cards));
        }
        if let Some((key, fetch)) = self.conversation()
            && fetch.load.is_offline()
        {
            let read = Read::Conversation(key.to_string());
            effects.extend(self.ask(now, read));
        }
        effects
    }

    fn answered(
        &mut self,
        now: f64,
        id: RequestId,
        answer: Result<Reply, LoadError>,
    ) -> Effects<Effect> {
        let Some((read, attempt)) = self.asked.remove(&id) else {
            return Effects::none();
        };
        let taken = match &read {
            Read::Sessions => {
                let list = answer.and_then(decode::<SessionsReply>).map(|r| r.sessions);
                self.sessions.load.finish(attempt, list)
            }
            Read::Conversation(key) => {
                let page = answer
                    .and_then(decode::<TranscriptPage>)
                    .map(|p| Conversation {
                        base: p.items.first().map_or(0, |i| i.index),
                        items: p.items.into_iter().map(|i| i.item).collect(),
                    });
                self.conversations
                    .get_mut(key)
                    .is_some_and(|f| f.load.finish(attempt, page))
            }
            Read::Cards => {
                let cards = answer
                    .and_then(decode::<BoardSnapshotReply>)
                    .map(|r| Arc::new(r.cards.into_iter().map(|c| (c.id, c.into())).collect()));
                if let Err(error) = &cards {
                    tracing::info!(?error, "no cards: their codes stay plain words");
                }
                self.cards_rev += 1;
                self.cards.finish(attempt, cards)
            }
        };
        if !taken {
            tracing::debug!(%id, ?read, ?attempt, "late answer dropped");
            return Effects::none();
        }
        let mut effects = Effects::one(Effect::Redraw);
        // The cards come after the list, the first thing a person waits for, and again whenever it is read again.
        if read == Read::Sessions && matches!(self.sessions.load, Load::Ready(_)) {
            effects.extend(self.ask(now, Read::Cards));
        }
        effects
    }

    /// An item at `index`: it goes in when it fits the window; a gap means events were lost, and the page is asked again.
    fn item(
        &mut self,
        now: f64,
        key: String,
        index: usize,
        item: Item,
        appended: bool,
    ) -> Effects<Effect> {
        let Some(load) = self.conversations.get_mut(&key).map(|f| &mut f.load) else {
            return Effects::none();
        };
        let waiting = load.waiting_for().is_some();
        let Some(c) = load.shown_mut() else {
            return Effects::none();
        };
        let (base, end) = (c.base, c.base + c.items.len());
        if (base..end).contains(&index) {
            c.items[index - base] = item;
        } else if appended && index == end {
            c.items.push(item);
        } else if index > end && !waiting {
            // While a page is on its way nothing is asked: it was cut after this item, and asking again would drop it, forever in a busy session.
            tracing::info!(%key, index, end, "items were lost; asking for the page again");
            return self.ask(now, Read::Conversation(key));
        } else {
            return Effects::none();
        }
        Effects::one(Effect::Redraw)
    }

    fn arrived(&mut self, now: f64, env: Envelope) -> Effects<Effect> {
        let redraw = |changed: bool| {
            if changed {
                Effects::one(Effect::Redraw)
            } else {
                Effects::none()
            }
        };
        match env.event {
            Wire::Reply { id, reply } => self.answered(now, id, Ok(reply)),
            Wire::Error {
                id: Some(id),
                error,
            } => {
                let error = refused(env.seq, error);
                self.answered(now, id, Err(error))
            }
            Wire::SessionUpserted { session } => {
                redraw(self.sessions.load.shown_mut().is_some_and(|list| {
                    match list.iter_mut().find(|s| s.session_id == session.session_id) {
                        Some(old) if *old == session => return false,
                        Some(old) => *old = session,
                        None => list.push(session),
                    }
                    true
                }))
            }
            Wire::StatusChanged { session_id, status } => redraw(
                self.sessions
                    .load
                    .shown_mut()
                    .and_then(|list| list.iter_mut().find(|s| s.session_id == session_id))
                    .is_some_and(|s| std::mem::replace(&mut s.status, status) != status),
            ),
            Wire::ItemAppended {
                session_id,
                index,
                item,
            } => self.item(now, session_id, index, item, true),
            Wire::ItemUpdated {
                session_id,
                index,
                item,
            } => self.item(now, session_id, index, item, false),
            Wire::TranscriptReset { session_id, .. }
                if self.conversations.contains_key(&session_id) =>
            {
                self.ask(now, Read::Conversation(session_id))
            }
            Wire::CardChanged { card } => {
                let (id, card) = (card.id, card.into());
                let new = self
                    .cards
                    .shown_mut()
                    .filter(|cards| cards.get(&id) != Some(&card));
                let changed = new.is_some();
                if let Some(cards) = new {
                    Arc::make_mut(cards).insert(id, card);
                    self.cards_rev += 1;
                }
                redraw(changed)
            }
            Wire::Resync { .. } => {
                // Events were lost for good. Conversations that are not on screen are forgotten; opening one asks for it again.
                let open = self.open.clone();
                self.conversations.retain(|k, _| Some(k) == open.as_ref());
                let mut effects = self.ask(now, Read::Sessions);
                if let Some(key) = open {
                    effects.extend(self.ask(now, Read::Conversation(key)));
                }
                effects
            }
            // The board's version, settings, terminals and streams have no screen here yet; an unknown event comes from a newer Host.
            _ => Effects::none(),
        }
    }
}

/// A client that could not carry a request answers it itself, with `not_available` and no place in the Host's sequence (ADR 0087 item 2).
fn refused(seq: u64, error: ProtoError) -> LoadError {
    if seq == 0 && error.code == ErrorCode::NotAvailable {
        LoadError::Offline
    } else {
        LoadError::Refused(error.message)
    }
}

fn decode<T: Response>(reply: Reply) -> Result<T, LoadError> {
    reply
        .into_response()
        .map_err(|e| LoadError::Unreadable(e.message))
}

pub fn step(m: &mut Model, now: f64, event: Event) -> Effects<Effect> {
    match event {
        Event::Connect(to) => {
            let refused = matches!(m.link, Some(Link::Refused(_)));
            if to == m.connection && !m.sessions.load.is_idle() && !refused {
                return Effects::none();
            }
            m.connect(now, to)
        }
        Event::Link(link) => m.linked(now, link),
        Event::OpenHost => {
            if m.opening.is_some() || m.link != Some(Link::Absent) {
                return Effects::none();
            }
            m.opening = Some(now);
            Effects::two(Effect::OpenHost, Effect::Redraw)
        }
        Event::Open(key) => {
            if m.open.as_deref() == Some(key.as_str()) {
                return Effects::none();
            }
            m.open = Some(key.clone());
            m.ask(now, Read::Conversation(key))
        }
        Event::Again(read) => m.ask(now, read),
        Event::Sent { id, read, attempt } => {
            m.asked.insert(id, (read, attempt));
            Effects::none()
        }
        Event::Arrived(env) => m.arrived(now, env),
        Event::Tick => {
            let open = m
                .open
                .clone()
                .and_then(|k| m.conversations.get_mut(&k))
                .is_some_and(|f| f.tick(now));
            let gave_up = m
                .opening
                .is_some_and(|since| now >= since + OPEN_AGAIN_AFTER);
            if gave_up {
                m.opening = None;
            }
            if m.sessions.tick(now) | open | gave_up {
                Effects::one(Effect::Redraw)
            } else {
                Effects::none()
            }
        }
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
