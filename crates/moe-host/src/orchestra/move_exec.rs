//! The executor of a [`MovePlan`], on the Host (card #559, ADR 0051 item 2 amended, ADR 0055).
//!
//! `plan_card_move` decides what a board move leads to; this runs it: the persona step, the gates, the lease renewal, the send-back to
//! the worker, the target sweep, the consequences report, the fence of a worker that lost its card, the coordinator's notice and the
//! plugins. It has no GPUI: the desktop and the daemon both reach it through the same Host messages, so a move made by either ends in
//! the same state. What only a window does (the repaint, the board mirror) is not here: the caller gets a [`CardMoved`] and shows it.
//!
//! The gates run on the Host's runtime: the slot wait and the build are off the actor, and their end comes back as a mailbox message
//! ([`Host::gates_done`]).

use std::path::{Path, PathBuf};

use moe_db::Card;

use super::cards::{GateFailureAction, MovePlan, PersonaStep, card_dir, decide_gate_failure, gates_in_flight, head_of_guarded, result_is_current};
use super::notices::Wake;
use super::gate_disk::DiskCheck;
use super::{GateConfig, GateVerdict, LEASE, base_branch, clean_target, extract_gate_failure, git, judge_gate_result, max_heal_attempts, run_gates, setup_worktree, short, plan_of, slot_watchdog, stuck_infra_notice, waiting_for_slot_note};
use crate::host::Host;
use crate::store;

/// The `gates passed at <sha> tree <tree>` line. A gate that ran only a subset of the suite (card #736, ADR 0105) writes it WITHOUT the
/// tree, because the integrate skips its gate for a merge that has the logged tree (ADR 0094) and a subset proves nothing about the whole.
fn gates_passed_line(sha: &str, tree: &str, out: &str) -> String {
    let tree = if tree.is_empty() || out.contains(super::gate_plan::PARTIAL_MARK) { String::new() } else { format!("{}{tree}", super::resume::GATES_TREE) };
    format!("{}{sha}{tree}", super::resume::GATES_PASSED)
}

impl Host {
    /// Does what `plan` says for the move from `before` to `card`, in the order it always happened.
    pub fn apply_move_plan(&mut self, before: &Card, card: &Card, plan: MovePlan, note: Option<&str>) {
        let id = card.id;
        let project = PathBuf::from(&card.project);
        self.run_persona_step(plan.persona, card, note);
        self.whole_done(card);
        // A card that leaves validating loses its gate: running ones are killed, queued ones never start (card #629).
        if before.lane == "validating" && card.lane != "validating" {
            if let Ok(mut s) = gates_in_flight().lock() {
                s.remove(&id);
            }
            super::gate_guard::bump(id);
            super::gate_holder::forget(id);
            self.runtime.spawn(async move { smol::unblock(move || super::gate_guard::kill_card_gates(id)).await }).detach();
            self.round_left(id);
        }
        // A card reopened after its integrate lost its worktree with the landing: recreate it from the branch before a worker or a gate needs it (card #631).
        if matches!(card.lane.as_str(), "building" | "validating") && before.lane != card.lane && let Some(wt) = card.worktree.clone() {
            let (proj, wt) = (project.clone(), PathBuf::from(wt));
            self.runtime
                .spawn(async move {
                    if let Err(e) = smol::unblock(move || super::recreate_worktree(&proj, id, &wt)).await {
                        store::log_card("setup note", id, "note", &format!("worktree not recreated: {e}"));
                    }
                })
                .detach();
        }
        if plan.run_gates {
            self.run_card_gates(card.clone());
        }
        if let Some(epoch) = plan.renew_lease {
            // A lease write: an awaited check-and-set on moe-io, never a fire-and-forget send.
            self.runtime.spawn(async move { store::call("renew lease", move |db| db.heartbeat(id, epoch, LEASE)).await }).detach();
        }
        if let Some(back) = plan.send_back {
            let (wid, msg) = (back.worker, back.message);
            match (back.warm, self.mailbox.clone()) {
                (Some((wt, br)), Some(me)) => {
                    let proj = project.clone();
                    self.runtime
                        .spawn(async move {
                            let note = smol::unblock(move || match super::recreate_worktree(&proj, id, &wt) {
                                Ok(true) => None,
                                Ok(false) => setup_worktree(&proj, &wt, &br, id, false),
                                Err(e) => Some(format!("worktree not recreated: {e}")),
                            })
                            .await;
                            if let Some(e) = note {
                                store::log_card("setup note", id, "note", &e);
                            }
                            me.post_named("send_back", move |h| h.send_system(wid, msg, "note"));
                        })
                        .detach();
                }
                _ => self.send_system(wid, msg, "note"),
            }
        }
        if let Some(w) = plan.free_target {
            self.runtime.spawn(async move { smol::unblock(move || clean_target(&w)).await }).detach();
        }
        if plan.consequences {
            self.consequences_before_integrate(card, false);
        }
        if let Some(wid) = plan.stop_worker {
            tracing::info!(card = id, sid = wid, "card back to inbox: stopping the old worker's agent");
            if self.session(wid).is_some_and(|s| s.running) {
                self.cancel_turn(wid);
            }
            self.halt_fenced_worker(wid);
        }
        if plan.lane_changed {
            self.stop_finished_agents(Some(id), self.auto_archive);
        }
        if let Some(n) = plan.notice {
            match n.wake {
                Wake::Now => self.notify_coordinator(&project, n.text, n.urgent),
                Wake::Later => self.note_routine(&project, card.code(), format!("{} → {}", card.code(), card.lane), n.text),
            }
            self.plugins.card_moved(card, &before.lane);
        }
        self.board_dirty();
    }

