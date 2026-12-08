use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::Context;
use moe_acp::AgentKind;
use moe_core::Item;

use crate::app::Moe;
use crate::store;
use super::{notices, is_worker_worktree, cards_json, effective_pick, project_pick, coordinator_prompt, LEASE, short};

/// What a session owes once its idle compaction ends.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CompactionFollowup {
    /// Coordinator: notices queued during the compaction wait are sent now.
    FlushNotices,
    /// Worker: finished agents are stopped (skipped by the compaction branch of `turn_done`).
    StopFinished,
    Nothing,
}

pub(crate) fn compaction_followup(role: &str) -> CompactionFollowup {
    match role {
        "coordinator" => CompactionFollowup::FlushNotices,
        "worker" => CompactionFollowup::StopFinished,
        _ => CompactionFollowup::Nothing,
    }
}

impl Moe {
    /// Switches the orchestrator on for a project (or opens its coordinator).
    pub fn start_orchestrator(&mut self, project: PathBuf, cx: &mut Context<Self>) -> Option<u64> {
        if is_worker_worktree(&project) {
            tracing::warn!(project = %project.display(), "no orchestrator for a worker's worktree");
            return None;
        }
        if let Some(id) = self.coordinator(&project) {
            self.select(id, cx);
            return Some(id);
        }
        let id = self.spawn_coordinator(project, None, cx);
        self.select(id, cx);
        Some(id)
    }

    /// Creates the project's coordinator without leaving the current view.
    fn spawn_coordinator(&mut self, project: PathBuf, request: Option<&str>, cx: &mut Context<Self>) -> u64 {
        let (current, board) = (self.current, self.board.clone());
        let board_now = cards_json(&Self::board_cards(&project), &self.sessions);
        // The project's (or global) main agent and model, if the user picked them.
        let agent = effective_pick(&project, "orch_agent").and_then(|c| AgentKind::from_code(&c)).unwrap_or(self.agent);
        let model = if project_pick(&project, "orch_agent").is_some() {
            project_pick(&project, "orch_model")
        } else {
            effective_pick(&project, "orch_model")
        };
        let id = self.create_session(agent, project.clone(), None, cx);
        let title = self.i18n.t("orchestrator");
        if let Some(s) = self.session_mut(id) {
            s.role = "coordinator".into();
            s.title = title;
            s.level = moe_core::Level::Off;
            if model.is_some() {
                s.model = model;
            }
        }
        self.save(id);
        tracing::info!(id, project = %project.display(), "orchestrator started");
        let instructions = coordinator_prompt(&project, &board_now);
        match request {
            // One message: the instructions ride ahead of the user's request (two prompts in
            // a row would start two turns); the transcript shows both, the request as a bubble.
            Some(r) => {
                if let Some(s) = self.session_mut(id) {
                    s.t.items.push(Item::User { text: instructions.clone(), images: vec![], at: moe_db::now() as u64, system: Some("orchestrator".into()) });
                    s.preamble = Some(instructions);
                }
                self.send_user(id, r.to_string(), vec![], cx);
            }
            // Opened from the sidebar: nothing is sent until the user writes; their first
            // message carries the instructions (no turn spent on a greeting).
            None => {
                if let Some(s) = self.session_mut(id) {
                    s.t.items.push(Item::User { text: instructions.clone(), images: vec![], at: moe_db::now() as u64, system: Some("orchestrator".into()) });
                    s.preamble = Some(instructions);
                }
            }
        }
        // create_session selects the new session; stay where the user was.
        self.current = current;
        self.board = board;
        cx.notify();
        id
    }

    /// Makes a chat session its project's orchestrator, keeping its conversation. A previous
    /// coordinator of the project is stopped and archived; the instructions ride on the next message.
    pub fn promote_to_orchestrator(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(project) = self.sessions.iter().find(|s| s.id == id && s.role == "chat").map(|s| s.cwd.clone()) else { return };
        if is_worker_worktree(&project) {
            tracing::warn!(project = %project.display(), "no orchestrator for a worker's worktree");
            return;
        }
        if self.coordinator(&project).is_some() {
            self.stop_orchestrator(&project, cx);
        }
        let instructions = coordinator_prompt(&project, &cards_json(&Self::board_cards(&project), &self.sessions));
        let title = self.i18n.t("orchestrator");
        let Some(s) = self.session_mut(id) else { return };
        s.role = "coordinator".into();
        s.title = title;
        s.level = moe_core::Level::Off;
        s.t.items.push(Item::User { text: instructions.clone(), images: vec![], at: moe_db::now() as u64, system: Some("orchestrator".into()) });
        s.preamble = Some(instructions);
        self.save(id);
        tracing::info!(id, project = %project.display(), "session promoted to orchestrator");
        self.board_changed(cx);
    }

