//! The message queue of a session, the host's half (card #450, ADR 0038): which queued message goes next, what a steer
//! or a change of steer does to the queue when the agent answers, and what the user's queue actions do. Nothing here
//! knows the composer or a toast: each result says what the shell must show (`Outcome`s), and the callbacks that
//! produce them are scoped to the connection that started them (ADR 0031/0033: `is_current(generation)`).

use std::sync::Arc;

use moe_acp::{AcpError, AgentKind, Client};
use moe_core::Img;
use serde_json::Value;

use crate::host::{Change, Host};
use crate::session::PendingMessage;

/// What the user does to a queued message.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QueueAction {
    Edit,
    TakeBack,
    SendNow,
    Remove,
}

impl QueueAction {
    /// Edit and take-back put the message back in the composer.
    pub fn restores(self) -> bool {
        matches!(self, Self::Edit | Self::TakeBack)
    }
}

/// The next thing a flush of the queue sends.
#[derive(Debug)]
pub enum Next {
    /// A buffered prompt (already blocks).
    Blocks(Vec<Value>),
    /// A system note (`migrate` handoff, notices) of kind `kind`.
    System { text: String, kind: String },
    /// A message of the user.
    User { text: String, images: Vec<Img>, files: Vec<moe_core::FileRef> },
}

/// A steer to send: the connection, the agent's session id and the content blocks.
pub struct SteerRequest {
    pub client: Arc<Client>,
    pub acp: String,
    pub blocks: Vec<Value>,
    pub generation: u64,
}

/// How a steer ended once the agent answered.
#[derive(Debug, PartialEq, Eq)]
pub enum SteerDone {
    /// The connection changed meanwhile (stopped, migrated) or the session is gone: ignore.
    Stale,
    /// The agent has it pending: a receipt will come as an event.
    Pending,
    /// Accepted or refused: the queue may move on.
    Settled,
}

/// What the user's action needs next.
pub enum QueuePlan {
    /// Nothing to do (no such message, or it is busy changing).
    Nothing,
    /// Ask the agent to change a message it already took (`now` = send it now). Answer with `finish_change`.
    ChangeSteer { client: Arc<Client>, acp: String, generation: u64, now: bool },
    /// Steer the message now (a running Claude takes it mid-turn).
    Steer,
    /// The message is first in line: cancel the running turn, which then flushes it.
    CancelTurn,
    /// The message is first in line and the agent is idle.
    Flush,
    /// Taken out of the queue; `Some` goes back to the composer.
    Removed(Option<PendingMessage>),
}

/// How a queue action ended, once the agent had its say.
pub enum QueueDone {
    /// No such message, one that is changing already, or a connection that changed meanwhile: nothing was done.
    Gone,
    /// Done. A `Some` goes back to the composer.
    Done(Option<PendingMessage>),
    /// The agent has the message and kept it.
    Refused { take_back: bool },
}

/// How a change of steer ended.
pub enum ChangeDone {
    Stale,
    /// The agent could not re-send it: it is an ordinary queued message again; flush.
    Resent,
    /// The agent applied it. A `Some` goes back to the composer; `flush` says to send the next one.
    Applied { restore: Option<PendingMessage>, flush: bool },
    /// The agent refused.
    Failed { take_back: bool },
}

impl Host {
    /// The oldest local message to send once the agent is idle; `None` when something holds the queue back
    /// (asleep, no transcript, a turn or connect in flight, a steer pending) or it is empty. The caller sends it,
    /// then saves the session and persists the queues (ADR 0038): the message leaves the queue here, so a crash
    /// before that keeps the old rows.
    pub fn next_queued(&mut self, sid: u64, asleep: bool) -> Option<Next> {
        if asleep {
            return None;
        }
        let s = self.session_mut(sid)?;
        if s.flush_blocked() {
            return None;
        }
        let handoff = s.queued.first().is_some_and(|m| m.system.as_deref() == Some("migrate"));
        if !handoff && let Some(blocks) = s.queue.pop_front() {
            return Some(Next::Blocks(blocks));
        }
        if s.queued.is_empty() {
            return None;
        }
        let m = s.queued.remove(0);
        Some(match m.system {
            Some(kind) => Next::System { text: m.text, kind },
            None => Next::User { text: m.text, images: m.images, files: m.files },
        })
    }

