use std::path::Path;
use std::time::{Duration, Instant};

use moe_proto::{ErrorCode, ProtoError, Reason};

use crate::edit::{Assign, SessionEdit};
use crate::host::Host;
use super::notices::{self, Routine};

/// What makes a session its project's orchestrator. `brief`, the instructions, rides on the next message.
pub fn coordinator_role(title: String, model: Option<String>, brief: Option<String>) -> Assign {
    Assign { role: Some("coordinator"), title: Some(title), level: Some(moe_core::Level::Off), model, brief, ..Default::default() }
}

impl Host {
    /// The project's coordinator, or a new one (card #1124). Nothing is sent to it: the user's first message carries the instructions.
    pub fn start_coordinator(&mut self, project: &Path, branch: Option<String>) -> Result<u64, ProtoError> {
        if super::is_worker_worktree(project) {
            return Err(crate::client_write::worker_worktree());
        }
        if let Some(id) = self.coordinator(project) {
            return Ok(id);
        }
        let runs = self.role_runs(Some(project), super::picks::Role::Orchestrator, self.new_session.agent);
        let id = self.create_background_session(runs.agent, project.to_path_buf(), None, branch);
        self.make_coordinator(id, project, runs.model);
        tracing::info!(id, project = %project.display(), "orchestrator started");
        Ok(id)
    }

    /// Makes a chat its project's orchestrator, keeping its conversation. With `replace`, the one there is is stopped and archived first.
    pub fn promote_to_coordinator(&mut self, id: u64, replace: bool) -> Result<(), ProtoError> {
        let Some(s) = self.session(id) else { return Err(ProtoError::because(ErrorCode::NotFound, Reason::SessionNotFound, "no such session")) };
        if s.role != "chat" {
            return Err(ProtoError::because(ErrorCode::Conflict, Reason::NotAChat, "only a chat becomes the orchestrator"));
        }
        let project = s.cwd.clone();
        if super::is_worker_worktree(&project) {
            return Err(crate::client_write::worker_worktree());
        }
        if self.coordinator(&project).is_some() {
            if !replace {
                return Err(ProtoError::because(ErrorCode::Conflict, Reason::OrchestratorExists, "the project already has an orchestrator"));
            }
            self.stop_coordinator(&project);
        }
        self.make_coordinator(id, &project, None);
        tracing::info!(id, project = %project.display(), "session promoted to orchestrator");
        Ok(())
    }

    fn make_coordinator(&mut self, id: u64, project: &Path, model: Option<String>) {
        let board = super::cards_json(&super::board_cards(project), &self.sessions);
        let brief = super::coordinator_prompt(project, &board);
        self.edit(id, SessionEdit::Assign(coordinator_role(self.i18n.t("orchestrator"), model, Some(brief))));
        self.save(id);
    }

    /// Switches the orchestrator off: its session is stopped and archived; workers already running keep their cards until they finish.
    pub fn stop_coordinator(&mut self, project: &Path) {
        let Some(cid) = self.coordinator(project) else { return };
        self.edit(cid, SessionEdit::HaltAndArchive);
        self.forget_coordinator(cid);
        self.save(cid);
        tracing::info!(project = %project.display(), cid, "orchestrator stopped");
    }

    /// The project's coordinator session, if the orchestrator is on.
    pub fn coordinator(&self, project: &Path) -> Option<u64> {
        self.sessions.iter().find(|s| s.role == "coordinator" && s.cwd == project && !s.archived).map(|s| s.id)
    }

    /// Queues a notice for coordinator `cid`; urgent ones go first. A waking notice carries the routine ones
    /// held back so far (ADR 0038). The queue is saved before the caller flushes it.
    pub fn queue_notice(&mut self, cid: u64, text: String, urgent: bool) {
        let q = self.coord_queue.entry(cid).or_default();
        if let Some((_, items)) = self.coord_later.remove(&cid) {
            q.push(notices::digest(&items));
        }
        // The same text still waiting is not queued twice (card #694): the coordinator reads one copy.
        let text = if urgent { format!("URGENT: {text}") } else { text };
        if q.contains(&text) {
            tracing::debug!("coordinator notice already queued; not repeated");
        } else if urgent {
            q.insert(0, text);
        } else {
            q.push(text);
        }
        self.persist_pending();
    }

    /// Holds a routine event for the digest. `true` when it is the first one held: the caller starts the delay timer.
    pub fn hold_routine(&mut self, cid: u64, key: String, line: String) -> bool {
        let (_, items) = self.coord_later.entry(cid).or_insert_with(|| (Instant::now(), vec![]));
        let first = items.is_empty();
        items.push(Routine { key, line });
        self.persist_pending();
        first
    }

