//! The end of a turn, whole on the Host actor (card #534, ADR 0052, ADR 0055): what follows a turn is decided and done here, with no shell. A
//! worker with no window finishes its turn the same way as one in front of the user: the session closes the turn, the retry is booked, the
//! orchestrator's next round goes out, the user's queued message leaves the queue (once, in order), and the card's lease is renewed.
//!
//! The shell used to run this (`turn_done`, `send_queued`, `orchestra_turn_end`). It now only asks (`send_queued` is one posted message) and
//! shows what the Host parks (`UiEffect`s, `Done::card_moves`, `Done::board_dirty`).

use moe_acp::AcpError;
use moe_db::Card;
use serde_json::{Value, json};

use crate::agent_event::UiEffect;
use crate::edit::{Edited, Place, SessionEdit};
use crate::host::Host;
use crate::orchestra::coordinator::{CompactionFollowup, budget_stops_worker, compaction_followup};
use crate::orchestra::{LEASE, Subject, short};
use crate::queue::Next;
use crate::retry::TurnFailure;
use crate::send::AfterTurn;
use crate::session::PendingMessage;

impl Host {
    /// The session's oldest local message, once the agent is idle (`next_queued` decides which, or none). It leaves the queue here, in one
    /// actor message, so the same message is never sent twice whoever asks (the turn end, a connect landing, a wake, a queue action). The
    /// session and the queues are saved after the hand-over (ADR 0038): a crash before it keeps the old rows.
    pub fn send_queued(&mut self, sid: u64) {
        self.send_queued_message(sid);
        // Every place that makes a session ready to send (a connect or reattach landing, a transcript loading, a turn ending) comes
        // through here, so a coordinator's held notices wake it from all of them (ADR 0066). A no-op while it works or has none.
        if self.session(sid).is_some_and(|s| s.role == "coordinator") {
            self.flush_coordinator(sid);
        }
    }

    fn send_queued_message(&mut self, sid: u64) {
        let asleep = self
            .session(sid)
            .is_some_and(|s| self.sleep_until_of(s).is_some());
        let Some(Edited::Next(Some(next))) = self.edit(sid, SessionEdit::NextQueued { asleep })
        else {
            return;
        };
        match next {
            Next::Blocks(blocks) => {
                self.send_blocks_next(sid, blocks, true);
                self.persist_pending();
            }
            Next::System { text, kind } => {
                self.send_system(sid, text, &kind);
                self.queued_handed_over(sid);
            }
            Next::User {
                text,
                images,
                files,
            } => {
                self.send_prompt(sid, text, images, files, None);
                self.queued_handed_over(sid);
            }
        }
    }

    /// Cleared only now: the message is in the transcript (or back in the queue).
    fn queued_handed_over(&mut self, sid: u64) {
        self.save(sid);
        self.persist_pending();
    }

    /// A turn ended (the agent answered, failed, or was closed locally): closes it and runs everything that follows, on the actor.
    pub fn turn_done(&mut self, sid: u64, r: Result<Value, AcpError>) {
        // The agent's late reply to a turn cancel_turn already closed locally.
        if self.turn_already_closed(sid) {
            tracing::debug!(sid, "late end of a turn already closed");
            return;
        }
        // Codex puts a plan-limit error on its terminal result so holder replay handles it too.
        let quota_reported_at = r
            .as_ref()
            .ok()
            .and_then(|result| result["_meta"]["moe"]["quotaError"]["reportedAt"].as_i64())
            .filter(|t| *t > 0);
        let flush_queue = !matches!(r, Err(AcpError::ModelChoice { .. }));
        let r =
            r.map_err(|error| error.to_string()).and_then(|result| {
                match result["_meta"]["moe"]["quotaError"]["message"].as_str() {
                    Some(error) => Err(error.to_string()),
                    None => Ok(result),
                }
            });
        let failure = match &r {
            Ok(v) => TurnFailure::from_result(v),
            Err(e) => Some(TurnFailure::text(e)),
        };
        let stopped = self.take_user_stopped(sid);
        let was_idle_compact = self.is_idle_compacting(sid);
        self.close_turn(
            sid,
            r,
            quota_reported_at,
            failure.as_ref(),
            stopped,
            was_idle_compact,
        );
        // After the turn is fully recorded: the user's queued message first, then the coordinator's notes (they wait for an idle session).
        if flush_queue {
            self.send_queued(sid);
        }
        if was_idle_compact {
            // Notices that arrived during the compaction wait, and finished workers, are handled now.
            self.orchestra_compaction_end(sid);
        } else {
            self.orchestra_turn_end(sid);
        }
    }

