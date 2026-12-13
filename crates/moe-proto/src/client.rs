//! The client half of the protocol (ADR 0049, phase 1.3 and 1.6; card #355): the [`Client`] trait and the mirrors a UI
//! reads instead of the host's state, [`BoardMirror`] and [`SessionMirror`]. Plain data, no I/O and no GPUI, so it
//! builds for wasm32; `moe-host` (`hub`) implements the in-process transport and `moe-ui` reads the mirrors.

use std::collections::HashMap;
use std::sync::Arc;

use crate::{BoardSnapshotReply, CardView, Command, Envelope, Event, Lane, RequestId, TranscriptPage};

/// Sends commands and receives events. Replies come back as `Event::Reply`/`Event::Error` with
/// the id `send` returned.
pub trait Client {
    /// Queues `cmd` and returns its id.
    fn send(&mut self, cmd: Command) -> RequestId;
    /// Everything that arrived since the last call, oldest first.
    fn poll(&mut self) -> Vec<Envelope>;
}

/// The board as a client sees it: every card, kept current by events. Reading it costs nothing
/// per frame; it changes only when [`BoardMirror::apply`] gets an envelope.
#[derive(Default)]
pub struct BoardMirror {
    cards: Vec<CardView>,
    by_project: HashMap<String, Arc<Vec<CardView>>>,
    dirty: bool,
    /// The id of the `BoardSnapshot` in flight, if any.
    fetching: Option<RequestId>,
    loaded: bool,
}

impl BoardMirror {
    /// True until the first snapshot arrives and after a `Resync`.
    pub fn needs_fetch(&self) -> bool {
        !self.loaded && self.fetching.is_none()
    }

    pub fn fetch_sent(&mut self, id: RequestId) {
        self.fetching = Some(id);
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// Folds one envelope in. Returns true when the cards changed.
    pub fn apply(&mut self, env: Envelope) -> bool {
        match env.event {
            Event::Reply { id, reply } if self.fetching == Some(id) => {
                self.fetching = None;
                match reply.into_response::<BoardSnapshotReply>() {
                    Ok(snapshot) => {
                        self.cards = snapshot.cards;
                        self.loaded = true;
                        self.dirty = true;
                        true
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "board snapshot did not decode");
                        false
                    }
                }
            }
            Event::Error { id: Some(id), error } if self.fetching == Some(id) => {
                self.fetching = None;
                tracing::error!(message = %error.message, "board snapshot refused");
                false
            }
            Event::CardChanged { card } => {
                match self.cards.iter_mut().find(|c| c.id == card.id) {
                    Some(slot) => *slot = card,
                    None => self.cards.push(card),
                }
                self.cards.sort_by_key(|c| (std::cmp::Reverse(c.urgent), c.created_at, c.id));
                self.dirty = true;
                true
            }
            Event::Resync { .. } => {
                self.loaded = false;
                false
            }
            _ => false,
        }
    }

    /// Shows `lane` for the card now, before the Host has answered (card #510: a drag does not wait). Returns the lane it had, or `None` when the
    /// mirror does not hold the card or it already shows `lane`. The Host's `CardChanged` that follows replaces it.
    pub fn show_lane(&mut self, id: i64, lane: Lane) -> Option<Lane> {
        let card = self.cards.iter_mut().find(|c| c.id == id)?;
        if card.lane == lane {
            return None;
        }
        let before = std::mem::replace(&mut card.lane, lane);
        self.dirty = true;
        Some(before)
    }

    /// Takes an optimistic lane back (the Host refused the move): only when the card still shows the lane that was guessed, so an event
    /// from the Host that already corrected it is left alone.
    pub fn undo_lane(&mut self, id: i64, guessed: Lane, before: Lane) {
        if let Some(card) = self.cards.iter_mut().find(|c| c.id == id && c.lane == guessed) {
            card.lane = before;
            self.dirty = true;
        }
    }

    /// The project's cards in the board's order (urgent first, then oldest first).
    pub fn project(&mut self, key: &str) -> Arc<Vec<CardView>> {
        if self.dirty {
            self.by_project.clear();
            self.dirty = false;
        }
        self.by_project.entry(key.to_string()).or_insert_with(|| Arc::new(self.cards.iter().filter(|c| c.project == key).cloned().collect())).clone()
    }
}


/// One session as a client sees it: its facts and a window of its transcript. The window is the
/// newest page and whatever came after, plus older pages the view asked for; it never holds more
/// than was asked, so a long transcript is not copied whole.
pub struct MirrorSession {
    pub info: crate::SessionInfo,
    /// Index (in the host's transcript) of `items[0]`.
    pub base: usize,
    pub items: Vec<crate::Item>,
    /// How many items the host's transcript has, as far as events and pages told.
    pub total: usize,
    /// False until the host's answer for this session arrives (and again after a `Resync`).
    fetched: bool,
    /// The id of the `GetTranscriptPage` in flight, if any.
    page_in_flight: Option<RequestId>,
}

impl MirrorSession {
    /// True when older items exist on the host than the window holds.
    pub fn has_older(&self) -> bool {
        self.base > 0
    }
}

