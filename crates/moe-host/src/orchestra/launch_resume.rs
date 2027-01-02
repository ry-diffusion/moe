//! What a launch picks up of the last run (card #562, ADR 0067; the decisions are in [`super::resume`]): a worker whose brief never went
//! out, an integrate that was cut, a council that never ended, a card left in validating, and an idle worker that may have lost its last
//! `board_move`. It ran in the shell (`Moe::resume_in_flight`); it is a Host method now, so the app's launch and the daemon's reach the
//! same state. `MOE_RESUME_DRY_RUN=1` only logs. It runs once per Host: the markers it writes keep a second crash consistent, and a
//! second call is a no-op.
//!
//! Card #558 holds here: a worker is resumed only when its own loaded transcript says the brief never went out ([`Host::unbriefed_workers`]).
//! A worker whose brief went out is never resumed, by the app or by the daemon.

use std::path::{Path, PathBuf};

use moe_db::Card;

use super::autopilot::last_brief;
use super::base_branch;
use super::cards::head_of_guarded;
use super::resume as r;
use crate::edit::SessionEdit;
use crate::host::Host;
use crate::store;

impl Host {
    /// The whole launch resume, in the order the shell had: the unbriefed workers, then the cards (integrate, council, validating), then the
    /// idle workers that get the restart note. Once: a second call does nothing.
    pub fn resume_on_launch(&mut self) {
        if std::mem::replace(&mut self.resumed_at_launch, true) {
            tracing::debug!("launch resume already ran; nothing to do twice");
            return;
        }
        let dry = r::dry_run();
        self.resume_unbriefed_workers(dry);
        self.resume_in_flight(dry);
    }

    /// A worker that never got its first turn (no holder, no ACP session, no agent output, a transcript that is loaded and says so) gets its
    /// brief again. The unsent brief is already in the transcript; sending it again must not show it twice.
    fn resume_unbriefed_workers(&mut self, dry: bool) {
        for (sid, id) in self.unbriefed_workers() {
            let Some(card) = self.cached_card(id) else { continue };
            if card.lane == "done" || self.session(sid).map(|s| s.key.as_str()) != card.session_key.as_deref() {
                continue;
            }
            let (Some(base), Some(brief)) = (base_branch(Path::new(&card.project)), last_brief(id)) else { continue };
            tracing::info!(sid, card = id, dry, "resuming a worker whose brief never went out");
            if dry {
                continue;
            }
            self.launch_resumed_workers.push(sid);
            self.edit(sid, SessionEdit::PopUnsentBrief);
            self.start_worker_brief(sid, id, PathBuf::from(&card.project), base, card.lease_epoch, brief);
        }
    }

    /// Picks up what the last run left in memory only (card #253).
    fn resume_in_flight(&mut self, dry: bool) {
        let cards = store::read("cards", |db| db.cards(None)).unwrap_or_default();
        // A held gate of a card that is not in validating any more has nobody to read it.
        let validating: std::collections::HashSet<i64> = cards.iter().filter(|c| c.lane == "validating").map(|c| c.id).collect();
        for id in super::gate_holder::cards().into_iter().filter(|id| !dry && !validating.contains(id)) {
            super::gate_holder::forget(id);
        }
        // A batch's marker is on every member: the step is settled once.
        let mut batches = std::collections::HashSet::new();
        for card in cards {
            let events: Vec<r::Ev> = store::read("card events", |db| db.events(card.id)).unwrap_or_default().into_iter().map(|e| (e.kind, e.text)).collect();
            self.resume_integrate(&card, &events, dry);
            if let Some((base, members)) = r::pending_batch(&events)
                && batches.insert((card.project.clone(), base.clone(), members.clone()))
            {
                self.resume_batch(&card.project, base, members, dry);
            }
            if r::council_interrupted(&events) {
                tracing::info!(card = card.id, dry, "resume: council interrupted; the user decides");
                if !dry {
                    store::log_card("council note", card.id, "council", r::COUNCIL_FINISHED);
                    store::log_card("council note", card.id, "note", "Moe restarted while the council was deliberating; council interrupted, the user decides");
                }
            }
            // A person's card has nothing here to test (ADR 0146).
            if card.lane == "validating" && card.person.is_none() {
                self.resume_validating(card, events, dry);
            }
        }
        self.nudge_idle_workers(dry);
    }

    /// An integrate the last run cut: its checkout is read and settled off the actor; a failure parks the card in `needs_you`.
    fn resume_integrate(&mut self, card: &Card, events: &[r::Ev], dry: bool) {
        let Some((base, head)) = r::pending_integrate(events) else { return };
        let project = PathBuf::from(&card.project);
        let (id, lane) = (card.id, card.lane.clone());
        let Some(me) = self.mailbox.clone() else { return };
        self.runtime
            .spawn(async move {
                let result = smol::unblock(move || {
                    let branch = super::base_branch(&project);
                    let plan = r::read_checkout(&project, branch.as_deref()).map(|co| r::plan_integrate(&base, &head, &co));
                    tracing::info!(card = id, dry, ?plan, "resume: integrate interrupted by the last run");
                    if dry {
                        return None;
                    }
                    let result = plan.and_then(|p| r::apply_integrate(&project, branch.as_deref(), &p));
                    store::log_card("gate log", id, "gate", r::INTEGRATE_FINISHED);
                    Some(result)
                })
                .await;
                match result {
                    Some(Ok(done)) => store::log_card("gate log", id, "gate", &format!("Moe restarted mid-integrate: {done}; the card stays {lane}")),
                    Some(Err(why)) => me.post_named("resume_integrate_failed", move |h| h.move_card_parked(id, "needs_you", Some(&why))),
                    None => {}
                }
            })
            .detach();
    }