    /// Switches the orchestrator off: its session is stopped and archived; workers already
    /// running keep their cards until they finish.
    pub fn stop_orchestrator(&mut self, project: &Path, cx: &mut Context<Self>) {
        let Some(cid) = self.coordinator(project) else { return };
        if let Some(s) = self.session_mut(cid) {
            crate::app::stop_agent(s);
            s.client = None;
            s.acp_id = None;
            s.running = false;
            s.archived = true;
        }
        self.coord_queue.remove(&cid);
        self.coord_later.remove(&cid);
        self.persist_pending();
        self.save(cid);
        tracing::info!(project = %project.display(), cid, "orchestrator stopped");
        self.board_changed(cx);
    }

    /// Tells the project's coordinator something; queued while it works, urgent first.
    pub fn notify_coordinator(&mut self, project: &Path, text: String, urgent: bool, cx: &mut Context<Self>) {
        let _g = crate::slow::guard("notify_coordinator");
        let Some(cid) = self.coordinator(project) else {
            tracing::debug!(project = %project.display(), urgent, "coordinator notice dropped: the project has no live coordinator");
            return;
        };
        let q = self.coord_queue.entry(cid).or_default();
        // A waking notice carries the routine ones held back so far.
        if let Some((_, items)) = self.coord_later.remove(&cid) {
            q.push(notices::digest(&items));
        }
        if urgent {
            q.insert(0, format!("URGENT: {text}"));
        } else {
            q.push(text);
        }
        self.persist_pending();
        self.flush_coordinator(cid, cx);
    }

