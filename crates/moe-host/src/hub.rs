//! The client side of the protocol (ADR 0049, phase 1.3: expand).
//!
//! A [`Client`] sends a [`Command`] and receives [`Envelope`]s. [`Transport::InProcess`] runs the
//! commands against this process's own domain code: no socket, no listener. The host half lives
//! by `Host::serve_hub` (`hub_serve.rs`), on the actor's thread; this module is plain data and has no GPUI.
//!
//! Cost rule: nothing here runs per frame unless a view asked for it. The host pushes cheap
//! change records into [`Hub`] only while somebody subscribed; delivery (sequence numbers,
//! envelopes, one `BoardVersion` per change set) happens when the consumer pulls, so a burst of
//! card edits is one batch and the UI thread is never notified more than it already is.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use moe_proto::{
    BoardSnapshotReply, CardView, Command, Envelope, Event, Lane, PROTOCOL, ProtoError, Reply,
    RequestId, SettingsValues, TranscriptPage,
};

/// Sends commands and receives events. Replies come back as `Event::Reply`/`Event::Error` with
/// the id `send` returned.
pub trait Client {
    /// Queues `cmd` and returns its id.
    fn send(&mut self, cmd: Command) -> RequestId;
    /// Everything that arrived since the last call, oldest first.
    fn poll(&mut self) -> Vec<Envelope>;
}

/// How a client reaches a host. The WebSocket variant arrives with the daemon (ADR 0049, phase 2).
pub enum Transport {
    InProcess(InProcess),
}

impl Client for Transport {
    fn send(&mut self, cmd: Command) -> RequestId {
        match self {
            Transport::InProcess(c) => c.send(cmd),
        }
    }
    fn poll(&mut self) -> Vec<Envelope> {
        match self {
            Transport::InProcess(c) => c.poll(),
        }
    }
}

/// A read parked until its session's transcript loads: (client, command id, command, tries).
pub type Deferred = (u64, RequestId, Command, u8);

/// What the host keeps between pumps. One per `Moe`.
#[derive(Default)]
struct Shared {
    seq: u64,
    next_id: u64,
    next_client: u64,
    /// (client, command id, command): who asked, so the reply goes back to that client only.
    inbox: VecDeque<(u64, RequestId, Command)>,
    /// Every connected client: what it follows and what waits for it. Events go to the followers
    /// of their kind, a reply to the client that asked.
    clients: HashMap<u64, ClientState>,
    /// Cards that changed since the last pump; the last change of a card wins.
    cards: Vec<CardView>,
    /// A card disappeared or the diff is unknown: clients refetch.
    resync: bool,
    /// Settings that changed since the last pump: (project, new values). Each goes out as its own event, in order.
    settings: Vec<(Option<String>, SettingsValues)>,
    board_version: u64,
    /// Open board subscriptions. Zero means the host records nothing.
    board_subs: usize,
    /// Open session subscriptions. Zero means the host never diffs sessions.
    session_subs: usize,
    /// What the session followers were last told, by session key.
    seen: HashMap<String, SeenSession>,
    /// Reads that wait for a transcript to load (an archived session opened by a client).
    deferred: Vec<Deferred>,
    /// Wakes the host's thread when work is queued for it (card #502): the host serves the hub there, not in a pump.
    waker: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Card #488: how many of the latest events are kept for `resume_from` (0: none, the in-process default). While it is above zero the host
    /// records board and session changes even when no client follows, so a client that is between two connections misses nothing it could not
    /// be told about: either the ring still holds it or the client gets a `Resync`.
    retain: usize,
    /// The latest events (not replies) with who they were for, oldest first; at most `retain`.
    ring: VecDeque<(Audience, Envelope)>,
    /// The highest `seq` that left the ring. A `resume_from` below it has a gap.
    evicted: u64,
}

impl Shared {
    fn watching_board(&self) -> bool {
        self.board_subs > 0 || self.retain > 0
    }

    fn watching_sessions(&self) -> bool {
        self.session_subs > 0 || self.retain > 0
    }
}

#[derive(Default)]
struct ClientState {
    board: bool,
    sessions: bool,
    out: VecDeque<Envelope>,
}

/// Who an event is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Audience {
    Board,
    Sessions,
}