    /// The digest delay ran out: the digest joins the queue and `true` says to flush. A digest sent meanwhile
    /// restarted the clock, so a stale timer does nothing.
    pub fn routine_due(&mut self, cid: u64, delay: Duration) -> bool {
        let Some((since, items)) = self.coord_later.get(&cid) else { return false };
        if since.elapsed() < delay {
            return false;
        }
        let d = notices::digest(items);
        self.coord_later.remove(&cid);
        self.coord_queue.entry(cid).or_default().push(d);
        self.persist_pending();
        true
    }

    /// The notices ready to go out now as one `[moe]` text, in queue order, when the coordinator is idle. The queue is
    /// emptied here; the caller saves the session and calls [`Host::persist_pending`] after the hand-over (a crash
    /// before that keeps the notes stored).
    pub fn take_notices(&mut self, cid: u64) -> Option<String> {
        // Idle means no turn, connect or reattach in flight and a transcript to write into. A coordinator that is still reattaching
        // to its held agent has no client yet: a notice taken now would be buffered and the Host would start a second connect.
        // It stays queued (and stored) until the link lands, which flushes it (ADR 0066).
        if !self.sessions.iter().any(|s| s.id == cid && !s.turn_active() && s.can_send()) {
            return None;
        }
        let notes = self.coord_queue.remove(&cid).unwrap_or_default();
        if notes.is_empty() {
            return None;
        }
        tracing::info!(cid, n = notes.len(), "coordinator notified");
        Some(notes.into_iter().map(|n| format!("[moe] {n}")).collect::<Vec<_>>().join("\n"))
    }

    /// Tells the project's coordinator something (card #512, whole on the actor): queued, then flushed when it is idle. Urgent first.
    pub fn notify_coordinator(&mut self, project: &Path, text: String, urgent: bool) {
        let Some(cid) = self.coordinator(project) else {
            tracing::debug!(project = %project.display(), urgent, "coordinator notice dropped: the project has no live coordinator");
            return;
        };
        self.queue_notice(cid, text, urgent);
        self.flush_coordinator(cid);
    }

    /// Holds a routine event for the digest instead of waking the coordinator. It goes out with the next waking notice, or alone after the
    /// project's delay (a timer on the runtime). Batching off: wakes at once.
    pub fn note_routine(&mut self, project: &Path, key: String, line: String, full: String) {
        let Some(cid) = self.coordinator(project) else {
            tracing::debug!(project = %project.display(), key, "routine notice dropped: the project has no live coordinator");
            return;
        };
        let delay = match notices::route(notices::batch_delay(project), full) {
            Ok(d) => d,
            Err(full) => return self.notify_coordinator(project, full, false),
        };
        if self.hold_routine(cid, key, line)
            && let Some(me) = self.mailbox.clone()
        {
            self.runtime.after(delay, move || me.post_named("flush_routine", move |h| h.flush_routine(cid, delay))).detach();
        }
    }

    /// The digest delay ran out: send it alone. A digest sent meanwhile restarted the clock, so a stale timer does nothing.
    pub fn flush_routine(&mut self, cid: u64, delay: Duration) {
        if self.routine_due(cid, delay) {
            self.flush_coordinator(cid);
        }
    }

    /// Sends the queued `[moe]` notes once the coordinator is idle. Cleared only after the hand-over: a crash before it keeps them stored.
    pub fn flush_coordinator(&mut self, cid: u64) {
        let Some(text) = self.take_notices(cid) else { return };
        self.send_system(cid, text, "note");
        self.save(cid);
        self.persist_pending();
    }

    /// After a restart: sends what the coordinators had waiting in their queues (restored from `pending_queues`).
    pub fn flush_restored_coordinators(&mut self) {
        self.archive_project_children();
        self.ensure_hub();
        let coords: Vec<u64> = self.coord_queue.keys().copied().collect();
        for cid in coords {
            self.flush_coordinator(cid);
        }
    }

    /// The orchestrator was switched off: nothing queued for it stays.
    pub fn forget_coordinator(&mut self, cid: u64) {
        self.coord_queue.remove(&cid);
        self.coord_later.remove(&cid);
        self.drop_chat_asks(cid);
        self.persist_pending();
    }
}





/// What a session owes once its idle compaction ends.
#[derive(Debug, PartialEq, Eq)]
pub enum CompactionFollowup {
    /// Coordinator: notices queued during the compaction wait are sent now.
    FlushNotices,
    /// Worker: finished agents are stopped (skipped by the compaction branch of `turn_done`).
    StopFinished,
    Nothing,
}

