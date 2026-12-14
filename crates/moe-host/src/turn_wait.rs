//! The end of a turn waits for the last chunks of the answer (card #650).
//!
//! The reader of an agent puts its `session/update`s on a channel and resolves the `session/prompt` reply right after, in order. The
//! events then travel through the shell one at a time while the reply is posted straight to the actor, so the end of the turn could be
//! recorded before the last chunks, and a notice written in between split the answer in two. The Client counts the events it put on the
//! channel; the Host counts the ones it took on the current connection. A result that arrives with events still missing is held until the
//! last one is taken, or until [`EVENT_WAIT`] passes so a shell that stopped consuming never keeps a turn open. A cancelled turn, an
//! error and a stale connection never wait. Nothing here is persisted or sent over the protocol.

use std::collections::HashMap;
use std::time::Duration;

use moe_acp::AcpError;
use serde_json::Value;

use crate::connect::is_current_connection;
use crate::host::Host;

/// The longest a turn's end waits for the events the reader dispatched before the reply.
pub const EVENT_WAIT: Duration = Duration::from_secs(2);

struct Held {
    generation: u64,
    expected: u64,
    result: Result<Value, AcpError>,
    token: u64,
}

pub struct TurnWait {
    /// `(generation, events taken)` per session: restarts when the connection changes (connect, reattach, handoff).
    taken: HashMap<u64, (u64, u64)>,
    held: HashMap<u64, Held>,
    next_token: u64,
    /// How long a held result waits; a field so tests can shorten it.
    pub wait: Duration,
}

impl Default for TurnWait {
    fn default() -> Self {
        Self { taken: HashMap::new(), held: HashMap::new(), next_token: 0, wait: EVENT_WAIT }
    }
}

impl TurnWait {
    fn count(&mut self, sid: u64, generation: u64) -> u64 {
        let entry = self.taken.entry(sid).or_insert((generation, 0));
        if entry.0 != generation {
            *entry = (generation, 0);
        }
        entry.1
    }

    /// Forgets a held result (the turn is being closed by another path).
    pub fn drop_held(&mut self, sid: u64) {
        self.held.remove(&sid);
    }

    /// Whether a result is held for `sid` (tests).
    pub fn is_held(&self, sid: u64) -> bool {
        self.held.contains_key(&sid)
    }
}

impl Host {
    /// Events taken on the session's current connection (tests).
    pub fn turn_wait_taken(&self, sid: u64) -> u64 {
        self.turn_wait.taken.get(&sid).map_or(0, |e| e.1)
    }

    /// One more event of connection `generation` was taken and folded.
    pub(crate) fn event_taken(&mut self, sid: u64, generation: u64) {
        self.turn_wait.count(sid, generation);
        if let Some(e) = self.turn_wait.taken.get_mut(&sid) {
            e.1 += 1;
        }
        let ready = self.turn_wait.held.get(&sid).is_some_and(|h| h.generation == generation && self.turn_wait.taken[&sid].1 >= h.expected);
        if ready && let Some(h) = self.turn_wait.held.remove(&sid) {
            self.turn_ended(sid, h.result);
        }
    }

    /// The agent's reply to the prompt, with the number of events its reader had dispatched by then: closes the turn at once when the
    /// Host already took them all (or the result is a cancel or an error), else holds it for the missing ones.
    pub fn turn_result(&mut self, sid: u64, generation: u64, expected: u64, result: Result<Value, AcpError>) {
        let taken = self.turn_wait.count(sid, generation);
        let cancelled = result.as_ref().map_or(true, |v| v["stopReason"] == "cancelled");
        if cancelled || taken >= expected {
            self.turn_ended(sid, result);
            return;
        }
        let Some(me) = self.mailbox.clone() else {
            self.turn_ended(sid, result);
            return;
        };
        tracing::debug!(sid, taken, expected, "turn result waits for the last events");
        self.turn_wait.next_token += 1;
        let token = self.turn_wait.next_token;
        self.turn_wait.held.insert(sid, Held { generation, expected, result, token });
        let wait = self.turn_wait.wait;
        self.runtime
            .after(wait, move || {
                me.post_named("turn_events_late", move |h| h.turn_events_late(sid, token));
            })
            .detach();
    }

    /// The safety limit: the events never came, so the turn closes with what the Host has.
    fn turn_events_late(&mut self, sid: u64, token: u64) {
        if self.turn_wait.held.get(&sid).is_none_or(|h| h.token != token) {
            return;
        }
        let Some(h) = self.turn_wait.held.remove(&sid) else { return };
        if !is_current_connection(&self.sessions, sid, h.generation) {
            return;
        }
        tracing::warn!(sid, "the last events of the turn did not arrive in time; closing it");
        self.turn_ended(sid, h.result);
    }
}