    /// Holds a routine event for the digest instead of waking the coordinator. Goes out with the
    /// next waking notice, or alone after the project's delay. Batching off: wakes at once.
    pub fn note_routine(&mut self, project: &Path, key: String, line: String, full: String, cx: &mut Context<Self>) {
        let Some(cid) = self.coordinator(project) else {
            tracing::debug!(project = %project.display(), key, "routine notice dropped: the project has no live coordinator");
            return;
        };
        let delay = match notices::route(notices::batch_delay(project), full) {
            Ok(d) => d,
            Err(full) => return self.notify_coordinator(project, full, false, cx),
        };
        let (_, items) = self.coord_later.entry(cid).or_insert_with(|| (Instant::now(), vec![]));
        let first = items.is_empty();
        items.push(notices::Routine { key, line });
        self.persist_pending();
        if first {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                let _ = this.update(cx, |this, cx| this.flush_routine(cid, delay, cx));
            })
            .detach();
        }
    }

    /// The digest delay ran out: send it alone. A digest sent meanwhile restarted the clock, so a stale timer does nothing.
    fn flush_routine(&mut self, cid: u64, delay: Duration, cx: &mut Context<Self>) {
        let Some((since, items)) = self.coord_later.get(&cid) else { return };
        if since.elapsed() < delay {
            return;
        }
        let d = notices::digest(items);
        self.coord_later.remove(&cid);
        self.coord_queue.entry(cid).or_default().push(d);
        self.persist_pending();
        self.flush_coordinator(cid, cx);
    }

    /// Sends queued [moe] notes once the coordinator is idle.
    pub fn flush_coordinator(&mut self, cid: u64, cx: &mut Context<Self>) {
        let idle = self.sessions.iter().any(|s| s.id == cid && !s.running && !s.connecting);
        if !idle {
            return;
        }
        let notes = self.coord_queue.remove(&cid).unwrap_or_default();
        if notes.is_empty() {
            return;
        }
        tracing::info!(cid, n = notes.len(), "coordinator notified");
        let text = notes.into_iter().map(|n| format!("[moe] {n}")).collect::<Vec<_>>().join("\n");
        self.send_system(cid, text, "note", cx);
        // Cleared only after the hand-over: a crash before this keeps the notes stored.
        self.save(cid);
        self.persist_pending();
    }

    /// After any card change: refresh cache, repaint and let plugins (Backboard) sync.
    pub fn board_changed(&mut self, cx: &mut Context<Self>) {
        let _g = crate::slow::guard("board_changed");
        self.board_version += 1;
        let cards = {
            let _g = crate::slow::guard("refresh_cards_cache");
            self.refresh_cards_cache()
        };
        self.ensure_consequences(&cards, cx);
        {
            let _g = crate::slow::guard("autopilot_soon");
            self.autopilot_soon(cx);
        }
        cx.notify();
    }

    /// An idle compaction ended: flush notices that waited in the queue meanwhile and stop
    /// finished agents (the rest of `orchestra_turn_end` is for real turns only).
    pub fn orchestra_compaction_end(&mut self, sid: u64, cx: &mut Context<Self>) {
        let Some(s) = self.sessions.iter().find(|s| s.id == sid) else { return };
        let card = s.card_id;
        match compaction_followup(&s.role) {
            CompactionFollowup::FlushNotices => self.flush_coordinator(sid, cx),
            CompactionFollowup::StopFinished => self.stop_finished_agents(card, cx),
            CompactionFollowup::Nothing => {}
        }
    }

    /// Turn-end bookkeeping for workers and coordinators.
    pub fn orchestra_turn_end(&mut self, sid: u64, cx: &mut Context<Self>) {
        let Some(s) = self.sessions.iter().find(|s| s.id == sid) else { return };
        match s.role.as_str() {
            "coordinator" => self.flush_coordinator(sid, cx),
            // A reviewer is done once its card left validating: stop it, and archive it (Settings).
            "reviewer" => {
                let card = s.card_id;
                self.stop_finished_agents(card, cx);
            }
            "worker" => {
                let (key, tokens, last, sleep_cut) = (s.key.clone(), s.t.usage.tokens, s.t.last_agent_text().unwrap_or_default().to_string(), s.sleep_cut);
                let Some(c) = s.card_id.and_then(|c| store::read("card", |db| db.card(c))) else { return };
                let mut c = c;
                if c.session_key.as_deref() == Some(key.as_str()) {
                    store::with("heartbeat", |db| db.heartbeat(c.id, c.lease_epoch, LEASE));
                    if let Some(spent) = store::with("spent", |db| db.add_spent_session(c.id, &key, tokens as i64)) {
                        c.spent_tokens = spent;
                    }
                    if budget_stops_worker(&c.lane, c.spent_tokens, c.budget_tokens) {
                        tracing::warn!(card = c.id, spent = c.spent_tokens, budget = ?c.budget_tokens, "token budget spent at turn end; stopping the worker");
                        let note = format!("the card's token budget is spent ({} / {}); a person decides whether to raise it or take over", c.spent_tokens, c.budget_tokens.unwrap_or_default());
                        let _ = self.move_card(c.id, "needs_you", None, Some(&note), cx);
                    }
                }
                if !sleep_cut || self.sleeping_until(sid).is_none() {
                    let full = format!("worker of card #{} \"{}\" ended a turn (card in {}): {}", c.id, c.title, c.lane, short(&last, 500));
                    self.note_routine(&PathBuf::from(&c.project), format!("turn #{}", c.id), format!("#{} worker ended a turn in {}: {}", c.id, c.lane, short(&last, 200)), full, cx);
                }
                self.stop_finished_agents(Some(c.id), cx);
                self.board_changed(cx);
            }
            _ => {}
        }
    }
}

/// A worker turn ended on a card still being built: stop it once the token budget is spent.
fn budget_stops_worker(lane: &str, spent: i64, budget: Option<i64>) -> bool {
    lane == "building" && moe_core::budget::over_budget(spent, budget)
}

#[cfg(test)]
mod budget_turn_tests {
    use super::budget_stops_worker;

    #[test]
    fn over_budget_at_turn_end_moves_building_card_to_needs_you() {
        assert!(budget_stops_worker("building", 500, Some(500)));
        assert!(!budget_stops_worker("building", 499, Some(500)));
        assert!(!budget_stops_worker("building", 900, None));
        assert!(!budget_stops_worker("validating", 900, Some(500)), "gates and reviewer own that lane");
    }
}

#[cfg(test)]
mod compaction_tests {
    use super::{CompactionFollowup, compaction_followup};

    #[test]
    fn compaction_end_flushes_coordinator_notices_and_stops_finished_workers() {
        assert_eq!(compaction_followup("coordinator"), CompactionFollowup::FlushNotices);
        assert_eq!(compaction_followup("worker"), CompactionFollowup::StopFinished);
        assert_eq!(compaction_followup("chat"), CompactionFollowup::Nothing);
    }
}
