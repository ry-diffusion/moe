//! A whole conversation goes to another computer (MOE-1610, ADR 0238, docs/state-machines/move.md): the steps of each side, and the lock
//! that keeps both from answering. The window leads, and takes the package and the proofs from one Host to the other.

use moe_db::moves::{self, IN, Move, OUT};
use moe_proto::Command;

use crate::host::Host;
use crate::session::Session;

/// What holds a conversation still.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// It is being made ready to go. It goes, or it is given up.
    Leaving,
    /// It goes on in another computer. Here it is only read.
    Moved,
    /// It arrived, and the computer it came from did not say yet that it stopped.
    Waiting,
}

impl Lock {
    /// For who asked something of it.
    pub fn why(self) -> &'static str {
        match self {
            Lock::Leaving => "the conversation is going to another computer: finish that, or give it up",
            Lock::Moved => "the conversation goes on in another computer",
            Lock::Waiting => "the conversation came from another computer, which did not hand it over yet",
        }
    }
}

/// The lock a side of a move puts on its conversation.
fn lock_of(m: &Move) -> Option<Lock> {
    match (m.side.as_str(), m.state.as_str()) {
        (OUT, moves::PACKING | moves::PACKED) => Some(Lock::Leaving),
        (OUT, moves::UNDONE) | (IN, moves::OPEN | moves::UNDONE) => None,
        (OUT, _) => Some(Lock::Moved),
        // A state this Moe does not know answers nobody.
        _ => Some(Lock::Waiting),
    }
}

/// Locks the conversations as their moves say. One that arrived and left again is held by whichever holds it.
pub(crate) fn lock<'a>(sessions: impl Iterator<Item = &'a mut Session>, rows: &[Move]) {
    for s in sessions {
        s.moving = rows.iter().filter(|m| m.session_key == s.key).find_map(lock_of);
    }
}

#[derive(Default)]
pub struct State {}

impl Host {
    /// The lock on the conversation `cmd` would change or talk to.
    pub(crate) fn lock_of(&self, cmd: &Command) -> Option<Lock> {
        let of = |key: &String| self.resolve_session(key, None).ok().and_then(|id| self.session(id)).and_then(|s| s.moving);
        match cmd {
            Command::DeleteSessions { session_ids } => session_ids.iter().find_map(of),
            Command::Send { session_id, .. }
            | Command::Steer { session_id, .. }
            | Command::PromoteOrchestrator { session_id, .. }
            | Command::RewindSession { session_id, .. }
            | Command::RetryMessage { session_id, .. }
            | Command::ActOnQueued { session_id, .. }
            | Command::SetSessionModel { session_id, .. }
            | Command::SetPermMode { session_id, .. }
            | Command::SetContract { session_id, .. }
            | Command::ClearSession { session_id }
            | Command::SendSuggestion { session_id, .. }
            | Command::AnswerPlan { session_id, .. }
            | Command::WakeSession { session_id }
            | Command::MigrateSession { session_id, .. }
            | Command::ReviewChanges { session_id, .. }
            | Command::RunTask { session_id, .. } => of(session_id),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use moe_acp::AgentKind;
    use moe_core::Level;

    use super::*;

    fn host(lock: Option<Lock>) -> Host {
        let mut h = Host::new();
        let mut s = Session::new(1, AgentKind::Claude, "/nowhere".into(), Level::Off);
        s.key = "moving-1610".into();
        s.moving = lock;
        s.t.push_user("paint the door".into(), vec![]);
        h.sessions.push(s);
        h
    }

    #[test]
    fn each_state_of_a_move_holds_what_the_table_says() {
        let of = |side: &str, state: &str| lock_of(&Move { side: side.into(), state: state.into(), ..Move::default() });
        for (side, state, want) in [
            (OUT, moves::PACKING, Some(Lock::Leaving)),
            (OUT, moves::PACKED, Some(Lock::Leaving)),
            (OUT, moves::MOVED, Some(Lock::Moved)),
            (OUT, moves::SETTLED, Some(Lock::Moved)),
            (OUT, moves::UNDONE, None),
            (IN, moves::ARRIVING, Some(Lock::Waiting)),
            (IN, moves::WAITING, Some(Lock::Waiting)),
            (IN, moves::OPEN, None),
            (IN, moves::UNDONE, None),
            (OUT, "of a newer Moe", Some(Lock::Moved)),
            (IN, "of a newer Moe", Some(Lock::Waiting)),
        ] {
            assert_eq!(of(side, state), want, "{side} {state}");
        }
    }

    #[test]
    fn a_locked_conversation_is_not_talked_to_nor_changed() {
        for lock in [Lock::Leaving, Lock::Moved, Lock::Waiting] {
            let mut h = host(Some(lock));
            assert!(!h.connect_allowed(1), "{lock:?}");
            assert!(h.begin_reattach(1).is_none());
            h.send_system(1, "a note".into(), "note");
            let s = h.session(1).unwrap();
            assert_eq!((s.t.items.len(), s.queued.len(), s.running, s.connecting), (1, 1, false, false), "a note waits: {lock:?}");
            assert!(s.flush_blocked());
            assert!(!h.clear_session(1));
            assert!(h.rewind_session(1, 0).is_none());
            assert!(h.delete_sessions(vec![1]).ids.is_empty());
            h.migrate_session(1, AgentKind::Codex, None, None);
            let s = h.session(1).unwrap();
            assert_eq!((s.agent, s.t.items.len()), (AgentKind::Claude, 1));
            let out = crate::relay::Outbound { from: None, user: true, to: 1, msg: "hi".into(), images: vec![], files: vec![], priority: "next".into(), how: crate::mcp_rules::Delivery::Send, sender: String::new() };
            assert_eq!(h.deliver_planned(out, true).unwrap_err(), lock.why());
            let send = Command::Send { session_id: "moving-1610".into(), message: "m".into(), priority: None, images: vec![], files: vec![], uploads: vec![] };
            assert_eq!(h.lock_of(&send), Some(lock));
            assert_eq!(h.lock_of(&Command::DeleteSessions { session_ids: vec!["moving-1610".into()] }), Some(lock));
            assert_eq!(h.lock_of(&Command::GetSessionDigest { session_id: "moving-1610".into() }), None, "it is read");
        }
        let mut h = host(None);
        assert!(h.session(1).unwrap().can_send() && h.connect_allowed(1));
        assert_eq!(h.delete_sessions(vec![1]).ids.len(), 1);
    }
}
