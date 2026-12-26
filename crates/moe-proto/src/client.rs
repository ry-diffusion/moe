//! The client half of the protocol (ADR 0049, phase 1.3 and 1.6; card #355): the [`Client`] trait and the mirrors a UI
//! reads instead of the host's state, [`BoardMirror`] and [`SessionMirror`]. Plain data, no I/O and no GPUI, so it
//! builds for wasm32; `moe-host` (`hub`) implements the in-process transport and `moe-ui` reads the mirrors.

use std::collections::HashMap;
use std::sync::Arc;

use crate::wire::StreamFrame;

use crate::{BoardSnapshotReply, CardView, Command, Envelope, Event, Lane, RequestId, TranscriptPage};

/// Sends commands and receives events. Replies come back as `Event::Reply`/`Event::Error` with
/// the id `send` returned.
pub trait Client {
    /// Queues `cmd` and returns its id.
    fn send(&mut self, cmd: Command) -> RequestId;
    /// Everything that arrived since the last call, oldest first.
    fn poll(&mut self) -> Vec<Envelope>;
    /// The stream frames that arrived since the last call (ADR 0078). A client that carries no streams has none.
    fn frames(&mut self) -> Vec<StreamFrame> {
        Vec::new()
    }
    /// Sends a frame of a stream this client opened.
    fn send_frame(&mut self, frame: StreamFrame) {
        let _ = frame;
    }
    /// The scope the daemon said this device has (`read` or `control`), once known. A hint for what the UI enables; `None` before the
    /// welcome, from an older daemon, and for an in-process client (which is the host's own user).
    fn scope(&self) -> Option<String> {
        None
    }
    /// Where the connection is, for a client that has one to lose. `None` for an in-process client, which is always there.
    fn link(&self) -> Option<Link> {
        None
    }
}

/// Why a connection ended for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The daemon refused the token (401 or 403): unknown, revoked or expired. Pair again and enter the new one.
    Token,
    /// No protocol version in common (the daemon's message says which it serves).
    Protocol(String),
    /// Anything else that retrying cannot fix (a path that is not a Moe daemon, a bad address).
    Other(String),
}

/// Where the connection is, for the connection screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    Connected { head_seq: u64 },
    /// The link broke (or the first try failed) and the client is trying again: attempt number and the last reason.
    Reconnecting { attempt: u32, reason: String },
    /// No Moe runs on this computer to connect to (ADR 0139). The client goes on trying, so it connects by itself when one starts.
    Absent,
    Refused(Refusal),
    /// The client was dropped.
    Stopped,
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

    /// Every card the mirror holds, in the board's order (card #604: a remote screen counts them by lane).
    pub fn cards(&self) -> &[CardView] {
        &self.cards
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
    /// The host refused the newest-page fetch (a transcript it cannot find). Not asked again until something about the session changes
    /// (an upsert, a `Resync`): a refusal that is retried at once is a loop between the client and the host (card #639).
    refused: bool,
    /// A view reads this session's items, so its newest page is fetched; the others stay as facts only (a host with hundreds of
    /// sessions must not pull a page of each at start).
    interested: bool,
    /// Changes whenever the window does (an item, a page, a reset), so a view can cache what it derives from the window.
    rev: u64,
}

impl MirrorSession {
    /// The window as a view reads it (absolute indices, as the host's transcript has them).
    pub fn window(&self) -> ItemWindow<'_> {
        ItemWindow { base: self.base, total: self.total.max(self.base + self.items.len()), src: Src::Slice(&self.items) }
    }

    /// See the field: changes with every change of the window.
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// True once the host's answer for this session has arrived (and not since a `Resync`).
    pub fn is_fetched(&self) -> bool {
        self.fetched
    }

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
    /// The id of the `ListSessions` in flight, if any (card #604).
    listing: Option<RequestId>,
    /// True once a `ListSessions` answer was folded in (and false again after a `Resync`).
    listed: bool,
}

fn next_rev() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The page an older fetch asks for (a view that scrolled to the top of the window).
pub const OLDER_PAGE: usize = 100;