    /// A batch step the last run cut (card #971): nothing of it was confirmed by a gate, so its merges are undone and no card moves to
    /// done; the halves still waiting are forgotten and Autopilot batches the ready cards again. A checkout Moe cannot undo parks every
    /// ready member in `needs_you`.
    fn resume_batch(&mut self, project: &str, base: String, members: Vec<(i64, String)>, dry: bool) {
        let project = PathBuf::from(project);
        let Some(me) = self.mailbox.clone() else { return };
        self.runtime
            .spawn(async move {
                let ids: Vec<i64> = members.iter().map(|m| m.0).collect();
                let result = smol::unblock(move || {
                    tracing::info!(?members, dry, "resume: batch integrate interrupted by the last run");
                    if dry {
                        return None;
                    }
                    let heads: Vec<&str> = members.iter().map(|m| m.1.as_str()).collect();
                    let result = r::undo_batch(&project, super::base_branch(&project).as_deref(), &base, &heads);
                    for (id, _) in &members {
                        store::log_card("gate log", *id, "gate", r::INTEGRATE_FINISHED);
                    }
                    Some(result)
                })
                .await;
                match result {
                    Some(Ok(done)) => {
                        for id in ids {
                            store::log_card("gate log", id, "gate", &format!("Moe restarted mid-integrate of a batch: {done}; the card stays where it was"));
                        }
                    }
                    Some(Err(why)) => me.post_named("resume_batch_failed", move |h| {
                        for id in ids {
                            if h.cached_card(id).is_some_and(|c| c.lane == "ready") {
                                h.move_card_parked(id, "needs_you", Some(&why));
                            }
                        }
                    }),
                    None => {}
                }
            })
            .detach();
    }

    /// A card the last run left in validating: the worktree's HEAD is read off the actor (git), then the plan runs on the state of that moment.
    fn resume_validating(&mut self, card: Card, events: Vec<r::Ev>, dry: bool) {
        // Without a worktree only a held gate needs the commit (of the project checkout).
        let dir = card.worktree.clone().map(PathBuf::from).or_else(|| super::gate_holder::cards().contains(&card.id).then(|| PathBuf::from(&card.project)));
        let Some(dir) = dir else {
            self.resume_validating_with(card, &events, None, dry);
            return;
        };
        let Some(me) = self.mailbox.clone() else { return };
        self.runtime
            .spawn(async move {
                let head = smol::unblock(move || head_of_guarded(&dir)).await;
                me.post_named("resume_validating", move |h| h.resume_validating_with(card, &events, head, dry));
            })
            .detach();
    }

    /// The plan for a validating card, applied: regate, restart the reviewer, or hand it to a person.
    pub fn resume_validating_with(&mut self, card: Card, events: &[r::Ev], head: Option<String>, dry: bool) {
        let reviewer_live = self.sessions.iter().any(|s| s.role == "reviewer" && s.card_id == Some(card.id) && !s.archived && s.client.is_some());
        // With a round open, all it waits for (MOE-1591): one that is gone is called again, and who answered is not.
        let reviewer_live = self.round_goes(card.id).unwrap_or(reviewer_live);
        let over_budget = moe_core::budget::over_budget(card.spent_tokens, card.budget_tokens);
        let mut plan = r::plan_validating(&card.lane, events, head.as_deref(), reviewer_live, over_budget);
        // A gate that goes on (or ended unread) is not one more try: no marker, and no cap on restarts.
        let held = !over_budget && !matches!(plan, r::ValidatingPlan::Leave | r::ValidatingPlan::Reviewer(_)) && head.as_deref().is_some_and(|h| super::gate_holder::held(card.id, h, card.lease_epoch));
        if held {
            plan = r::ValidatingPlan::Regate;
        }
        tracing::info!(card = card.id, dry, ?plan, "resume: card left in validating by the last run");
        if dry {
            return;
        }
        match plan {
            r::ValidatingPlan::Leave => {}
            r::ValidatingPlan::Regate if held => {
                store::log_card("gate log", card.id, "gate", "Moe restarted while this card was in validating: taking up the gate it had started");
                self.run_card_gates(card);
            }
            r::ValidatingPlan::Regate => {
                store::log_card("gate log", card.id, "gate", &format!("Moe restarted while this card was in validating: running the gates again ({})", r::RESUMED));
                self.run_card_gates(card);
            }
            r::ValidatingPlan::Reviewer(sha) => {
                store::log_card("gate log", card.id, "gate", &format!("Moe restarted after the gates passed at {sha}: starting the reviewer again ({})", r::RESUMED));
                self.spawn_reviewer(&card);
            }
            r::ValidatingPlan::NeedsYou(note) => self.move_card_parked(card.id, "needs_you", Some(&note)),
        }
    }

    /// An idle worker whose card is still in building may have lost its last `board_move` to the closed socket: it is told Moe restarted.
    fn nudge_idle_workers(&mut self, dry: bool) {
        let todo: Vec<u64> = self
            .sessions
            .iter()
            .filter(|s| s.role == "worker")
            .filter_map(|s| {
                let card = self.cards_by_id.get(&s.card_id?)?;
                let owns = card.session_key.as_deref() == Some(s.key.as_str());
                let briefed = !super::cards::needs_brief(s.archived, &s.t.items, super::cards::ran_before(&s.t));
                r::should_nudge_worker(&card.lane, owns, s.running, !s.queued.is_empty(), briefed, s.archived).then_some(s.id)
            })
            .collect();
        for sid in todo {
            tracing::info!(sid, dry, "resume: telling an idle worker that Moe restarted");
            if !dry {
                self.send_system(sid, r::WORKER_NUDGE.into(), "note");
            }
        }
    }
}