pub fn compaction_followup(role: &str) -> CompactionFollowup {
    match role {
        "coordinator" => CompactionFollowup::FlushNotices,
        "worker" => CompactionFollowup::StopFinished,
        _ => CompactionFollowup::Nothing,
    }
}


/// A worker turn ended on a card still being built: stop it once the token budget is spent.
pub fn budget_stops_worker(lane: &str, spent: i64, budget: Option<i64>) -> bool {
    lane == "building" && moe_core::budget::over_budget(spent, budget)
}



#[cfg(test)]
mod notice_tests {
    use super::*;
    use crate::host::tests::ONE_AT_A_TIME;
    use moe_acp::AgentKind;
    use moe_core::Level;

    fn host_with_coordinator() -> Host {
        let mut h = Host::new();
        let mut s = crate::session::Session::new(2, AgentKind::Claude, "/p".into(), Level::default());
        s.role = "coordinator".into();
        s.key = "coord".into();
        h.sessions = vec![s].into();
        h
    }

    /// Card #694: a notice with the same text as one still waiting is not queued again; other texts and kinds keep their order.
    #[test]
    fn an_identical_undelivered_notice_is_queued_once() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = host_with_coordinator();
        h.queue_notice(2, "a".into(), false);
        h.queue_notice(2, "a".into(), false);
        h.queue_notice(2, "b".into(), false);
        h.queue_notice(2, "u".into(), true);
        h.queue_notice(2, "u".into(), true);
        h.queue_notice(2, "a".into(), false);
        assert_eq!(h.coord_queue[&2], vec!["URGENT: u", "a", "b"]);
    }

    #[test]
    fn urgent_notices_jump_the_queue_and_the_rest_keep_their_order() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = host_with_coordinator();
        h.queue_notice(2, "a".into(), false);
        h.queue_notice(2, "b".into(), false);
        h.queue_notice(2, "u1".into(), true);
        h.queue_notice(2, "u2".into(), true);
        h.queue_notice(2, "c".into(), false);
        assert_eq!(h.take_notices(2).as_deref(), Some("[moe] URGENT: u2\n[moe] URGENT: u1\n[moe] a\n[moe] b\n[moe] c"));
        assert_eq!(h.take_notices(2), None, "taken once");
    }

    #[test]
    fn a_waking_notice_carries_the_held_routines_before_itself() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = host_with_coordinator();
        assert!(h.hold_routine(2, "1".into(), "#1 → done".into()), "the first held starts the timer");
        assert!(!h.hold_routine(2, "2".into(), "#2 → ready".into()));
        h.queue_notice(2, "wake".into(), false);
        assert!(!h.coord_later.contains_key(&2));
        assert_eq!(h.take_notices(2).as_deref(), Some("[moe] Since the last notice: #1 → done, #2 → ready\n[moe] wake"));
    }

    #[test]
    fn the_digest_timer_sends_alone_and_a_stale_timer_does_nothing() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = host_with_coordinator();
        h.hold_routine(2, "1".into(), "#1 → done".into());
        assert!(!h.routine_due(2, Duration::from_secs(3600)), "the clock has not run out");
        assert!(!h.coord_queue.contains_key(&2));
        assert!(h.routine_due(2, Duration::ZERO));
        assert!(!h.routine_due(2, Duration::ZERO), "already sent");
        assert_eq!(h.take_notices(2).as_deref(), Some("[moe] Since the last notice: #1 → done"));
    }

    #[test]
    fn a_busy_coordinator_keeps_its_notices_and_switching_off_forgets_them() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = host_with_coordinator();
        h.sessions[0].running = true;
        h.queue_notice(2, "a".into(), false);
        assert_eq!(h.take_notices(2), None, "busy");
        assert_eq!(h.coord_queue[&2], ["a"], "still queued, and saved");
        crate::store::flush();
        assert!(crate::store::pending_json().contains("\"a\""));
        h.forget_coordinator(2);
        assert!(h.coord_queue.is_empty() && h.coord_later.is_empty());
        crate::store::flush();
        assert!(!crate::store::pending_json().contains("\"a\""));
    }

    #[test]
    fn the_coordinator_is_the_unarchived_one_of_the_project() {
        let mut h = host_with_coordinator();
        assert_eq!(h.coordinator(Path::new("/p")), Some(2));
        assert_eq!(h.coordinator(Path::new("/q")), None);
        h.sessions[0].archived = true;
        assert_eq!(h.coordinator(Path::new("/p")), None);
    }
}