/// The newest page a first fetch asks for.
pub const FIRST_PAGE: usize = 100;

impl SessionMirror {
    /// A client that joins a running host (a WebSocket connection, card #604) is told only what changes after it joined, so it asks for
    /// the sessions that exist once: true until that answer arrives, and again after a `Resync`. The in-process client does not need it.
    pub fn needs_list(&self) -> bool {
        !self.listed && self.listing.is_none()
    }

    /// Records that `id` is the in-flight `ListSessions { all: Some(true), .. }` the mirror asked for.
    pub fn list_sent(&mut self, id: RequestId) {
        self.listing = Some(id);
    }

    /// The command [`Self::needs_list`] asks for.
    pub fn list_command() -> Command {
        Command::ListSessions { all: Some(true), status: None, project: None, session_id: None }
    }

    pub fn session(&self, key: &str) -> Option<&MirrorSession> {
        self.sessions.get(key)
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.sessions.keys().map(String::as_str)
    }

    /// The commands the mirror needs sent now: the newest page of each wanted session it has not
    /// fetched. Pass each command's id back to [`Self::sent`].
    pub fn wanted(&self, limit: usize) -> Vec<(String, Command)> {
        self.sessions
            .iter()
            .filter(|(_, s)| s.interested && !s.fetched && !s.refused && s.page_in_flight.is_none())
            .map(|(k, _)| (k.clone(), Command::GetTranscriptPage { session_id: k.clone(), before: None, limit }))
            .collect()
    }

    /// A view wants the items of `key`: its newest page is fetched on the next [`Self::wanted`].
    pub fn want(&mut self, key: &str) {
        if let Some(s) = self.sessions.get_mut(key) {
            s.interested = true;
        }
    }