impl Shared {
    fn emit(&mut self, ts: u64, event: Event, to: Audience) {
        self.seq += 1;
        let env = Envelope {
            v: PROTOCOL,
            seq: self.seq,
            ts,
            event,
        };
        if self.retain > 0 {
            if self.ring.len() >= self.retain
                && let Some((_, old)) = self.ring.pop_front()
            {
                self.evicted = old.seq;
            }
            self.ring.push_back((to, env.clone()));
        }
        for c in self.clients.values_mut().filter(|c| match to {
            Audience::Board => c.board,
            Audience::Sessions => c.sessions,
        }) {
            c.out.push_back(env.clone());
        }
    }
}

/// What a session's followers know: enough to tell what changed without keeping the transcript.
pub struct SeenSession {
    pub info: moe_proto::SessionInfo,
    /// Whether the host had this session's transcript in memory when the followers were last told.
    /// An archived session loads when opened: the jump from nothing to everything is not an append
    /// (followers get its pages by `GetTranscriptPage`, never a flood of `ItemAppended`).
    pub loaded: bool,
    pub items: usize,
    pub last_item: Option<moe_proto::Item>,
    /// Permission requests the followers saw and nobody answered yet (their transcript indices).
    pub open_permissions: Vec<usize>,
}

/// The host's end: records changes and answers commands. Cheap to clone (a shared handle).
#[derive(Clone, Default)]
pub struct Hub(Arc<Mutex<Shared>>);

impl Hub {
    /// The shared state. A panic while it was held cannot leave it half-written in a way that matters (plain queues), so a poisoned lock is used as is.
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Registers what wakes the host when a command or a recorded change waits for it.
    pub fn set_waker(&self, f: impl Fn() + Send + Sync + 'static) {
        self.lock().waker = Some(Arc::new(f));
    }

    fn wake(&self) {
        let w = self.lock().waker.clone();
        if let Some(w) = w {
            w();
        }
    }

    /// Keeps the latest `capacity` events for `resume_from` (card #488, the WebSocket server) and makes the host record changes even with no
    /// follower. 0 turns it off again. Replies are never kept: they belong to one connection.
    pub fn retain_events(&self, capacity: usize) {
        let mut s = self.lock();
        s.retain = capacity;
        while s.ring.len() > capacity {
            if let Some((_, old)) = s.ring.pop_front() {
                s.evicted = old.seq;
            }
        }
        drop(s);
        self.wake();
    }

    /// The `seq` of the last envelope this run sent (0 before the first).
    pub fn head_seq(&self) -> u64 {
        self.lock().seq
    }

    /// A client wired to this host with no subscription.
    pub fn connect(&self) -> Transport {
        let mut s = self.lock();
        s.next_client += 1;
        let cid = s.next_client;
        s.clients.insert(cid, ClientState::default());
        Transport::InProcess(InProcess {
            hub: self.clone(),
            cid,
            board: false,
            sessions: false,
        })
    }

    /// True while a client follows the board; the host skips the change records otherwise.
    pub fn board_watched(&self) -> bool {
        self.lock().watching_board()
    }

    /// Records a changed card for the next batch.
    pub fn card_changed(&self, card: CardView) {
        {
            let mut s = self.lock();
            if !s.watching_board() {
                return;
            }
            match s.cards.iter_mut().find(|c| c.id == card.id) {
                Some(slot) => *slot = card,
                None => s.cards.push(card),
            }
        }
        self.wake();
    }

    /// Records that cards changed in a way events do not describe (a card left the board).
    pub fn board_resync(&self) {
        {
            let mut s = self.lock();
            if !s.watching_board() {
                return;
            }
            s.resync = true;
        }
        self.wake();
    }

    /// Records a settings change for the next batch (`SettingsChanged`). Like cards, it is kept only while a client
    /// follows the board.
    pub fn settings_changed(&self, project: Option<String>, values: SettingsValues) {
        {
            let mut s = self.lock();
            if !s.watching_board() {
                return;
            }
            s.settings.push((project, values));
        }
        self.wake();
    }

