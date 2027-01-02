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

use moe_proto::{CardView, Command, Envelope, Event, PROTOCOL, ProtoError, Reply, RequestId, SettingsValues};

pub use moe_proto::client::{BoardMirror, Client, FIRST_PAGE, MirrorSession, SessionMirror};

/// How a client reaches a host: this process's own Host ([`Transport::InProcess`]) or a daemon over WebSocket (card #604, ADR 0063).
/// A screen reads mirrors through [`Client`] and does not tell them apart; what differs (what to follow, how it connects) is a method here.
pub enum Transport {
    InProcess(InProcess),
    WebSocket(crate::ws_client::WsClient),
}

impl Transport {
    /// Starts following the board. A WebSocket connection follows the board and the sessions from its `hello`, so this is a no-op there.
    pub fn follow_board(&mut self) {
        if let Transport::InProcess(c) = self {
            c.follow_board();
        }
    }

    /// Starts following the sessions (see [`Transport::follow_board`]).
    pub fn follow_sessions(&mut self) {
        if let Transport::InProcess(c) = self {
            c.follow_sessions();
        }
    }

    /// The in-process half, for the code that is the Host's own (tests, the hub's server).
    pub fn in_process(&mut self) -> Option<&mut InProcess> {
        match self {
            Transport::InProcess(c) => Some(c),
            Transport::WebSocket(_) => None,
        }
    }
}

impl Client for Transport {
    fn send(&mut self, cmd: Command) -> RequestId {
        match self {
            Transport::InProcess(c) => c.send(cmd),
            Transport::WebSocket(c) => c.send(cmd),
        }
    }
    fn poll(&mut self) -> Vec<Envelope> {
        match self {
            Transport::InProcess(c) => c.poll(),
            Transport::WebSocket(c) => c.poll(),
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
    /// What the session followers were last told.
    seen: Seen,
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
    /// How many of `out` a `Resync` covers ([`resync_covers`]): what the cap counts.
    news: usize,
    /// Who it is, for the commands that are only for who began something ([`InProcess::named`]).
    who: Option<String>,
}

/// The name of the person's own programs on this computer, all the same one.
pub const LOCAL: &str = "local";

/// The most session and board changes that wait for one client (card #1198). A client that stops reading (the board's, while the chat is on
/// screen) used to keep every change for ever.
const OUT_CAP: usize = 1024;

/// Whether a client that got a `Resync` instead of `event` ends up knowing the same: it refetches the sessions, the items and the board.
/// Answers, stream frames, settings and notices are not in what it refetches, so they are never dropped.
const fn resync_covers(event: &Event) -> bool {
    matches!(
        event,
        Event::SessionUpserted { .. }
            | Event::ItemAppended { .. }
            | Event::ItemUpdated { .. }
            | Event::StatusChanged { .. }
            | Event::TranscriptReset { .. }
            | Event::PermissionRequested { .. }
            | Event::CardChanged { .. }
            | Event::BoardVersion { .. }
            | Event::Resync { .. }
    )
}

impl ClientState {
    /// Queues `env`. With `cap` changes already waiting the client is too far behind: they all go, and one `Resync` stands for them.
    fn push(&mut self, env: Envelope, cap: usize) {
        if !resync_covers(&env.event) {
            self.out.push_back(env);
            return;
        }
        if self.news < cap {
            self.news += 1;
            self.out.push_back(env);
            return;
        }
        tracing::debug!(dropped = self.news + 1, seq = env.seq, "a client fell behind: its waiting changes became one resync");
        self.out.retain(|e| !resync_covers(&e.event));
        self.out.shrink_to(cap);
        self.out.push_back(Envelope { event: Event::Resync { head_seq: env.seq }, ..env });
        self.news = 1;
    }

    fn take(&mut self) -> Vec<Envelope> {
        self.news = 0;
        self.out.drain(..).collect()
    }
}

/// Who an event is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Audience {
    Board,
    Sessions,
}

impl Shared {
    /// The cap of a client's queue: never below the ring, or a full replay would turn into a `Resync`.
    fn out_cap(&self) -> usize {
        self.retain.max(OUT_CAP)
    }