    /// A move the Host makes on its own (the gates' verdict, a council's decision): moved, run, and parked for the window to show.
    pub fn move_card_parked(&mut self, id: i64, lane: &str, note: Option<&str>) {
        match self.move_card_planned(id, lane, note) {
            Ok(moved) => self.park_card_moved(moved),
            Err(e) => tracing::warn!(card = id, lane, error = %e, "the card was not moved"),
        }
    }

    /// What the personas owe a move (ADR 0046); the learning from a finished card reads git off the actor.
    fn run_persona_step(&mut self, step: PersonaStep, card: &Card, note: Option<&str>) {
        use super::personas as pe;
        match step {
            PersonaStep::LearnDone(c) => {
                let (base, wt) = (base_branch(Path::new(&c.project)), c.worktree.clone());
                self.runtime
                    .spawn(async move {
                        smol::unblock(move || {
                            let touched = base.zip(wt).and_then(|(b, w)| pe::touched_files(Path::new(&w), &b).ok()).unwrap_or_default();
                            pe::learn(&c, moe_core::persona::Outcome::Done, "", &touched);
                            pe::release(c.id);
                        })
                        .await;
                    })
                    .detach();
            }
            PersonaStep::Learn(o) => pe::learn(card, o, note.unwrap_or_default(), &[]),
            PersonaStep::Release => pe::release(card.id),
            PersonaStep::Nothing => {}
        }
    }