    /// Moves recorded changes into the outbox as one batch: a `SettingsChanged` per settings change, a `CardChanged`
    /// per card and one `BoardVersion` (or a `Resync`). A no-op when nothing was recorded.
    pub fn flush(&self, ts: u64) {
        let mut s = self.lock();
        for (project, values) in std::mem::take(&mut s.settings) {
            s.emit(
                ts,
                Event::SettingsChanged { project, values },
                Audience::Board,
            );
        }
        if s.cards.is_empty() && !s.resync {
            return;
        }
        let cards = std::mem::take(&mut s.cards);
        let resync = std::mem::take(&mut s.resync);
        let mut out = Vec::with_capacity(cards.len() + 1);
        if resync {
            out.push(Event::Resync { head_seq: s.seq });
        } else {
            out.extend(cards.into_iter().map(|card| Event::CardChanged { card }));
        }
        s.board_version += 1;
        out.push(Event::BoardVersion {
            version: s.board_version,
        });
        for event in out {
            s.emit(ts, event, Audience::Board);
        }
    }

    /// Commands waiting for the host, with their ids.
    pub fn take_commands(&self) -> Vec<(u64, RequestId, Command)> {
        self.lock().inbox.drain(..).collect()
    }

    /// Answers command `id` of client `cid`.
    pub fn reply(&self, cid: u64, id: RequestId, result: Result<Reply, ProtoError>, ts: u64) {
        let event = match result {
            Ok(reply) => Event::Reply { id, reply },
            Err(error) => Event::Error {
                id: Some(id),
                error,
            },
        };
        let mut s = self.lock();
        s.seq += 1;
        let env = Envelope {
            v: PROTOCOL,
            seq: s.seq,
            ts,
            event,
        };
        if let Some(c) = s.clients.get_mut(&cid) {
            c.out.push_back(env);
        }
    }

    /// Queues `event` for client `cid` alone with the next `seq` (a refusal that is not the answer to a command, such as a frame the server could
    /// not read). It takes a place in the sequence like a reply, so a resume never skips an event behind it.
    pub fn tell(&self, cid: u64, event: Event, ts: u64) {
        let mut s = self.lock();
        s.seq += 1;
        let env = Envelope {
            v: PROTOCOL,
            seq: s.seq,
            ts,
            event,
        };
        if let Some(c) = s.clients.get_mut(&cid) {
            c.out.push_back(env);
        }
    }

    /// The board version a snapshot is taken at.
    pub fn board_version(&self) -> u64 {
        self.lock().board_version
    }

    /// Nothing queued: the pump returns at once.
    pub fn idle(&self) -> bool {
        let s = self.lock();
        s.inbox.is_empty()
            && s.deferred.is_empty()
            && s.cards.is_empty()
            && s.settings.is_empty()
            && !s.resync
            && !s.watching_sessions()
    }

    /// Parks a read until its session's transcript is in memory; `take_deferred` hands it back.
    pub fn defer(&self, parked: Deferred) {
        self.lock().deferred.push(parked);
    }

    /// Every parked read, for the host to try again (it parks again what still waits).
    pub fn take_deferred(&self) -> Vec<Deferred> {
        std::mem::take(&mut self.lock().deferred)
    }

    /// Tells the session followers to refetch everything they hold (the host lost track of what
    /// they know, e.g. after a reattach rebuilt the sessions).
    pub fn resync_sessions(&self, ts: u64) {
        let mut s = self.lock();
        s.seen.clear();
        let head_seq = s.seq;
        s.emit(ts, Event::Resync { head_seq }, Audience::Sessions);
    }

    /// True while a client follows sessions: only then does the host diff them.
    pub fn sessions_watched(&self) -> bool {
        self.lock().watching_sessions()
    }

    /// Lets the host compare sessions with what the followers were told. The closure returns the
    /// events for the changes it found; they go out as one batch.
    pub fn diff_sessions(
        &self,
        ts: u64,
        f: impl FnOnce(&mut HashMap<String, SeenSession>) -> Vec<Event>,
    ) {
        let mut s = self.lock();
        let events = f(&mut s.seen);
        for event in events {
            s.emit(ts, event, Audience::Sessions);
        }
    }
}

/// The client half of [`Transport::InProcess`].
pub struct InProcess {
    hub: Hub,
    cid: u64,
    board: bool,
    sessions: bool,
}

