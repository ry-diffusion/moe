//! The client side of the protocol (ADR 0049, phase 1.3: expand).
//!
//! A [`Client`] sends a [`Command`] and receives [`Envelope`]s. [`Transport::InProcess`] runs the
//! commands against this process's own domain code: no socket, no listener. The host half lives
//! in `app/read.rs` (`Moe::pump_in_process`); this module is plain data and has no GPUI.
//!
//! Cost rule: nothing here runs per frame unless a view asked for it. The host pushes cheap
//! change records into [`Hub`] only while somebody subscribed; delivery (sequence numbers,
//! envelopes, one `BoardVersion` per change set) happens when the consumer pulls, so a burst of
//! card edits is one batch and the UI thread is never notified more than it already is.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use moe_proto::{CardView, Command, Envelope, ErrorCode, Event, PROTOCOL};

/// Sends commands and receives events. Replies come back as `Event::Reply`/`Event::Error` with
/// the id `send` returned.
pub trait Client {
    /// Queues `cmd` and returns its id.
    fn send(&mut self, cmd: Command) -> String;
    /// Everything that arrived since the last call, oldest first.
    fn poll(&mut self) -> Vec<Envelope>;
}

/// How a client reaches a host. The WebSocket variant arrives with the daemon (ADR 0049, phase 2).
pub enum Transport {
    InProcess(InProcess),
}