    /// Marks a queued message as steering and returns what to send; `blocks_of` builds the content (it needs the
    /// design references, which live in the shell).
    pub fn begin_steer(&mut self, sid: u64, mid: u64, blocks_of: impl FnOnce(&PendingMessage) -> Vec<Value>) -> Option<SteerRequest> {
        let s = self.session_mut(sid)?;
        let (client, acp) = (s.client.clone()?, s.acp_id.clone()?);
        let message = s.queued.iter_mut().find(|m| m.id == mid)?;
        message.steering = true;
        let blocks = blocks_of(message);
        Some(SteerRequest { client, acp, blocks, generation: s.connection.generation() })
    }

    /// The agent answered a steer.
    pub fn finish_steer(&mut self, sid: u64, generation: u64, mid: u64, reply: Result<Value, AcpError>) -> SteerDone {
        let Some(s) = self.session_mut(sid).filter(|s| s.connection.is_current(generation)) else { return SteerDone::Stale };
        match reply {
            Ok(v) if v["pending"] == true => return SteerDone::Pending,
            Ok(_) => s.accept_steer(mid),
            Err(e) => {
                tracing::warn!(sid, error = %e, "steer refused; the message waits for the next turn");
                if let Some(m) = s.queued.iter_mut().find(|m| m.id == mid) {
                    m.steering = false;
                    m.changing = false;
                }
            }
        }
        SteerDone::Settled
    }

    /// The user's action on queued message `mid`, whole: plans it, asks the agent when the agent has the message already, sends what comes
    /// next and saves the queues. `done` runs on the actor when it ended, for the screen that asked (the window, or a client's answer).
    pub fn queue_action(&mut self, sid: u64, mid: u64, action: QueueAction, done: impl FnOnce(&mut Host, QueueDone) + Send + 'static) {
        let restore = match self.plan_queue_action(sid, mid, action) {
            QueuePlan::Nothing => return done(self, QueueDone::Gone),
            QueuePlan::ChangeSteer { client, acp, generation, now } => {
                let Some(me) = self.mailbox.clone() else { return done(self, QueueDone::Gone) };
                let rx = client.change_steer(&acp, mid, now);
                self.runtime
                    .spawn(async move {
                        let reply = moe_acp::flat(rx.await);
                        me.post_named("steer_changed", move |h| {
                            let out = h.steer_changed(sid, generation, mid, action, reply);
                            done(h, out);
                        });
                    })
                    .detach();
                self.persist_pending();
                return;
            }
            QueuePlan::Steer => {
                self.steer(sid, mid, true);
                None
            }
            QueuePlan::CancelTurn => {
                self.cancel_turn(sid);
                None
            }
            QueuePlan::Flush => {
                self.send_queued(sid);
                None
            }
            QueuePlan::Removed(restore) => restore,
        };
        self.persist_pending();
        done(self, QueueDone::Done(restore));
    }

    fn steer_changed(&mut self, sid: u64, generation: u64, mid: u64, action: QueueAction, reply: Result<Value, AcpError>) -> QueueDone {
        let (out, flush) = match self.finish_change(sid, generation, mid, action, reply) {
            ChangeDone::Stale => return QueueDone::Gone,
            ChangeDone::Resent => (QueueDone::Done(None), true),
            ChangeDone::Applied { restore, flush } => (QueueDone::Done(restore), flush),
            ChangeDone::Failed { take_back } => (QueueDone::Refused { take_back }, false),
        };
        if flush {
            self.send_queued(sid);
        }
        self.persist_pending();
        out
    }

    /// What a queue action needs. Removes or reorders in place; the caller persists the queues afterwards
    /// (except for `Nothing` and an unanswerable `ChangeSteer`, which changed nothing).
    pub fn plan_queue_action(&mut self, sid: u64, mid: u64, action: QueueAction) -> QueuePlan {
        let Some(s) = self.session_mut(sid) else { return QueuePlan::Nothing };
        let Some(idx) = s.queued.iter().position(|m| m.id == mid && !m.changing) else { return QueuePlan::Nothing };
        if s.queued[idx].steering {
            let (Some(client), Some(acp)) = (s.client.clone(), s.acp_id.clone()) else { return QueuePlan::Nothing };
            s.queued[idx].changing = true;
            return QueuePlan::ChangeSteer { client, acp, generation: s.connection.generation(), now: action == QueueAction::SendNow };
        }
        if action == QueueAction::SendNow {
            if s.running && s.agent == AgentKind::Claude {
                return QueuePlan::Steer;
            }
            let message = s.queued.remove(idx);
            s.queued.insert(0, message);
            return if s.running { QueuePlan::CancelTurn } else { QueuePlan::Flush };
        }
        let message = s.queued.remove(idx);
        QueuePlan::Removed(action.restores().then_some(message))
    }