impl InProcess {
    /// This client's id in the hub, for [`Hub::tell`].
    pub fn client_id(&self) -> u64 {
        self.cid
    }

    /// Starts recording board changes for this client. Idempotent.
    pub fn follow_board(&mut self) {
        if !self.board {
            self.board = true;
            let mut s = self.hub.lock();
            s.board_subs += 1;
            if let Some(c) = s.clients.get_mut(&self.cid) {
                c.board = true;
            }
        }
    }
}

/// What `attach` found for a client that asked to resume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resumed {
    /// A fresh start: nothing replayed; the client fetches snapshots and continues from `head_seq`.
    Fresh,
    /// `n` events after `resume_from` were queued for the client, oldest first.
    Replayed(usize),
    /// `resume_from` is older than the ring (or from another run): a `Resync` was queued instead.
    Resync,
}

impl InProcess {
    /// Follows the board and the sessions and, with `resume_from`, queues what the client missed, all under one lock so no event falls in
    /// between. Returns the head `seq` at that moment and what was queued. Needs [`Hub::retain_events`] to replay anything.
    pub fn attach(&mut self, resume_from: Option<u64>, ts: u64) -> (u64, Resumed) {
        let (board, sessions) = (!self.board, !self.sessions);
        self.board = true;
        self.sessions = true;
        let mut s = self.hub.lock();
        if board {
            s.board_subs += 1;
        }
        if sessions {
            s.session_subs += 1;
        }
        let cid = self.cid;
        if let Some(c) = s.clients.get_mut(&cid) {
            (c.board, c.sessions) = (true, true);
        }
        let head = s.seq;
        let outcome = match resume_from {
            None => Resumed::Fresh,
            Some(from) if from == head => Resumed::Replayed(0),
            // Ahead of this run: the client's seq is from an earlier run of the daemon.
            Some(from) if from > head || from < s.evicted || s.retain == 0 => Resumed::Resync,
            Some(from) => {
                let missed: Vec<Envelope> = s
                    .ring
                    .iter()
                    .filter(|(_, e)| e.seq > from)
                    .map(|(_, e)| e.clone())
                    .collect();
                let n = missed.len();
                if let Some(c) = s.clients.get_mut(&cid) {
                    c.out.extend(missed);
                }
                Resumed::Replayed(n)
            }
        };
        if outcome == Resumed::Resync {
            s.seq += 1;
            let env = Envelope {
                v: PROTOCOL,
                seq: s.seq,
                ts,
                event: Event::Resync { head_seq: head },
            };
            if let Some(c) = s.clients.get_mut(&cid) {
                c.out.push_back(env);
            }
        }
        drop(s);
        self.hub.wake();
        (head, outcome)
    }
}

impl InProcess {
    /// Starts telling this client about session changes. Idempotent.
    pub fn follow_sessions(&mut self) {
        if !self.sessions {
            self.sessions = true;
            let mut s = self.hub.lock();
            s.session_subs += 1;
            if let Some(c) = s.clients.get_mut(&self.cid) {
                c.sessions = true;
            }
            drop(s);
            self.hub.wake();
        }
    }
}

impl Drop for InProcess {
    fn drop(&mut self) {
        let mut s = self.hub.lock();
        s.clients.remove(&self.cid);
        if self.board {
            s.board_subs = s.board_subs.saturating_sub(1);
        }
        if self.sessions {
            s.session_subs = s.session_subs.saturating_sub(1);
            if s.session_subs == 0 && s.retain == 0 {
                s.seen.clear();
            }
        }
    }
}