impl Client for Transport {
    fn send(&mut self, cmd: Command) -> String {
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

/// What the host keeps between pumps. One per `Moe`.
#[derive(Default)]
struct Shared {
    seq: u64,
    next_id: u64,
    next_client: u64,
    /// (client, command id, command): who asked, so the reply goes back to that client only.
    inbox: VecDeque<(u64, String, Command)>,
    /// Every connected client: what it follows and what waits for it. Events go to the followers
    /// of their kind, a reply to the client that asked.
    clients: HashMap<u64, ClientState>,
    /// Cards that changed since the last pump; the last change of a card wins.
    cards: Vec<CardView>,
    /// A card disappeared or the diff is unknown: clients refetch.
    resync: bool,
    board_version: u64,
    /// Open board subscriptions. Zero means the host records nothing.
    board_subs: usize,
    /// Open session subscriptions. Zero means the host never diffs sessions.
    session_subs: usize,
    /// What the session followers were last told, by session key.
    seen: HashMap<String, SeenSession>,
}

#[derive(Default)]
struct ClientState {
    board: bool,
    sessions: bool,
    out: VecDeque<Envelope>,
}

/// Who an event is for.
#[derive(Clone, Copy)]
enum Audience {
    Board,
    Sessions,
}

impl Shared {
    fn emit(&mut self, ts: u64, event: Event, to: Audience) {
        self.seq += 1;
        let env = Envelope { v: PROTOCOL, seq: self.seq, ts, event };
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
    pub items: usize,
    pub last_item: Option<moe_proto::Item>,
    /// Permission requests the followers saw and nobody answered yet (their transcript indices).
    pub open_permissions: Vec<usize>,
}

/// The host's end: records changes and answers commands. Cheap to clone (a shared handle).
#[derive(Clone, Default)]
pub struct Hub(Rc<RefCell<Shared>>);

impl Hub {
    /// A client wired to this host with no subscription.
    pub fn connect(&self) -> Transport {
        let mut s = self.0.borrow_mut();
        s.next_client += 1;
        let cid = s.next_client;
        s.clients.insert(cid, ClientState::default());
        Transport::InProcess(InProcess { hub: self.clone(), cid, board: false, sessions: false })
    }

    /// True while a client follows the board; the host skips the change records otherwise.
    pub fn board_watched(&self) -> bool {
        self.0.borrow().board_subs > 0
    }

    /// Records a changed card for the next batch.
    pub fn card_changed(&self, card: CardView) {
        let mut s = self.0.borrow_mut();
        if s.board_subs == 0 {
            return;
        }
        match s.cards.iter_mut().find(|c| c.id == card.id) {
            Some(slot) => *slot = card,
            None => s.cards.push(card),
        }
    }

    /// Records that cards changed in a way events do not describe (a card left the board).
    pub fn board_resync(&self) {
        let mut s = self.0.borrow_mut();
        if s.board_subs > 0 {
            s.resync = true;
        }
    }

    /// Moves recorded changes into the outbox as one batch: a `CardChanged` per card and one
    /// `BoardVersion` (or a `Resync`). A no-op when nothing was recorded.
    pub fn flush(&self, ts: u64) {
        let mut s = self.0.borrow_mut();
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
    pub fn take_commands(&self) -> Vec<(u64, String, Command)> {
        self.0.borrow_mut().inbox.drain(..).collect()
    }

    /// Answers command `id` of client `cid`.
    pub fn reply(&self, cid: u64, id: String, result: Result<serde_json::Value, (ErrorCode, String)>, ts: u64) {
        let event = match result {
            Ok(data) => Event::Reply { id, data },
            Err((code, message)) => Event::Error { id: Some(id), code, message },
        };
        let mut s = self.0.borrow_mut();
        s.seq += 1;
        let env = Envelope { v: PROTOCOL, seq: s.seq, ts, event };
        if let Some(c) = s.clients.get_mut(&cid) {
            c.out.push_back(env);
        }
    }

    /// The board version a snapshot is taken at.
    pub fn board_version(&self) -> u64 {
        self.0.borrow().board_version
    }

    /// Nothing queued: the pump returns at once.
    pub fn idle(&self) -> bool {
        let s = self.0.borrow();
        s.inbox.is_empty() && s.cards.is_empty() && !s.resync && s.session_subs == 0
    }

    /// True while a client follows sessions: only then does the host diff them.
    pub fn sessions_watched(&self) -> bool {
        self.0.borrow().session_subs > 0
    }

    /// Lets the host compare sessions with what the followers were told. The closure returns the
    /// events for the changes it found; they go out as one batch.
    pub fn diff_sessions(&self, ts: u64, f: impl FnOnce(&mut HashMap<String, SeenSession>) -> Vec<Event>) {
        let mut s = self.0.borrow_mut();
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
    /// Starts recording board changes for this client. Idempotent.
    pub fn follow_board(&mut self) {
        if !self.board {
            self.board = true;
            let mut s = self.hub.0.borrow_mut();
            s.board_subs += 1;
            if let Some(c) = s.clients.get_mut(&self.cid) {
                c.board = true;
            }
        }
    }
}

impl InProcess {
    /// Starts telling this client about session changes. Idempotent.
    #[allow(dead_code)] // no screen follows sessions yet (the sidebar moves in a later card); the tests do
    pub fn follow_sessions(&mut self) {
        if !self.sessions {
            self.sessions = true;
            let mut s = self.hub.0.borrow_mut();
            s.session_subs += 1;
            if let Some(c) = s.clients.get_mut(&self.cid) {
                c.sessions = true;
            }
        }
    }
}

impl Drop for InProcess {
    fn drop(&mut self) {
        let mut s = self.hub.0.borrow_mut();
        s.clients.remove(&self.cid);
        if self.board {
            s.board_subs = s.board_subs.saturating_sub(1);
        }
        if self.sessions {
            s.session_subs = s.session_subs.saturating_sub(1);
            if s.session_subs == 0 {
                s.seen.clear();
            }
        }
    }
}

impl Client for InProcess {
    fn send(&mut self, cmd: Command) -> String {
        let mut s = self.hub.0.borrow_mut();
        s.next_id += 1;
        let id = format!("ip-{}", s.next_id);
        s.inbox.push_back((self.cid, id.clone(), cmd));
        id
    }
    fn poll(&mut self) -> Vec<Envelope> {
        self.hub.0.borrow_mut().clients.get_mut(&self.cid).map_or_default(|c| c.out.drain(..).collect())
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
    fetching: Option<String>,
    loaded: bool,
}

impl BoardMirror {
    /// True until the first snapshot arrives and after a `Resync`.
    pub fn needs_fetch(&self) -> bool {
        !self.loaded && self.fetching.is_none()
    }

    pub fn fetch_sent(&mut self, id: String) {
        self.fetching = Some(id);
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// Folds one envelope in. Returns true when the cards changed.
    pub fn apply(&mut self, env: Envelope) -> bool {
        match env.event {
            Event::Reply { id, data } if self.fetching.as_deref() == Some(id.as_str()) => {
                self.fetching = None;
                match serde_json::from_value::<Vec<CardView>>(data["cards"].clone()) {
                    Ok(cards) => {
                        self.cards = cards;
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
            Event::Error { id: Some(id), message, .. } if self.fetching.as_deref() == Some(id.as_str()) => {
                self.fetching = None;
                tracing::error!(%message, "board snapshot refused");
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

    /// The project's cards in the board's order (urgent first, then oldest first).
    pub fn project(&mut self, key: &str) -> Arc<Vec<CardView>> {
        if self.dirty {
            self.by_project.clear();
            self.dirty = false;
        }
        self.by_project.entry(key.to_string()).or_insert_with(|| Arc::new(self.cards.iter().filter(|c| c.project == key).cloned().collect())).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_proto::Lane;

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
        let Event::CardChanged { card: c1 } = &got[0].event else { panic!() };
        assert_eq!((c1.id, c1.lane), (1, Lane::Building), "the last change of a card wins");
        hub.flush(6);
        assert_eq!(c.poll().len(), 0, "an empty flush emits nothing");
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
        m.fetch_sent("a".into());
        m.apply(Envelope { v: PROTOCOL, seq: 1, ts: 0, event: Event::Reply { id: "a".into(), data: serde_json::json!({"cards": [card(1, Lane::Inbox, false)]}) } });
        assert!(m.loaded() && !m.needs_fetch());
        m.apply(Envelope { v: PROTOCOL, seq: 2, ts: 0, event: Event::Resync { head_seq: 2 } });
        assert!(m.needs_fetch());
    }
}
