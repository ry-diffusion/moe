//! The one place the shell's session areas ask the Host for things that are not a session read or a `SessionEdit`
//! (card #503, ADR 0061). Every method is a named, typed call: the swap of the Host's owner (#502) replaces the body of
//! each with a Command on the mailbox, and no area file changes. The areas (connect, migrate, retry, load, read, write,
//! send, queue) never write `.host.`; the ratchet in `characterization/host_access.rs` keeps it so.

use moe_host::retry::TurnFailure;
use moe_host::retry_host::{RetryOutcome, RetrySend};

use super::Moe;

impl Moe {
    // ---- retry (card #458) ----
    pub(super) fn door_retry_turn_end(&mut self, sid: u64, failure: Option<&TurnFailure>, stopped: bool, now: i64) -> RetryOutcome {
        self.host.retry_turn_end(sid, failure, stopped, now)
    }

    /// Notes the tick; true when a booking is due now and no probe is running (the probe is then marked running).
    pub(super) fn door_retry_begin_probe(&mut self, now: i64) -> bool {
        self.host.retry_tick_seen(now);
        self.host.retry_next_due(now) == Some(0) && !std::mem::replace(&mut self.host.retry_probing, true)
    }

    pub(super) fn door_retry_pass(&mut self, now: i64, online: bool) -> Vec<RetrySend> {
        self.host.retry_probing = false;
        self.host.retry_pass(now, online)
    }
}