impl Client for InProcess {
    fn send(&mut self, cmd: Command) -> RequestId {
        let mut s = self.hub.lock();
        s.next_id += 1;
        let id = RequestId(s.next_id);
        s.inbox.push_back((self.cid, id, cmd));
        drop(s);
        self.hub.wake();
        id
    }
    fn poll(&mut self) -> Vec<Envelope> {
        self.hub
            .lock()
            .clients
            .get_mut(&self.cid)
            .map_or_default(|c| c.out.drain(..).collect())
    }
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
            Event::Error {
                id: Some(id),
                error,
            } if self.fetching == Some(id) => {
                self.fetching = None;
                tracing::error!(message = %error.message, "board snapshot refused");
                false
            }
            Event::CardChanged { card } => {
                match self.cards.iter_mut().find(|c| c.id == card.id) {
                    Some(slot) => *slot = card,
                    None => self.cards.push(card),
                }
                self.cards
                    .sort_by_key(|c| (std::cmp::Reverse(c.urgent), c.created_at, c.id));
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
        if let Some(card) = self
            .cards
            .iter_mut()
            .find(|c| c.id == id && c.lane == guessed)
        {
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
        self.by_project
            .entry(key.to_string())
            .or_insert_with(|| {
                Arc::new(
                    self.cards
                        .iter()
                        .filter(|c| c.project == key)
                        .cloned()
                        .collect(),
                )
            })
            .clone()
    }
}

/// One session as a client sees it: its facts and a window of its transcript. The window is the
/// newest page and whatever came after, plus older pages the view asked for; it never holds more
/// than was asked, so a long transcript is not copied whole.
pub struct MirrorSession {
    pub info: moe_proto::SessionInfo,
    /// Index (in the host's transcript) of `items[0]`.
    pub base: usize,
    pub items: Vec<moe_proto::Item>,
    /// How many items the host's transcript has, as far as events and pages told.
    pub total: usize,
    /// False until the host's answer for this session arrives (and again after a `Resync`).
    fetched: bool,
    /// The id of the `GetTranscriptPage` in flight, if any.
    page_in_flight: Option<RequestId>,
}

impl MirrorSession {
    /// True when older items exist on the host than the window holds.
    #[allow(dead_code)] // as above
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
    #[allow(dead_code)] // read by the views when they move to the client (#350); the tests do now
    pub fn session(&self, key: &str) -> Option<&MirrorSession> {
        self.sessions.get(key)
    }

    #[allow(dead_code)] // as above
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.sessions.keys().map(String::as_str)
    }

    /// The commands the mirror needs sent now: the newest page of each session it knows and has not
    /// fetched. Pass each command's id back to [`Self::sent`].
    pub fn wanted(&self, limit: usize) -> Vec<(String, Command)> {
        self.sessions
            .iter()
            .filter(|(_, s)| !s.fetched && s.page_in_flight.is_none())
            .map(|(k, _)| {
                (
                    k.clone(),
                    Command::GetTranscriptPage {
                        session_id: k.clone(),
                        before: None,
                        limit,
                    },
                )
            })
            .collect()
    }

