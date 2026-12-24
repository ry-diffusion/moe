//! What the window knows and how it changes: one state machine, `step(model, now, event) -> effects` (ADR 0135 item 3). Nothing here waits,
//! draws or sends; the effects are carried out by [`crate::app`].

use std::collections::HashMap;

use moe_proto::{
    Command, Envelope, Event as Wire, Item, Reply, RequestId, Response, SessionInfo, SessionStatus,
    SessionsReply, TranscriptPage,
};
use rune::machine::{Attempt, Effects, Seq};

use crate::load::{Load, LoadError};

/// A skeleton shows only when the answer takes longer than this, so a fast one does not flash (plan: a first value, to tune in use).
pub const SKELETON_AFTER: f64 = 0.12;
/// After this long without an answer the screen says what it waits for and offers to try again.
pub const SLOW_AFTER: f64 = 10.0;
/// The most a Host returns in one page.
pub const PAGE: usize = 200;

/// The only things this interface asks for. Both are reads: a write has no variant here, so this proof cannot send one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    Sessions,
    Conversation(String),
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
    pub open: Option<String>,
    pub filter: Filter,
    pub page: usize,
    seq: Seq,
    asked: HashMap<RequestId, (Read, Attempt)>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            sessions: Fetch::default(),
            conversations: HashMap::new(),
            open: None,
            filter: Filter::All,
            page: PAGE,
            seq: Seq::new(),
            asked: HashMap::new(),
        }
    }
}

#[derive(Debug)]
pub enum Event {
    /// The window's first turn.
    Start,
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
        [self.sessions.due(), open]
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
        }
        Effects::two(Effect::Ask { read, attempt }, Effect::Redraw)
    }

    fn answered(&mut self, id: RequestId, answer: Result<Reply, LoadError>) -> bool {
        let Some((read, attempt)) = self.asked.remove(&id) else {
            return false;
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
        };
        if !taken {
            tracing::debug!(%id, ?read, ?attempt, "late answer dropped");
        }
        taken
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
        let Some(c) = self
            .conversations
            .get_mut(&key)
            .and_then(|f| f.load.shown_mut())
        else {
            return Effects::none();
        };
        let end = c.base + c.items.len();
        if (c.base..end).contains(&index) {
            c.items[index - c.base] = item;
        } else if appended && index == end {
            c.items.push(item);
        } else if index > end {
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
            Wire::Reply { id, reply } => redraw(self.answered(id, Ok(reply))),
            Wire::Error {
                id: Some(id),
                error,
            } => redraw(self.answered(id, Err(LoadError::Refused(error.message)))),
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
            // The board, settings, terminals and streams have no screen here yet; an unknown event comes from a newer Host.
            _ => Effects::none(),
        }
    }
}

fn decode<T: Response>(reply: Reply) -> Result<T, LoadError> {
    reply
        .into_response()
        .map_err(|e| LoadError::Unreadable(e.message))
}

pub fn step(m: &mut Model, now: f64, event: Event) -> Effects<Effect> {
    match event {
        Event::Start => m.ask(now, Read::Sessions),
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
            if m.sessions.tick(now) | open {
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