    /// The session's own part of the end of a turn: its state, the transcript, the sleeps, the retry and the orchestrator's next round.
    fn close_turn(
        &mut self,
        sid: u64,
        r: Result<Value, String>,
        quota_reported_at: Option<i64>,
        failure: Option<&TurnFailure>,
        stopped: bool,
        was_idle_compact: bool,
    ) {
        let cancelled = r.as_ref().is_ok_and(|v| v["stopReason"] == "cancelled");
        let Some(secs) = self.end_turn_state(sid, cancelled, r.is_err(), was_idle_compact) else {
            return;
        };
        let now = crate::retry_host::now_secs();
        if was_idle_compact {
            self.settle_idle_compaction(sid, r.as_ref().err().map(String::as_str));
            self.save(sid);
            return;
        }
        let resp = match r {
            Ok(v) => v,
            Err(msg) => {
                self.push_turn_error(sid, &msg);
                self.turn_failed(sid, &msg, quota_reported_at, now);
                self.save(sid);
                self.retry_turn_ended(sid, failure, stopped || cancelled, now);
                return;
            }
        };
        let Some((limit_text, stop, cwd)) = self.record_turn_end(sid, &resp, secs) else {
            return;
        };
        if let Some(text) = limit_text {
            self.turn_failed(sid, &text, None, now);
        } else if !self.sleeps.is_empty() {
            self.save_cuts();
        }
        self.save(sid);
        self.retry_turn_ended(sid, failure, stopped || cancelled, now);
        self.park_ui_effect(UiEffect::RefreshGit(cwd));
        let asleep = self
            .session(sid)
            .is_some_and(|s| self.sleep_until_of(s).is_some());
        match self.after_turn(sid, &stop, asleep) {
            AfterTurn::Gone | AfterTurn::Done => {}
            AfterTurn::Round { at_limit, prompt } => {
                if at_limit {
                    self.round_limit_question(sid);
                }
                if let Some(p) = prompt {
                    self.send_blocks(sid, vec![json!({"type": "text", "text": p})]);
                }
            }
        }
    }

    /// Auto-continue stopped at its round limit: when the agent's last message waits for an answer, the parent orchestrator (or the card, or
    /// a toast) gets the question.
    fn round_limit_question(&mut self, sid: u64) {
        let Some(s) = self.session(sid) else { return };
        let Some(q) =
            s.t.last_agent_text()
                .and_then(moe_core::loopguard::question)
        else {
            return;
        };
        let (title, parent, card) = (s.display_title().to_string(), s.parent, s.card_id);
        let q = moe_core::text::cut_chars(&q, 600);
        tracing::info!(sid, "round limit stopped a session with a pending question");
        let text = self.i18n.ta(
            "limit-asks",
            &[("title", title.into()), ("question", q.into())],
        );
        match parent.filter(|p| self.session(*p).is_some()) {
            // A busy parent reads it when its turn ends (send_queued), instead of a second concurrent prompt.
            Some(p) => {
                let text = format!("[moe] {text}");
                if self
                    .session(p)
                    .is_some_and(|s| s.turn_active() || !s.queued.is_empty())
                {
                    self.edit(
                        p,
                        SessionEdit::Enqueue {
                            message: PendingMessage::new(text, vec![], Some("note")),
                            place: Place::Back,
                        },
                    );
                    self.persist_pending();
                } else {
                    self.send_system(p, text, "note");
                }
            }
            None if card.is_some() => self.needs_user(card, text),
            None => {}
        }
    }

    /// Asks the user: moves the card to `needs_you` with `text` as the note (and asks the council), or raises a toast without one.
    pub fn needs_user(&mut self, card: Option<i64>, text: String) {
        if let Some(c) = card
            && let Ok(moved) = self.move_card_planned(c, "needs_you", Some(&text))
        {
            self.park_card_moved(moved);
            if let Some(card) = self.cached_card(c) {
                self.council_consider(card, Subject::Escalation, text);
            }
            return;
        }
        self.park_ui_effect(UiEffect::NeedsYou { text });
    }

    /// An idle compaction ended: flush notices that waited in the queue meanwhile and stop finished agents (the rest of
    /// [`Self::orchestra_turn_end`] is for real turns only).
    pub fn orchestra_compaction_end(&mut self, sid: u64) {
        let Some((role, card)) = self.session(sid).map(|s| (s.role.clone(), s.card_id)) else {
            return;
        };
        match compaction_followup(&role) {
            CompactionFollowup::FlushNotices => self.flush_coordinator(sid),
            CompactionFollowup::StopFinished => {
                self.stop_finished_agents(card, self.auto_archive);
            }
            CompactionFollowup::Nothing => {}
        }
    }

    /// Turn-end bookkeeping for workers, reviewers and coordinators.
    pub fn orchestra_turn_end(&mut self, sid: u64) {
        let Some((role, card)) = self.session(sid).map(|s| (s.role.clone(), s.card_id)) else {
            return;
        };
        match role.as_str() {
            "coordinator" => self.flush_coordinator(sid),
            // A reviewer is done once its card left validating: stop it, and archive it (Settings).
            "reviewer" => {
                self.stop_finished_agents(card, self.auto_archive);
            }
            "worker" => self.worker_turn_end(sid),
            _ => {}
        }
    }