    /// The agent answered a change of steer.
    pub fn finish_change(&mut self, sid: u64, generation: u64, mid: u64, action: QueueAction, reply: Result<Value, AcpError>) -> ChangeDone {
        let Some(s) = self.session_mut(sid).filter(|s| s.connection.is_current(generation)) else { return ChangeDone::Stale };
        let Some(idx) = s.queued.iter().position(|m| m.id == mid) else { return ChangeDone::Stale };
        s.queued[idx].changing = false;
        match reply {
            Ok(v) if v["resendFailed"].is_string() => {
                s.queued[idx].steering = false;
                ChangeDone::Resent
            }
            Ok(v) if v["applied"] == true => {
                if action == QueueAction::SendNow {
                    // Still queued on the agent's side; it goes out with the turn.
                    return ChangeDone::Applied { restore: None, flush: false };
                }
                let message = s.queued.remove(idx);
                ChangeDone::Applied { restore: action.restores().then_some(message), flush: true }
            }
            _ => {
                let take_back = action == QueueAction::TakeBack;
                s.queued[idx].take_back_failed = take_back;
                ChangeDone::Failed { take_back }
            }
        }
    }

    /// Tells the listeners the queue changed (the shell repaints).
    pub fn queue_changed(&mut self) {
        self.persist_pending();
        self.changes.notify(Change::Frame);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::session::Session;

    fn host_with(queued: &[(&str, Option<&str>)]) -> Host {
        let mut h = Host::new();
        let mut s = Session::new(1, AgentKind::Claude, "/tmp".into(), moe_core::Level::default());
        s.key = "q450".into();
        s.queued = queued.iter().map(|(t, sys)| PendingMessage::new((*t).into(), vec![], *sys)).collect();
        h.sessions.push(s);
        h
    }

    #[test]
    fn the_queue_flushes_in_order_and_holds_back_for_the_reasons_it_always_did() {
        let mut h = host_with(&[("one", None), ("note", Some("notice")), ("three", None)]);
        h.sessions[0].queue.push_back(vec![json!({"type": "text", "text": "p"})]);
        assert!(h.next_queued(1, true).is_none(), "asleep");
        h.sessions[0].running = true;
        assert!(h.next_queued(1, false).is_none(), "a turn is running");
        h.sessions[0].running = false;
        // A buffered prompt goes before local messages.
        assert!(matches!(h.next_queued(1, false), Some(Next::Blocks(_))));
        assert!(matches!(h.next_queued(1, false), Some(Next::User { ref text, .. }) if text == "one"));
        assert!(matches!(h.next_queued(1, false), Some(Next::System { ref kind, .. }) if kind == "notice"));
        assert!(matches!(h.next_queued(1, false), Some(Next::User { ref text, .. }) if text == "three"));
        assert!(h.next_queued(1, false).is_none());
    }

    #[test]
    fn a_migrate_handoff_goes_before_a_buffered_prompt() {
        let mut h = host_with(&[("handoff", Some("migrate"))]);
        h.sessions[0].queue.push_back(vec![json!({"type": "text", "text": "p"})]);
        assert!(matches!(h.next_queued(1, false), Some(Next::System { ref kind, .. }) if kind == "migrate"));
        assert!(matches!(h.next_queued(1, false), Some(Next::Blocks(_))));
    }

    #[test]
    fn a_pending_steer_blocks_the_flush_and_a_stale_answer_is_ignored() {
        let mut h = host_with(&[("a", None)]);
        let mid = h.sessions[0].queued[0].id;
        h.sessions[0].queued[0].steering = true;
        assert!(h.next_queued(1, false).is_none(), "steering holds the queue");
        // An answer scoped to a connection that was replaced does nothing (ADR 0031/0033).
        let old = h.sessions[0].connection.generation();
        h.sessions[0].connection.advance();
        assert_eq!(h.finish_steer(1, old, mid, Ok(json!({}))), SteerDone::Stale);
        assert!(h.sessions[0].queued[0].steering);
        let now = h.sessions[0].connection.generation();
        assert_eq!(h.finish_steer(1, now, mid, Ok(json!({"pending": true}))), SteerDone::Pending);
        assert!(h.sessions[0].queued[0].steering, "pending: the receipt comes later");
        assert_eq!(h.finish_steer(1, now, mid, Err(AcpError::Exited)), SteerDone::Settled);
        assert!(!h.sessions[0].queued[0].steering, "refused: back to an ordinary queued message");
        h.sessions[0].queued[0].steering = true;
        assert_eq!(h.finish_steer(1, now, mid, Ok(json!({}))), SteerDone::Settled);
        assert!(h.sessions[0].queued.is_empty(), "accepted: it is in the transcript now");
        assert_eq!(h.sessions[0].t.items.len(), 1);
    }

    #[test]
    fn queue_actions_on_a_message_the_agent_has_not_taken() {
        let mut h = host_with(&[("a", None), ("b", None), ("c", None)]);
        let ids: Vec<u64> = h.sessions[0].queued.iter().map(|m| m.id).collect();
        // Edit puts it back to the composer; remove drops it.
        assert!(matches!(h.plan_queue_action(1, ids[0], QueueAction::Edit), QueuePlan::Removed(Some(m)) if m.text == "a"));
        assert!(matches!(h.plan_queue_action(1, ids[1], QueueAction::Remove), QueuePlan::Removed(None)));
        assert!(matches!(h.plan_queue_action(1, ids[1], QueueAction::Remove), QueuePlan::Nothing), "already gone");
        // Send now: idle flushes it first, a running non-Claude agent is cancelled first, a running Claude is steered.
        assert!(matches!(h.plan_queue_action(1, ids[2], QueueAction::SendNow), QueuePlan::Flush));
        h.sessions[0].running = true;
        assert!(matches!(h.plan_queue_action(1, ids[2], QueueAction::SendNow), QueuePlan::Steer));
        h.sessions[0].agent = AgentKind::Codex;
        assert!(matches!(h.plan_queue_action(1, ids[2], QueueAction::SendNow), QueuePlan::CancelTurn));
        assert_eq!(h.sessions[0].queued[0].id, ids[2]);
    }

    #[test]
    fn changing_a_steered_message_needs_the_agent_and_is_scoped_to_the_connection() {
        let mut h = host_with(&[("a", None)]);
        let mid = h.sessions[0].queued[0].id;
        h.sessions[0].queued[0].steering = true;
        assert!(matches!(h.plan_queue_action(1, mid, QueueAction::TakeBack), QueuePlan::Nothing), "no connection: nothing to ask");
        assert!(!h.sessions[0].queued[0].changing);
        let g = h.sessions[0].connection.generation();
        h.sessions[0].queued[0].changing = true;
        assert!(matches!(h.finish_change(1, g + 1, mid, QueueAction::TakeBack, Ok(json!({"applied": true}))), ChangeDone::Stale));
        assert!(matches!(h.finish_change(1, g, mid, QueueAction::TakeBack, Err(AcpError::Exited)), ChangeDone::Failed { take_back: true }));
        assert!(h.sessions[0].queued[0].take_back_failed && !h.sessions[0].queued[0].changing);
        assert!(matches!(h.finish_change(1, g, mid, QueueAction::TakeBack, Ok(json!({"applied": true}))), ChangeDone::Applied { restore: Some(_), flush: true }));
        assert!(h.sessions[0].queued.is_empty());
    }

    /// Card #1150: what the screen that asked hears when the agent had the message already.
    #[test]
    fn the_agents_answer_to_a_change_reaches_who_asked() {
        let mut h = host_with(&[("a", None)]);
        let mid = h.sessions[0].queued[0].id;
        let g = h.sessions[0].connection.generation();
        assert!(matches!(h.steer_changed(1, g + 1, mid, QueueAction::Edit, Ok(json!({"applied": true}))), QueueDone::Gone), "an older connection");
        assert!(matches!(h.steer_changed(1, g, mid, QueueAction::Edit, Err(AcpError::Exited)), QueueDone::Refused { take_back: false }));
        assert!(matches!(h.steer_changed(1, g, mid, QueueAction::Edit, Ok(json!({"applied": true}))), QueueDone::Done(Some(m)) if m.text == "a"));
    }
}