    /// Older items for a session whose view scrolled up: the page before the window.
    #[allow(dead_code)] // as above: the view asks for older pages when it scrolls up
    pub fn older(&self, key: &str, limit: usize) -> Option<Command> {
        let s = self
            .sessions
            .get(key)
            .filter(|s| s.fetched && s.has_older() && s.page_in_flight.is_none())?;
        Some(Command::GetTranscriptPage {
            session_id: key.to_string(),
            before: Some(s.base),
            limit,
        })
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
                    self.sessions.insert(
                        key,
                        MirrorSession {
                            info: session,
                            base: 0,
                            items: Vec::new(),
                            total: 0,
                            fetched: false,
                            page_in_flight: None,
                        },
                    );
                }
                true
            }
            Event::StatusChanged { session_id, status } => match self.sessions.get_mut(&session_id)
            {
                Some(s) => {
                    s.info.status = status;
                    true
                }
                None => false,
            },
            Event::ItemAppended {
                session_id,
                index,
                item,
            } => {
                let Some(s) = self.sessions.get_mut(&session_id) else {
                    return false;
                };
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
            Event::ItemUpdated {
                session_id,
                index,
                item,
            } => {
                let Some(s) = self.sessions.get_mut(&session_id) else {
                    return false;
                };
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
            Event::Error {
                id: Some(id),
                error,
            } => {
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
        let Some(s) = self.sessions.get_mut(key) else {
            return false;
        };
        s.page_in_flight = None;
        let items: Vec<(usize, moe_proto::Item)> =
            page.items.into_iter().map(|e| (e.index, e.item)).collect();
        s.total = page.total.max(items.last().map_or(0, |(i, _)| i + 1));
        let Some(first) = items.first().map(|(i, _)| *i) else {
            s.fetched = true;
            return true;
        };
        let last = items.last().map_or(first, |(i, _)| *i);
        let page: Vec<moe_proto::Item> = items.into_iter().map(|(_, it)| it).collect();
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

/// Tests that compare a reply with the sessions MCP's JSON read it as the payload object (`data` of the wire form).
/// A reply's payload as JSON, for the tests that compare it with another door's.
#[doc(hidden)]
pub fn payload_json(r: &Reply) -> serde_json::Value {
    let mut v = serde_json::to_value(r).expect("a reply serializes");
    v.get_mut("data")
        .map_or(serde_json::Value::Null, serde_json::Value::take)
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_proto::Lane;

    /// Card #500: the Hub crosses threads (the session actor on the Runtime thread answers through it).
    #[test]
    fn the_hub_and_its_clients_are_send() {
        fn is_send<T: Send>() {}
        is_send::<Hub>();
        is_send::<Transport>();
    }

    fn card(id: i64, lane: Lane, urgent: bool) -> CardView {
        CardView {
            id,
            title: format!("c{id}"),
            lane,
            urgent,
            spec: String::new(),
            note: String::new(),
            worker: None,
            branch: None,
            attempts: 0,
            tokens: 0,
            depends_on: vec![],
            consequences: None,
            project: "/p".into(),
            created_at: id,
            external_id: None,
            blockers: vec![],
            frames: vec![],
            design_checked: false,
            sent_back: false,
            persona: None,
        }
    }

    #[test]
    fn nothing_is_recorded_without_a_subscriber() {
        let hub = Hub::default();
        hub.card_changed(card(1, Lane::Inbox, false));
        hub.flush(0);
        let mut c = hub.connect();
        assert_eq!(c.poll().len(), 0);
        assert!(hub.idle());
    }

    #[test]
    fn a_burst_of_edits_is_one_batch_with_one_board_version() {
        let hub = Hub::default();
        let mut c = hub.connect();
        let Transport::InProcess(ip) = &mut c;
        ip.follow_board();
        hub.card_changed(card(1, Lane::Inbox, false));
        hub.card_changed(card(2, Lane::Inbox, false));
        hub.card_changed(card(1, Lane::Building, false));
        hub.flush(5);
        let got = c.poll();
        let kinds: Vec<_> = got.iter().map(|e| e.event.kind()).collect();
        assert_eq!(kinds, ["card_changed", "card_changed", "board_version"]);
        assert!(got.windows(2).all(|w| w[0].seq + 1 == w[1].seq));
        let Event::CardChanged { card: c1 } = &got[0].event else {
            panic!()
        };
        assert_eq!(
            (c1.id, c1.lane),
            (1, Lane::Building),
            "the last change of a card wins"
        );
        hub.flush(6);
        assert_eq!(c.poll().len(), 0, "an empty flush emits nothing");
    }

    #[test]
    fn mirror_orders_urgent_first_then_oldest() {
        let mut m = BoardMirror::default();
        let env = |event| Envelope {
            v: PROTOCOL,
            seq: 1,
            ts: 0,
            event,
        };
        m.apply(env(Event::CardChanged {
            card: card(3, Lane::Inbox, false),
        }));
        m.apply(env(Event::CardChanged {
            card: card(1, Lane::Inbox, false),
        }));
        m.apply(env(Event::CardChanged {
            card: card(2, Lane::Inbox, true),
        }));
        let ids: Vec<_> = m.project("/p").iter().map(|c| c.id).collect();
        assert_eq!(ids, [2, 1, 3]);
        assert!(m.project("/other").is_empty());
    }

    #[test]
    fn resync_asks_for_a_new_snapshot() {
        let mut m = BoardMirror::default();
        m.fetch_sent(RequestId(1));
        m.apply(Envelope {
            v: PROTOCOL,
            seq: 1,
            ts: 0,
            event: Event::Reply {
                id: RequestId(1),
                reply: BoardSnapshotReply {
                    version: 1,
                    cards: vec![card(1, Lane::Inbox, false)],
                }
                .into(),
            },
        });
        assert!(m.loaded() && !m.needs_fetch());
        m.apply(Envelope {
            v: PROTOCOL,
            seq: 2,
            ts: 0,
            event: Event::Resync { head_seq: 2 },
        });
        assert!(m.needs_fetch());
    }
}