    fn emit(&mut self, ts: u64, event: Event, to: Audience) {
        self.seq += 1;
        let env = Envelope { v: PROTOCOL, seq: self.seq, ts, event };
        if self.retain > 0 {
            if self.ring.len() >= self.retain
                && let Some((_, old)) = self.ring.pop_front()
            {
                self.evicted = old.seq;
            }
            self.ring.push_back((to, env.clone()));
        }
        let cap = self.out_cap();
        for c in self.clients.values_mut().filter(|c| match to {
            Audience::Board => c.board,
            Audience::Sessions => c.sessions,
        }) {
            c.push(env.clone(), cap);
        }
    }
}

/// What the followers of the sessions know, by session key.
#[derive(Default)]
pub struct Seen {
    pub(crate) by_key: HashMap<String, SeenSession>,
    /// By their place in the list, how each session was when it was last compared ([`crate::kept::Kept::rev`]).
    pub(crate) revs: Vec<u64>,
}

/// What a session's followers know: enough to tell what changed without keeping the transcript.
pub struct SeenSession {
    pub info: moe_proto::SessionInfo,
    /// Whether the host had this session's transcript in memory when the followers were last told.
    /// An archived session loads when opened: the jump from nothing to everything is not an append
    /// (followers get its pages by `GetTranscriptPage`, never a flood of `ItemAppended`).
    pub loaded: bool,
    pub items: usize,
    /// The last few items as the followers saw them ([`crate::hub_serve::TAIL`]): a late chunk of an answer lands in the
    /// item before the turn's end, not in the last one, and a change there must reach them too (card #645).
    pub tail: Vec<moe_proto::Item>,
    /// Permission requests the followers saw and nobody answered yet (their transcript indices).
    pub open_permissions: Vec<usize>,
    /// Of the Hub: its posts as the followers saw them, which change in place wherever they are (ADR 0198).
    pub posts: Vec<(usize, moe_proto::Item)>,
    /// The plans that can still be answered, as the followers saw them: one is answered wherever it is (MOE-1589).
    pub plans: Vec<(usize, moe_proto::Item)>,
    /// What `info` was built from that is not in `info` itself or is cheaper to compare: the items' revision, the parent, the folder and
    /// whether the transcript was loaded. A turn that finds all of it unchanged (and the same status, title, turns and tokens) skips the
    /// session: building its info scans the transcript, and the host does this for every session on every turn while a client follows.
    pub quick: (u64, Option<u64>, std::path::PathBuf, bool),
}

/// The host's end: records changes and answers commands. Cheap to clone (a shared handle).
#[derive(Clone, Default)]
pub struct Hub(Arc<Mutex<Shared>>);

impl Hub {
    /// The shared state. A panic while it was held cannot leave it half-written in a way that matters (plain queues), so a poisoned lock is used as is.
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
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
        Transport::InProcess(self.connect_in_process())
    }