/// The sessions as a client sees them, kept current by events (ADR 0049, phase 1.6). The UI of a
/// client reads this instead of the host's transcripts, and never sees an ACP type: items are
/// `moe_core::Item`s, exactly what the store holds.
#[derive(Default)]
pub struct SessionMirror {
    sessions: HashMap<String, MirrorSession>,
    /// Page request ids to the session they were for.
    asked: HashMap<RequestId, String>,
}

/// The newest page a first fetch asks for.
pub const FIRST_PAGE: usize = 100;

impl SessionMirror {
    pub fn session(&self, key: &str) -> Option<&MirrorSession> {
        self.sessions.get(key)
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.sessions.keys().map(String::as_str)
    }

    /// The commands the mirror needs sent now: the newest page of each session it knows and has not
    /// fetched. Pass each command's id back to [`Self::sent`].
    pub fn wanted(&self, limit: usize) -> Vec<(String, Command)> {
        self.sessions
            .iter()
            .filter(|(_, s)| !s.fetched && s.page_in_flight.is_none())
            .map(|(k, _)| (k.clone(), Command::GetTranscriptPage { session_id: k.clone(), before: None, limit }))
            .collect()
    }

    /// Older items for a session whose view scrolled up: the page before the window.
    pub fn older(&self, key: &str, limit: usize) -> Option<Command> {
        let s = self.sessions.get(key).filter(|s| s.fetched && s.has_older() && s.page_in_flight.is_none())?;
        Some(Command::GetTranscriptPage { session_id: key.to_string(), before: Some(s.base), limit })
    }

    /// Records that `id` is the in-flight page request for `key`.
    pub fn sent(&mut self, key: &str, id: RequestId) {
        if let Some(s) = self.sessions.get_mut(key) {
            s.page_in_flight = Some(id);
            self.asked.insert(id, key.to_string());
        }
    }

    /// Folds one envelope in. Returns true when something a view shows changed.
    pub fn apply(&mut self, env: Envelope) -> bool {
        match env.event {
            Event::SessionUpserted { session } => {
                if let Some(s) = self.sessions.get_mut(&session.session_id) {
                    s.info = session;
                } else {
                    let key = session.session_id.clone();
                    self.sessions.insert(key, MirrorSession { info: session, base: 0, items: Vec::new(), total: 0, fetched: false, page_in_flight: None });
                }
                true
            }
            Event::StatusChanged { session_id, status } => match self.sessions.get_mut(&session_id) {
                Some(s) => {
                    s.info.status = status;
                    true
                }
                None => false,
            },
            Event::ItemAppended { session_id, index, item } => {
                let Some(s) = self.sessions.get_mut(&session_id) else { return false };
                s.total = s.total.max(index + 1);
                if !s.fetched {
                    // The page that is coming covers it.
                    return false;
                }
                let end = s.base + s.items.len();
                if index == end {
                    s.items.push(item);
                } else if index >= s.base && index < end {
                    // Seen already (the page was cut after it): same index, same item.
                    s.items[index - s.base] = item;
                } else if index > end {
                    // A gap: events were lost. Drop the window and fetch again.
                    s.items.clear();
                    s.base = 0;
                    s.fetched = false;
                    return true;
                } else {
                    return false;
                }
                true
            }
            Event::ItemUpdated { session_id, index, item } => {
                let Some(s) = self.sessions.get_mut(&session_id) else { return false };
                if s.fetched && index >= s.base && index < s.base + s.items.len() {
                    s.items[index - s.base] = item;
                    return true;
                }
                false
            }
            Event::Resync { .. } => {
                for s in self.sessions.values_mut() {
                    s.items.clear();
                    s.base = 0;
                    s.fetched = false;
                    s.page_in_flight = None;
                }
                self.asked.clear();
                false
            }
            Event::Reply { id, reply } => match self.asked.remove(&id) {
                Some(key) => match reply.into_response::<TranscriptPage>() {
                    Ok(page) => self.page(&key, page),
                    Err(e) => {
                        tracing::error!(%key, error = %e, "transcript page did not decode");
                        if let Some(s) = self.sessions.get_mut(&key) {
                            s.page_in_flight = None;
                        }
                        false
                    }
                },
                None => false,
            },
            Event::Error { id: Some(id), error } => {
                if let Some(key) = self.asked.remove(&id) {
                    tracing::error!(%key, message = %error.message, "transcript page refused");
                    if let Some(s) = self.sessions.get_mut(&key) {
                        s.page_in_flight = None;
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// A `GetTranscriptPage` answer.
    fn page(&mut self, key: &str, page: TranscriptPage) -> bool {
        let Some(s) = self.sessions.get_mut(key) else { return false };
        s.page_in_flight = None;
        let items: Vec<(usize, crate::Item)> = page.items.into_iter().map(|e| (e.index, e.item)).collect();
        s.total = page.total.max(items.last().map_or(0, |(i, _)| i + 1));
        let Some(first) = items.first().map(|(i, _)| *i) else {
            s.fetched = true;
            return true;
        };
        let last = items.last().map_or(first, |(i, _)| *i);
        let page: Vec<crate::Item> = items.into_iter().map(|(_, it)| it).collect();
        if s.fetched && !s.items.is_empty() && last + 1 == s.base {
            // The page before the window: prepend.
            let mut joined = page;
            joined.append(&mut s.items);
            s.items = joined;
            s.base = first;
        } else {
            s.items = page;
            s.base = first;
        }
        s.fetched = true;
        true
    }
}