    /// A worker's turn ended: the card's lease is renewed and the tokens it spent are added, in one write on moe-io off the actor (the budget
    /// decision reads its result); the rest follows when it lands.
    fn worker_turn_end(&mut self, sid: u64) {
        let Some(s) = self.session(sid) else { return };
        let (key, tokens, last, sleep_cut, card_id) = (
            s.key.clone(),
            s.t.usage.tokens,
            s.t.last_agent_text().unwrap_or_default().to_string(),
            s.sleep_cut,
            s.card_id,
        );
        let Some(c) = card_id.and_then(|c| self.cached_card(c)) else {
            return;
        };
        if c.session_key.as_deref() != Some(key.as_str()) {
            self.worker_turn_tail(&c, sid, sleep_cut, &last);
            return;
        }
        let Some(me) = self.mailbox.clone() else {
            return;
        };
        self.runtime
            .spawn(async move {
                let (cid, epoch, k) = (c.id, c.lease_epoch, key);
                let spent = crate::store::call("turn end lease", move |db| {
                    let _ = db.heartbeat(cid, epoch, LEASE);
                    db.add_spent_session(cid, &k, tokens as i64)
                })
                .await;
                me.post_named("worker_turn_end_landed", move |h| {
                    h.worker_turn_end_landed(c, sid, sleep_cut, &last, spent)
                });
            })
            .detach();
    }

    /// The lease write landed: a worker over its token budget stops (the card goes to `needs_you`), then the notice and the cleanup.
    fn worker_turn_end_landed(
        &mut self,
        mut c: Card,
        sid: u64,
        sleep_cut: bool,
        last: &str,
        spent: Option<i64>,
    ) {
        if let Some(spent) = spent {
            c.spent_tokens = spent;
        }
        if budget_stops_worker(&c.lane, c.spent_tokens, c.budget_tokens) {
            tracing::warn!(card = c.id, spent = c.spent_tokens, budget = ?c.budget_tokens, "token budget spent at turn end; stopping the worker");
            let note = format!(
                "the card's token budget is spent ({} / {}); a person decides whether to raise it or take over",
                c.spent_tokens,
                c.budget_tokens.unwrap_or_default()
            );
            match self.move_card_planned(c.id, "needs_you", Some(&note)) {
                Ok(moved) => self.park_card_moved(moved),
                Err(e) => {
                    tracing::warn!(card = c.id, error = %e, "the card over budget was not moved")
                }
            }
        }
        self.worker_turn_tail(&c, sid, sleep_cut, last);
    }

    /// The notice and cleanup after a worker's turn on `c`.
    fn worker_turn_tail(&mut self, c: &Card, sid: u64, sleep_cut: bool, last: &str) {
        let asleep = self
            .session(sid)
            .is_some_and(|s| self.sleep_until_of(s).is_some());
        if !sleep_cut || !asleep {
            let full = format!(
                "worker of card #{} \"{}\" ended a turn (card in {}): {}",
                c.id,
                c.title,
                c.lane,
                short(last, 500)
            );
            self.note_routine(
                std::path::Path::new(&c.project),
                format!("turn #{}", c.id),
                format!(
                    "#{} worker ended a turn in {}: {}",
                    c.id,
                    c.lane,
                    short(last, 200)
                ),
                full,
            );
        }
        self.stop_finished_agents(Some(c.id), self.auto_archive);
        self.board_dirty();
    }
}

impl Host {
    /// An agent event, whole (card #534): the transcript fold of [`Self::take_agent_event`], and a turn end the agent reported for a prompt this
    /// run did not send (the replay after a reattach) closes the turn here too, so the shell never has to.
    pub fn take_agent_event_ending_turns(
        &mut self,
        sid: u64,
        ev: moe_acp::Event,
        lang: moe_i18n::Lang,
    ) -> crate::connect::Applied {
        match self.take_agent_event(sid, ev, lang) {
            crate::connect::Applied::OrphanTurnEnd(r) => {
                self.turn_done(sid, Ok(r));
                crate::connect::Applied::Quiet
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::orchestra::coordinator::{
        CompactionFollowup, budget_stops_worker, compaction_followup,
    };

    #[test]
    fn over_budget_at_turn_end_moves_building_card_to_needs_you() {
        assert!(budget_stops_worker("building", 500, Some(500)));
        assert!(!budget_stops_worker("building", 499, Some(500)));
        assert!(!budget_stops_worker("building", 900, None));
        assert!(
            !budget_stops_worker("validating", 900, Some(500)),
            "gates and reviewer own that lane"
        );
    }

    #[test]
    fn compaction_end_flushes_coordinator_notices_and_stops_finished_workers() {
        assert_eq!(
            compaction_followup("coordinator"),
            CompactionFollowup::FlushNotices
        );
        assert_eq!(
            compaction_followup("worker"),
            CompactionFollowup::StopFinished
        );
        assert_eq!(compaction_followup("chat"), CompactionFollowup::Nothing);
    }
}