    /// The in-process half itself, for the code that serves this hub (the daemon's connections, tests): it needs `attach` and `client_id`.
    pub fn connect_in_process(&self) -> InProcess {
        let mut s = self.lock();
        s.next_client += 1;
        let cid = s.next_client;
        s.clients.insert(cid, ClientState::default());
        InProcess { hub: self.clone(), cid, board: false, sessions: false }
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
            s.emit(ts, Event::SettingsChanged { project, values }, Audience::Board);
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
        out.push(Event::BoardVersion { version: s.board_version });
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
            Err(error) => Event::Error { id: Some(id), error },
        };
        let mut s = self.lock();
        s.seq += 1;
        let env = Envelope { v: PROTOCOL, seq: s.seq, ts, event };
        let cap = s.out_cap();
        if let Some(c) = s.clients.get_mut(&cid) {
            c.push(env, cap);
        }
    }

    /// Queues `event` for client `cid` alone with the next `seq` (a refusal that is not the answer to a command, such as a frame the server could
    /// not read). It takes a place in the sequence like a reply, so a resume never skips an event behind it.
    pub fn tell(&self, cid: u64, event: Event, ts: u64) {
        let mut s = self.lock();
        s.seq += 1;
        let env = Envelope { v: PROTOCOL, seq: s.seq, ts, event };
        let cap = s.out_cap();
        if let Some(c) = s.clients.get_mut(&cid) {
            c.push(env, cap);
        }
    }

    /// The board version a snapshot is taken at.
    pub fn board_version(&self) -> u64 {
        self.lock().board_version
    }

    /// Nothing queued: the pump returns at once.
    pub fn idle(&self) -> bool {
        let s = self.lock();
        s.inbox.is_empty() && s.deferred.is_empty() && s.cards.is_empty() && s.settings.is_empty() && !s.resync && !s.watching_sessions()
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
        s.seen = Seen::default();
        let head_seq = s.seq;
        s.emit(ts, Event::Resync { head_seq }, Audience::Sessions);
    }

    /// This computer came to an account, left it, or its person changed their name or photo.
    pub fn account_changed(&self, ts: u64) {
        self.lock().emit(ts, Event::AccountChanged, Audience::Sessions);
        self.wake();
    }

    /// A side of a move of a conversation changed, or who leads it (MOE-1610). It says nothing else: who may know asks.
    pub fn moves_changed(&self, ts: u64) {
        self.lock().emit(ts, Event::MovesChanged, Audience::Sessions);
        self.wake();
    }

    /// Who `cid` is, when its connection said it.
    pub fn who(&self, cid: u64) -> Option<String> {
        self.lock().clients.get(&cid)?.who.clone()
    }

    pub fn is_here(&self, cid: u64) -> bool {
        self.lock().clients.contains_key(&cid)
    }

    /// True while a client follows sessions: only then does the host diff them.
    pub fn sessions_watched(&self) -> bool {
        self.lock().watching_sessions()
    }

    /// Lets the host compare sessions with what the followers were told. The closure returns the
    /// events for the changes it found; they go out as one batch.
    pub fn diff_sessions(&self, ts: u64, f: impl FnOnce(&mut Seen) -> Vec<Event>) {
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

    /// Says who this is: a device by its id, or [`LOCAL`]. Who serves the connection says it, and never the client.
    pub fn named(self, who: &str) -> Self {
        if let Some(c) = self.hub.lock().clients.get_mut(&self.cid) {
            c.who = Some(who.into());
        }
        self
    }

    /// An id no command of this hub has, for one that is answered without reaching the Host.
    pub fn spare_id(&self) -> RequestId {
        let mut s = self.hub.lock();
        s.next_id += 1;
        RequestId(s.next_id)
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
        let cap = s.out_cap();
        let outcome = match resume_from {
            None => Resumed::Fresh,
            Some(from) if from == head => Resumed::Replayed(0),
            // Ahead of this run: the client's seq is from an earlier run of the daemon.
            Some(from) if from > head || from < s.evicted || s.retain == 0 => Resumed::Resync,
            Some(from) => {
                let missed: Vec<Envelope> = s.ring.iter().filter(|(_, e)| e.seq > from).map(|(_, e)| e.clone()).collect();
                let n = missed.len();
                if let Some(c) = s.clients.get_mut(&cid) {
                    for env in missed {
                        c.push(env, cap);
                    }
                }
                Resumed::Replayed(n)
            }
        };
        if outcome == Resumed::Resync {
            s.seq += 1;
            let env = Envelope { v: PROTOCOL, seq: s.seq, ts, event: Event::Resync { head_seq: head } };
            if let Some(c) = s.clients.get_mut(&cid) {
                c.push(env, cap);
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
                s.seen = Seen::default();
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
        self.hub.lock().clients.get_mut(&self.cid).map_or_default(|c| c.take())
    }
}

/// Tests that compare a reply with the sessions MCP's JSON read it as the payload object (`data` of the wire form).
/// A reply's payload as JSON, for the tests that compare it with another door's.
#[doc(hidden)]
pub fn payload_json(r: &Reply) -> serde_json::Value {
    let mut v = serde_json::to_value(r).expect("a reply serializes");
    v.get_mut("data").map_or(serde_json::Value::Null, serde_json::Value::take)
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_proto::{BoardSnapshotReply, Lane};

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
            code: String::new(),
            title: format!("c{id}"),
            lane,
            urgent,
            spec: String::new(),
            note: String::new(),
            worker: None,
            orchestrator: false,
            branch: None,
            attempts: 0,
            tokens: 0,
            depends_on: vec![],
            consequences: None,
            accepted: false,
            project: "/p".into(),
            created_at: id,
            external_id: None,
            blockers: vec![],
            frames: vec![],
            design_checked: false,
            sent_back: false,
            persona: None,
            pack_id: None,
            bundle: false,
            model: None,
            agent: None,
            queue_place: None,
            issue: None,
            person: None,
            public_spec: false,
            draft: false,
            answer: None,
            part_of: None,
        part_pos: None,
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
        c.follow_board();
        hub.card_changed(card(1, Lane::Inbox, false));
        hub.card_changed(card(2, Lane::Inbox, false));
        hub.card_changed(card(1, Lane::Building, false));
        hub.flush(5);
        let got = c.poll();
        let kinds: Vec<_> = got.iter().map(|e| e.event.kind()).collect();
        assert_eq!(kinds, ["card_changed", "card_changed", "board_version"]);
        assert!(got.windows(2).all(|w| w[0].seq + 1 == w[1].seq));
        let Event::CardChanged { card: c1 } = &got[0].event else { panic!() };
        assert_eq!((c1.id, c1.lane), (1, Lane::Building), "the last change of a card wins");
        hub.flush(6);
        assert_eq!(c.poll().len(), 0, "an empty flush emits nothing");
    }

    /// Card #1198: the board's client reads only while the board draws, and its queue grew for as long as the app was open.
    #[test]
    fn a_client_that_stops_reading_keeps_a_capped_queue_and_loses_nothing() {
        let hub = Hub::default();
        let mut c = hub.connect_in_process();
        c.follow_board();
        let cid = c.client_id();
        let mut mirror = BoardMirror::default();
        mirror.fetch_sent(RequestId(1));
        let first = BoardSnapshotReply { version: 1, cards: vec![card(1, Lane::Inbox, false)] };
        hub.reply(cid, RequestId(1), Ok(first.into()), 0);
        hub.settings_changed(None, SettingsValues::gate(false));
        hub.tell(cid, Event::StreamCredit { stream: 7, bytes: 64 }, 0);
        for i in 0..10_000 {
            hub.card_changed(card(1, if i % 2 == 0 { Lane::Building } else { Lane::Done }, false));
            hub.flush(i);
        }
        let waiting = hub.lock().clients[&cid].out.len();
        assert!(waiting <= OUT_CAP + 3, "{waiting} envelopes wait for a client that does not read");
        let got = c.poll();
        assert!(got.windows(2).all(|w| w[0].seq < w[1].seq), "still in order");
        let count = |k: &str| got.iter().filter(|e| e.event.kind() == k).count();
        assert_eq!((count("result"), count("settings_changed"), count("stream_credit"), count("resync")), (1, 1, 1, 1), "what a resync does not cover stays");
        for env in got {
            mirror.apply(env);
        }
        assert!(mirror.needs_fetch(), "the client asks for the board again");
        // Caught up: the next changes arrive as they are.
        hub.card_changed(card(1, Lane::Inbox, false));
        hub.flush(1);
        assert_eq!(c.poll().iter().map(|e| e.event.kind()).collect::<Vec<_>>(), ["card_changed", "board_version"]);
    }

    #[test]
    fn mirror_orders_urgent_first_then_oldest() {
        let mut m = BoardMirror::default();
        let env = |event| Envelope { v: PROTOCOL, seq: 1, ts: 0, event };
        m.apply(env(Event::CardChanged { card: card(3, Lane::Inbox, false) }));
        m.apply(env(Event::CardChanged { card: card(1, Lane::Inbox, false) }));
        m.apply(env(Event::CardChanged { card: card(2, Lane::Inbox, true) }));
        let ids: Vec<_> = m.project("/p").iter().map(|c| c.id).collect();
        assert_eq!(ids, [2, 1, 3]);
        assert!(m.project("/other").is_empty());
    }

    #[test]
    fn resync_asks_for_a_new_snapshot() {
        let mut m = BoardMirror::default();
        m.fetch_sent(RequestId(1));
        m.apply(Envelope { v: PROTOCOL, seq: 1, ts: 0, event: Event::Reply { id: RequestId(1), reply: BoardSnapshotReply { version: 1, cards: vec![card(1, Lane::Inbox, false)] }.into() } });
        assert!(m.loaded() && !m.needs_fetch());
        m.apply(Envelope { v: PROTOCOL, seq: 2, ts: 0, event: Event::Resync { head_seq: 2 } });
        assert!(m.needs_fetch());
    }
}