    /// Runs the project's gates for a card that entered validating. One run per card: a bounce validating → building → validating must not start a
    /// second one (two slots, up to 20 min). The run in flight is re-checked against HEAD when it ends and restarted if the code moved (ADR 0043).
    pub fn run_card_gates(&mut self, card: Card) {
        let (dir, root, id) = (card_dir(&card), PathBuf::from(&card.project), card.id);
        let Some(me) = self.mailbox.clone() else {
            tracing::warn!(card = id, "no actor mailbox: the gates cannot report back, not started");
            return;
        };
        if !gates_in_flight().lock().map_or(true, |mut s| s.insert(id)) {
            store::log_card("gate log", id, "gate", "gates already running for this card; waiting for that run");
            return;
        }
        let dir_after = dir.clone();
        // The round of the review (MOE-1591) shows while its tests still wait for their turn.
        let said = card.note.clone().unwrap_or_default();
        let (root_now, dir_now, said_now) = (root.clone(), dir.clone(), said.clone());
        self.runtime.spawn(async move { smol::unblock(move || crate::review::begin(id, &root_now, &dir_now, &said_now)).await }).detach();
        // The commit the gates test is read inside the gate thread, once the slot is won: git never runs on the actor.
        // ADR 0088: with `gate_disk_queue` the gate waits for disk before it starts, and measures its cost when it ends.
        let queued = super::gate_disk::queue_enabled(&root);
        // The run belongs to this generation: a card that leaves validating bumps it (and kills the gate), so the result is dropped.
        let generation = super::gate_guard::generation(id);
        let disk = queued.then(|| {
            let mut d = DiskCheck::real(&root, move |free, need| store::log_card("gate log", id, "gate", &super::gate_disk::waiting_for_disk_note(free, need)));
            d.cancelled = Some(Box::new(move || !super::gate_guard::is_current(id, generation)));
            d
        });
        // Card #822: the gate also takes a slot of the machine-wide heavy queue (behind integrates, ahead of worker builds).
        let task = super::heavy::HeavyTask::new(crate::task_queue::Priority::Gate, Some(id), format!("gate {id_code}", id_code = store::code_of(id))).for_project(&root).cancelled_when(move || !super::gate_guard::is_current(id, generation));
        let here = task.host.is_none();
        // The commit the gate of the last Moe tested must be this one (MOE-1314).
        let (epoch, taken) = (card.lease_epoch, std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let (mut task, taken_up, root_up, dir_up) = (task, taken.clone(), root.clone(), dir.clone());
        task.take_up = Some(Box::new(move || {
            let Some(head) = head_of_guarded(&dir_up) else { return false };
            let yes = super::gate_guard::is_current(id, generation) && super::gate_holder::take_up(&super::gate_holder::Keep { card: id, epoch, head, generation }, &plan_of(&GateConfig::read(&root_up, &dir_up)));
            if !yes {
                // One an earlier Moe left with no record must not run beside the new one in this folder.
                super::gate_guard::kill_orphan_gates_of(id);
            }
            taken_up.store(yes, std::sync::atomic::Ordering::SeqCst);
            yes
        }));
        let rx = super::run_in_heavy_slot(
            task,
            Some(slot_watchdog(&root, id)),
            disk,
            move || store::log_card("gate log", id, "gate", &waiting_for_slot_note()),
            move || {
                if !super::gate_guard::is_current(id, generation) {
                    return (false, "gates cancelled: the card left validating".into(), None);
                }
                // The gate never runs in a checkout that is gone: a missing worktree is recreated from the card's branch first (card #631).
                if let Err(e) = super::recreate_worktree(&root, id, &dir) {
                    return (false, format!("gates could not start: the card's worktree is missing and was not recreated: {e}"), None);
                }
                let head = head_of_guarded(&dir);
                let start = std::time::SystemTime::now();
                let keep = head.clone().map(|head| super::gate_holder::Keep { card: id, epoch, head, generation });
                // Again: the branch may have moved while it waited.
                crate::review::begin(id, &root, &dir, &said);
                let names = crate::review::tests_of(&GateConfig::read(&root, &dir));
                let first = names.first().cloned().unwrap_or_default();
                store::with("round tests run", move |db| db.round_tests_run(id, &first));
                let (ok, out) = run_gates(&root, &dir, keep.as_ref());
                if super::gate_guard::is_current(id, generation) {
                    crate::review::tests_ended(id, head.as_deref().unwrap_or_default(), &names, ok, &out, start.elapsed().map_or(0, |t| t.as_secs()));
                }
                // A gate taken up did not start here: its cost cannot be measured.
                if queued && here && !taken.load(std::sync::atomic::Ordering::SeqCst) && !super::is_no_space(&out) {
                    super::gate_disk::record_gate_cost(&root, super::gate_disk::measure_gate_cost(&dir, start));
                }
                (ok, out, head)
            },
        );
        self.runtime
            .spawn(async move {
                let (ok, out, head) = rx.await.unwrap_or_else(|_| (false, "gates thread died before finishing".into(), None));
                // A cancelled run already left the in-flight set (a newer run may own the entry now) and its result counts for nothing.
                if !super::gate_guard::is_current(id, generation) {
                    store::log_card("gate log", id, "gate", "gate result dropped: the card left validating while it ran");
                    return;
                }
                if let Ok(mut s) = gates_in_flight().lock() {
                    s.remove(&id);
                }
                // Where the worktree is now; `gates_done` compares it with `head`.
                let now = smol::unblock(move || head_of_guarded(&dir_after)).await;
                me.post_named("gates_done", move |h| {
                    let current = h.cached_card(id);
                    h.gates_done(id, current, ok, &out, head.as_deref(), now.as_deref());
                });
            })
            .detach();
    }

    /// The gates ended. `current`: the card as the Host has it now; `started_at` and `now`: the worktree's HEAD when they began and ended.
    pub fn gates_done(&mut self, id: i64, current: Option<Card>, ok: bool, out: &str, started_at: Option<&str>, now: Option<&str>) {
        // Read: a run that follows starts anew.
        super::gate_holder::forget(id);
        // The result is for the code the gates ran on; if the worktree moved since, it says nothing about the new code.
        if !result_is_current(started_at, now) {
            store::log_card("gate log", id, "gate", "gate result dropped: the code changed while the gates ran");
            if let Some(card) = current.filter(|c| c.lane == "validating") {
                self.run_card_gates(card);
            }
            return;
        }
        store::log_card("gate log", id, "gate", &format!("{} {}", if ok { "pass" } else { "FAIL" }, short(out, 2000)));
        let Some(card) = current else { return };
        if card.lane != "validating" {
            return;
        }
        match judge_gate_result(id, ok, out) {
            GateVerdict::Pass => {
                super::gate_disk::forget_card(id);
                // Gates pass: a reviewer with a clean context reads the diff before "ready".
                store::send("heal reset", move |db| db.reset_heal_attempts(id));
                // Written before the reviewer starts: a restart in between re-spawns the reviewer instead of re-running the gates.
                if let Some(sha) = card.worktree.as_deref().and_then(|w| git(Path::new(w), &["rev-parse", "HEAD"]).ok()) {
                    // The tree rides on the same line as the sha (ADR 0043 amendment): the integrate reads it to skip a second gate on the same tree.
                    let tree = git(Path::new(card.worktree.as_deref().unwrap_or_default()), &["rev-parse", "HEAD^{tree}"]).unwrap_or_default();
                    store::log_card("gate log", id, "gate", &gates_passed_line(&sha, &tree, out));
                }
                store::log_card("gate log", id, "gate", "gates passed; clean-context review started");
                self.spawn_reviewer(&card);
            }
            // A full disk is not the code's fault: no heal round, no attempt counted; a person frees space and re-moves it.
            GateVerdict::NoSpace if super::gate_disk::no_space_route(super::gate_disk::queue_enabled(Path::new(&card.project))) == super::gate_disk::NoSpaceRoute::BackToQueue => {
                // ADR 0088: back to the gate queue (it waits for disk there), still validating; the orchestrator hears of it once.
                tracing::warn!(card = id, "gates stopped for a full disk; back to the gate queue: {out}");
                store::log_card("gate log", id, "gate", "sem espaço em disco no meio da gate: de volta à fila de gates (espera disco), o código não foi julgado");
                if super::gate_disk::first_enospc(id) {
                    self.notify_coordinator(Path::new(&card.project), super::gate_disk::enospc_notice(id), false);
                }
                self.run_card_gates(card);
            }
            GateVerdict::NoSpace => {
                tracing::warn!(card = id, "gates stopped: {out}");
                self.move_card_parked(id, "needs_you", Some(&format!("{out}. Free some disk and move the card back to validating; the code was not judged.")));
            }
            // A killed timeout is not the code's fault either: no heal attempt is counted (ADR 0023). Once more, then a notice.
            GateVerdict::Requeue => {
                let why = if super::is_host_down(out) { "the project's machine did not run the gates to the end; trying once more" } else { "gates timed out (killed); the slot is free, running them once more" };
                tracing::warn!(card = id, "{why}");
                store::log_card("gate log", id, "gate", why);
                self.run_card_gates(card);
            }
            GateVerdict::StuckInfra { last_command } => {
                tracing::warn!(card = id, ?last_command, "gates timed out twice in a row; stuck on infrastructure");
                let notice = stuck_infra_notice(id, last_command.as_deref());
                self.move_card_parked(id, "needs_you", Some(&notice));
                self.notify_coordinator(Path::new(&card.project), notice, true);
            }
            GateVerdict::HostDown => {
                tracing::warn!(card = id, "the project's machine failed twice in a row: {out}");
                self.move_card_parked(id, "needs_you", Some(&format!("{}\nO código não foi julgado. Confira a máquina e mova o card de volta para validating.", short(out, 800))));
                self.notify_coordinator(Path::new(&card.project), format!("[moe] gates of card {id_code} did not run, twice in a row: {}. The code was not judged and no heal attempt was counted; the card went to needs_you.", short(out.lines().next().unwrap_or_default(), 300), id_code = store::code_of(id)), true);
            }
            GateVerdict::CodeFailed => self.gates_failed(card, out),
        }
    }

    /// The code failed the gates: the attempt counter is bumped atomically on moe-io (an awaited call) and the decision reads its result.
    fn gates_failed(&mut self, card: Card, out: &str) {
        let id = card.id;
        // The limit comes from the project root, never the worktree: the worker can edit its own copy.
        let limit = max_heal_attempts(Path::new(&card.project));
        let fallback = card.heal_attempts + 1;
        let (out, Some(me)) = (out.to_string(), self.mailbox.clone()) else { return };
        self.runtime
            .spawn(async move {
                let attempt = store::call("heal bump", move |db| db.bump_heal_attempts(id)).await.unwrap_or(fallback);
                me.post_named("gate_failed", move |h| {
                    // The bump was awaited: the card may have left validating meanwhile (moved by the user), and then nothing is decided.
                    if h.cached_card(id).is_some_and(|c| c.lane != "validating") {
                        return;
                    }
                    h.gate_failed_decide(&card, attempt, limit, &out);
                });
            })
            .detach();
    }

    /// What a failed gate run leads to, once its attempt number is known.
    pub fn gate_failed_decide(&mut self, card: &Card, attempt: i64, limit: u32, out: &str) {
        let id = card.id;
        let excerpt = extract_gate_failure(out, 2_000);
        match decide_gate_failure(attempt, limit, card.spent_tokens, card.budget_tokens) {
            GateFailureAction::AutoHeal => {
                tracing::info!(card = id, attempt, limit, "gates failed; auto-heal round");
                self.move_card_parked(id, "building", Some(&format!("gates failed (auto-heal {attempt}/{limit}):\n{excerpt}")));
            }
            GateFailureAction::EscalateLimit => {
                tracing::warn!(card = id, attempt, limit, "gates keep failing; escalating to the user");
                self.move_card_parked(id, "needs_you", Some(&format!("gates failed {attempt} times in a row (auto-heal limit {limit}); a person needs to look:\n{excerpt}")));
            }
            GateFailureAction::EscalateBudget => {
                tracing::warn!(card = id, spent = card.spent_tokens, budget = ?card.budget_tokens, "gates failed with the token budget spent; escalating");
                let note = format!("gates failed and the card's token budget is spent ({} / {}); a person needs to look:\n{excerpt}", card.spent_tokens, card.budget_tokens.unwrap_or_default());
                self.move_card_parked(id, "needs_you", Some(&note));
            }
        }
    }
}

#[cfg(test)]
mod gates_passed_tests {
    use super::*;

    #[test]
    fn a_whole_suite_gate_logs_its_tree_and_a_subset_gate_does_not() {
        assert_eq!(gates_passed_line("abc", "def", "ok"), "gates passed at abc tree def");
        let subset = format!("ok\nsteps: test 1m\n{}", crate::orchestra::gate_plan::PARTIAL_MARK);
        let line = gates_passed_line("abc", "def", &subset);
        assert_eq!(line, "gates passed at abc");
        assert_eq!(crate::orchestra::resume::parse_gates_passed(&line), Some(("abc", None)), "no tree: the integrate never skips on it");
        assert_eq!(gates_passed_line("abc", "", "ok"), "gates passed at abc");
    }
}