    /// Every session the mirror knows is wanted (a client that shows them all, and the tests).
    pub fn want_all(&mut self) {
        for s in self.sessions.values_mut() {
            s.interested = true;
        }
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

    /// Folds one envelope in. Returns true when something a view shows changed (and bumps the revision of the session it touched).
    pub fn apply(&mut self, env: Envelope) -> bool {
        let touched: Option<String> = match &env.event {
            Event::SessionUpserted { session } => Some(session.session_id.clone()),
            Event::StatusChanged { session_id, .. } | Event::TranscriptReset { session_id, .. } | Event::ItemAppended { session_id, .. } | Event::ItemUpdated { session_id, .. } => Some(session_id.clone()),
            Event::Reply { id, .. } => self.asked.get(id).cloned(),
            _ => None,
        };
        let resync = matches!(env.event, Event::Resync { .. });
        let changed = self.apply_event(env);
        if resync {
            for s in self.sessions.values_mut() {
                s.rev = next_rev();
            }
        } else if let Some(s) = touched.and_then(|k| self.sessions.get_mut(&k)) {
            s.rev = next_rev();
        }
        changed
    }

    fn apply_event(&mut self, env: Envelope) -> bool {
        match env.event {
            Event::SessionUpserted { session } => {
                self.upsert(session);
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
            Event::TranscriptReset { session_id, total } => {
                // Card #721: the transcript shrank or was replaced. This session only: drop the window and what was asked for it (a page
                // in flight describes the old transcript and is ignored when it lands), then ask for the newest page again.
                let Some(s) = self.sessions.get_mut(&session_id) else { return false };
                s.items.clear();
                s.base = 0;
                s.total = total;
                s.fetched = false;
                s.refused = false;
                s.page_in_flight = None;
                self.asked.retain(|_, k| *k != session_id);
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
                self.listed = false;
                self.listing = None;
                for s in self.sessions.values_mut() {
                    s.items.clear();
                    s.base = 0;
                    s.fetched = false;
                    s.refused = false;
                    s.page_in_flight = None;
                }
                self.asked.clear();
                false
            }
            Event::Reply { id, reply } if self.listing == Some(id) => {
                self.listing = None;
                match reply.into_response::<crate::SessionsReply>() {
                    Ok(list) => {
                        for info in list.sessions {
                            self.upsert(info);
                        }
                        self.listed = true;
                        true
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "session list did not decode");
                        false
                    }
                }
            }
            Event::Error { id: Some(id), error } if self.listing == Some(id) => {
                self.listing = None;
                tracing::error!(message = %error.message, "session list refused");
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
                        s.refused = true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn upsert(&mut self, session: crate::SessionInfo) {
        if let Some(s) = self.sessions.get_mut(&session.session_id) {
            s.info = session;
            s.refused = false;
        } else {
            let key = session.session_id.clone();
            self.sessions.insert(key, MirrorSession { info: session, base: 0, items: Vec::new(), total: 0, fetched: false, page_in_flight: None, refused: false, interested: false, rev: next_rev() });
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

/// Where a window's items live.
#[derive(Clone, Copy)]
enum Src<'a> {
    Items(&'a moe_core::Items),
    Slice(&'a [crate::Item]),
}

/// Items by ABSOLUTE index (the index the host's transcript has), over either a whole transcript or the mirror's window of it. A view
/// that reads this works the same on both: `len` is the total, `base` is the first index held, and a read outside the window is `None`
/// (or empty), never a panic. Cheap to copy; borrows the items.
#[derive(Clone, Copy)]
pub struct ItemWindow<'a> {
    base: usize,
    total: usize,
    src: Src<'a>,
}

/// A walk over a window, oldest first, back to front too.
pub type WindowIter<'a> = Box<dyn DoubleEndedIterator<Item = &'a crate::Item> + 'a>;

impl<'a> ItemWindow<'a> {
    /// A whole transcript: the window starts at 0 and holds everything.
    pub fn whole(items: &'a moe_core::Items) -> Self {
        Self { base: 0, total: items.len(), src: Src::Items(items) }
    }

    /// The part of a transcript that starts at `base` and goes to its end.
    pub fn tail(base: usize, items: &'a [crate::Item]) -> Self {
        Self { base, total: base + items.len(), src: Src::Slice(items) }
    }

    /// How many items the transcript has (not how many the window holds).
    pub fn len(&self) -> usize {
        self.total
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// Index of the first item the window holds.
    pub fn base(&self) -> usize {
        self.base
    }

    /// True when older items exist than the window holds.
    pub fn has_older(&self) -> bool {
        self.base > 0
    }

    pub fn get(&self, i: usize) -> Option<&'a crate::Item> {
        let at = i.checked_sub(self.base)?;
        match self.src {
            Src::Items(it) => it.get(at),
            Src::Slice(s) => s.get(at),
        }
    }

    pub fn last(&self) -> Option<&'a crate::Item> {
        self.total.checked_sub(1).and_then(|i| self.get(i))
    }

    /// The items of `range` that the window holds, oldest first.
    pub fn range(&self, range: std::ops::Range<usize>) -> WindowIter<'a> {
        let end = range.end.min(self.total);
        let start = range.start.max(self.base).min(end);
        match self.src {
            Src::Items(it) => Box::new(it.range(start - self.base..end - self.base)),
            Src::Slice(s) => Box::new(s[(start - self.base).min(s.len())..(end - self.base).min(s.len())].iter()),
        }
    }

    /// Every item the window holds, oldest first.
    #[allow(clippy::iter_without_into_iter)] // a boxed walk; callers name it
    pub fn iter(&self) -> WindowIter<'a> {
        self.range(self.base..self.total)
    }

    /// The items from `from` on.
    pub fn skip_to(&self, from: usize) -> WindowIter<'a> {
        self.range(from..self.total)
    }

    /// The absolute index of the last item of `range` that `f` accepts.
    pub fn rposition_in(&self, range: std::ops::Range<usize>, mut f: impl FnMut(&crate::Item) -> bool) -> Option<usize> {
        let end = range.end.min(self.total);
        let start = range.start.max(self.base).min(end);
        self.range(start..end).enumerate().filter(|(_, it)| f(it)).map(|(n, _)| start + n).last()
    }
}

impl std::ops::Index<usize> for ItemWindow<'_> {
    type Output = crate::Item;
    fn index(&self, i: usize) -> &crate::Item {
        self.get(i).expect("item index inside the window")
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;
    use crate::Item;

    fn agent(t: &str) -> Item {
        Item::Agent { text: t.into(), images: vec![] }
    }

    #[test]
    fn a_slice_window_and_a_whole_transcript_read_alike() {
        let all: Vec<Item> = (0..10).map(|i| agent(&i.to_string())).collect();
        let items: moe_core::Items = all.clone().into();
        let whole = ItemWindow::whole(&items);
        let part = ItemWindow { base: 6, total: 10, src: Src::Slice(&all[6..]) };
        assert_eq!((whole.len(), whole.base(), whole.has_older()), (10, 0, false));
        assert_eq!((part.len(), part.base(), part.has_older()), (10, 6, true));
        for i in 6..10 {
            assert_eq!(whole.get(i), part.get(i));
        }
        assert!(part.get(5).is_none() && part.get(10).is_none());
        assert_eq!(whole.range(6..10).collect::<Vec<_>>(), part.range(2..10).collect::<Vec<_>>(), "outside the window is left out");
        assert_eq!(part.skip_to(8).count(), 2);
        assert_eq!(part.last(), whole.last());
        let is = |t: &'static str| move |it: &Item| matches!(it, Item::Agent { text, .. } if text == t);
        assert_eq!(whole.rposition_in(0..10, is("7")), Some(7));
        assert_eq!(part.rposition_in(0..10, is("7")), Some(7));
        assert_eq!(part.rposition_in(0..6, is("7")), None);
        assert_eq!(part.iter().next_back(), whole.iter().next_back());
    }
}

#[cfg(test)]
mod refused_fetch_tests {
    use super::*;
    use crate::{ErrorCode, PROTOCOL, ProtoError, SessionInfo, SessionStatus};

    fn env(seq: u64, event: Event) -> Envelope {
        Envelope { v: PROTOCOL, seq, ts: 0, event }
    }

    fn info(key: &str, title: &str) -> SessionInfo {
        SessionInfo {
            session_id: key.into(),
            title: title.into(),
            agent: "claude".into(),
            cwd: "/tmp".into(),
            status: SessionStatus::Idle,
            parent: None,
            plan: vec![],
            last_message: None,
            turns: 0,
            tokens: 0,
            place: None,
        }
    }

    /// Card #639: a host that refuses the newest page (the stored transcript is not found) is asked once. Asking again at once made the
    /// shell and the host answer each other for ever, a test run that never ended. A change to the session (an upsert) or a `Resync` asks again.
    #[test]
    fn a_refused_page_is_not_asked_again_until_the_session_changes() {
        let mut m = SessionMirror::default();
        m.apply(env(1, Event::SessionUpserted { session: info("gone", "a") }));
        m.want("gone");
        let asks = m.wanted(100);
        assert_eq!(asks.len(), 1);
        m.sent("gone", RequestId(7));
        m.apply(env(2, Event::Error { id: Some(RequestId(7)), error: ProtoError::new(ErrorCode::NotFound, "the stored transcript was not found") }));
        assert_eq!(m.wanted(100).len(), 0, "a refusal is not retried on the next sync");
        m.apply(env(3, Event::SessionUpserted { session: info("gone", "b") }));
        assert_eq!(m.wanted(100).len(), 1, "an upsert is news: ask again");
        m.sent("gone", RequestId(8));
        m.apply(env(4, Event::Error { id: Some(RequestId(8)), error: ProtoError::new(ErrorCode::NotFound, "x") }));
        assert_eq!(m.wanted(100).len(), 0);
        m.apply(env(5, Event::Resync { head_seq: 5 }));
        assert_eq!(m.wanted(100).len(), 1, "a resync starts over");
    }
}

#[cfg(test)]
mod reset_tests {
    use super::*;
    use crate::{IndexedItem, PROTOCOL, Reply, SessionInfo, SessionStatus, TranscriptPage};

    fn env(seq: u64, event: Event) -> Envelope {
        Envelope { v: PROTOCOL, seq, ts: 0, event }
    }

    fn info(key: &str) -> SessionInfo {
        SessionInfo { session_id: key.into(), title: "t".into(), agent: "claude".into(), cwd: "/tmp".into(), status: SessionStatus::Idle, parent: None, plan: vec![], last_message: None, turns: 0, tokens: 0, place: None }
    }

    fn agent(t: &str) -> crate::Item {
        crate::Item::Agent { text: t.into(), images: vec![] }
    }

    fn page(items: &[&str]) -> Reply {
        let list = items.iter().enumerate().map(|(index, t)| IndexedItem { index, item: agent(t) }).collect();
        TranscriptPage { items: list, total: items.len(), has_more: false, loaded: true, ..Default::default() }.into()
    }

    /// Feeds the newest page of `key` the way a client does: `wanted`, `sent`, the host's answer.
    fn fetch(m: &mut SessionMirror, key: &str, id: u64, items: &[&str]) {
        let asks = m.wanted(100);
        assert!(asks.iter().any(|(k, _)| k == key), "{key} asks for its page");
        m.sent(key, RequestId(id));
        m.apply(env(id, Event::Reply { id: RequestId(id), reply: page(items) }));
    }

    fn texts(m: &SessionMirror, key: &str) -> Vec<String> {
        let w = m.session(key).unwrap().window();
        w.iter().map(|i| match i { crate::Item::Agent { text, .. } => text.clone(), other => format!("{other:?}") }).collect()
    }

    /// Card #721: `/clear` shrank the transcript. The reset drops the window of that session only, the next page replaces it, and a new
    /// item at an index the old window held is not grafted into the old rows.
    #[test]
    fn a_reset_drops_the_window_of_that_session_only_and_the_next_page_replaces_it() {
        let mut m = SessionMirror::default();
        for k in ["a", "b"] {
            m.apply(env(1, Event::SessionUpserted { session: info(k) }));
        }
        m.want_all();
        fetch(&mut m, "a", 1, &["a0", "a1", "a2", "a3"]);
        fetch(&mut m, "b", 2, &["b0", "b1"]);
        assert!(m.apply(env(3, Event::TranscriptReset { session_id: "a".into(), total: 1 })));
        assert_eq!(texts(&m, "b"), ["b0", "b1"], "the other session keeps its window");
        assert!(!m.session("a").unwrap().is_fetched());
        // The new message lands before the page does: it is covered by the page, never grafted.
        m.apply(env(4, Event::ItemAppended { session_id: "a".into(), index: 1, item: agent("new") }));
        assert!(m.session("a").unwrap().window().iter().next().is_none());
        fetch(&mut m, "a", 3, &["brief", "new"]);
        assert_eq!(texts(&m, "a"), ["brief", "new"]);
        assert_eq!(m.session("a").unwrap().window().len(), 2);
    }

    /// A page asked before the reset describes the old transcript: its late answer is ignored.
    #[test]
    fn a_page_in_flight_during_a_reset_is_ignored() {
        let mut m = SessionMirror::default();
        m.apply(env(1, Event::SessionUpserted { session: info("a") }));
        m.want("a");
        m.sent("a", RequestId(7));
        m.apply(env(2, Event::TranscriptReset { session_id: "a".into(), total: 1 }));
        m.apply(env(3, Event::Reply { id: RequestId(7), reply: page(&["old0", "old1", "old2"]) }));
        assert!(texts(&m, "a").is_empty(), "the old page did not land");
        fetch(&mut m, "a", 8, &["brief"]);
        assert_eq!(texts(&m, "a"), ["brief"]);
    }

    /// A reset for a session the mirror does not know changes nothing and an `Unknown` event (what a client from before #721 gets) leaves the window alone.
    #[test]
    fn an_unknown_session_and_an_unknown_event_change_nothing() {
        let mut m = SessionMirror::default();
        m.apply(env(1, Event::SessionUpserted { session: info("a") }));
        m.want("a");
        fetch(&mut m, "a", 1, &["a0"]);
        assert!(!m.apply(env(2, Event::TranscriptReset { session_id: "zzz".into(), total: 0 })));
        assert!(!m.apply(env(3, Event::Unknown)));
        assert_eq!(texts(&m, "a"), ["a0"]);
    }
}
