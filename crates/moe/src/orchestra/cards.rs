use std::path::{Path, PathBuf};

use gpui::Context;
use moe_acp::AgentKind;
use moe_db::{Card, NewCard};
use serde_json::{Value, json};

use crate::app::{McpStep, Moe};
use moe_host::edit::{Assign, SessionEdit};
use moe_host::store;
use moe_host::orchestra::UNTRUSTED;
use moe_host::orchestra::integrate::IntegrateRefusal;
use moe_host::orchestra::cards::{moved_from, head_of_guarded, card_dir, gates_in_flight, reviewer_pick, result_is_current, decide_gate_failure, GateFailureAction, own_card_only, BoardListInputs, board_reads_job, board_list_body, MoveArgs, check_registered_project, is_wrong_repo_note, set_deps_fenced, moved_message};
use moe_host::orchestra::{short, run_gates, run_in_gate_slot_watched, slot_watchdog, judge_gate_result, GateVerdict, stuck_infra_notice, waiting_for_slot_note, base_branch, reviewer_prompt, project_key, git, wip_limit, list_adrs, write_adr, adr_decision, AdrDecision, adr_on_base, set_base_branch, ensure_worktree, project_pick, role_pick, LEASE, worker_prompt, setup_worktree, clean_target, worktree_dir, max_heal_attempts, extract_gate_failure};
use super::spawn_adr_commit;



impl Moe {
    /// Moves a card from the UI (no lease epoch): the host changes the cards cache now and queues the write on moe-io,
    /// then the shell reacts (gates, notes, plugins). A move that carries a lease epoch is a fenced check-and-set: it
    /// goes through `move_step`, never through here.
    pub fn move_card(&mut self, id: i64, lane: &str, note: Option<&str>, cx: &mut Context<Self>) -> Result<Card, String> {
        let _g = crate::slow::guard("move_card");
        let moved = self.door_move_card(id, lane, note)?;
        Ok(self.after_card_moved(moved, cx))
    }

    /// A move the Host made (its cache, the queued write and the plan, in one message): the board view goes to the mirrors and the shell
    /// runs what follows.
    pub(crate) fn after_card_moved(&mut self, moved: moe_host::orchestra::cards::CardMoved, cx: &mut Context<Self>) -> Card {
        let moe_host::orchestra::cards::CardMoved { before, card, plan, note, view } = moved;
        self.hub.card_changed(view);
        self.after_card_move_planned(before, card, plan, note.as_deref(), cx)
    }

    /// The cards cache and the board hub, in place.
    pub(crate) fn put_card_in_cache(&mut self, card: &Card) {
        self.publish_card(card);
        self.door_put_card_in_cache(card);
    }

    /// A card from the in-memory cache; the database only when the cache has not seen it yet.
    pub(crate) fn cached_card(&self, id: i64) -> Option<Card> {
        self.door_cached_card(id)
    }

    /// The async door of a user's move (card #510): the Host moves and plans in one message, the shell runs what follows when the
    /// answer lands. Nothing here waits: a busy actor delays the confirmation, never the click.
    pub(crate) fn move_card_async(&mut self, id: i64, lane: &str, note: Option<&str>, cx: &mut Context<Self>) {
        let (lane_w, note_w) = (lane.to_string(), note.map(str::to_string));
        // Optimistic: the board shows the new lane now; the Host's answer confirms it (its event replaces the guess) or the guess is undone.
        let guess = moe_proto::Lane::from_code(lane).and_then(|new| {
            let bc = self.board_client.as_mut()?;
            bc.1.show_lane(id, new).map(|old| (new, old))
        });
        if guess.is_some() {
            cx.notify();
        }
        let reply = self.hcall_async("move_card", move |host| host.move_card_planned(id, &lane_w, note_w.as_deref()));
        cx.spawn(async move |this, cx| match reply.await {
            Some(Ok(moved)) => {
                let _ = this.update(cx, |this, cx| {
                    this.door_take_snapshot();
                    this.after_card_moved(moved, cx);
                });
            }
            refused => {
                if let Some(Err(e)) = &refused {
                    tracing::warn!(card = id, error = %e, "card not moved");
                } else {
                    tracing::warn!(card = id, "card not moved: the host is gone");
                }
                if let Some((new, old)) = guess {
                    let _ = this.update(cx, |this, cx| {
                        if let Some(bc) = this.board_client.as_mut() {
                            bc.1.undo_lane(id, new, old);
                        }
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    /// What follows a move, once the plan exists: gates, warm-up, stops, notices, repaint.
    pub(crate) fn after_card_move_planned(&mut self, before: Card, card: Card, plan: moe_host::orchestra::cards::MovePlan, note: Option<&str>, cx: &mut Context<Self>) -> Card {
        let id = card.id;
        let project = PathBuf::from(&card.project);
        self.run_persona_step(plan.persona, &card, note, cx);
        if plan.lane_changed {
            cx.notify();
        }
        if plan.run_gates {
            self.run_card_gates(card.clone(), cx);
        }
        if let Some(epoch) = plan.renew_lease {
            // A lease write: an awaited check-and-set on moe-io, never a fire-and-forget send.
            cx.background_executor().spawn(async move { store::call("renew lease", move |db| db.heartbeat(id, epoch, LEASE)).await }).detach();
        }
        if let Some(back) = plan.send_back {
            let (wid, msg) = (back.worker, back.message);
            match back.warm {
                Some((wt, br)) => {
                    let proj = project.clone();
                    cx.spawn(async move |this, cx| {
                        let note = cx.background_executor().spawn(async move { setup_worktree(&proj, &wt, &br, id, false) }).await;
                        if let Some(e) = note {
                            moe_host::store::log_card("setup note", id, "note", &e);
                        }
                        let _ = this.update(cx, |this, cx| this.send_system(wid, msg, "note", cx));
                    })
                    .detach();
                }
                None => self.send_system(wid, msg, "note", cx),
            }
        }
        if let Some(w) = plan.free_target {
            cx.background_executor().spawn(async move { clean_target(&w) }).detach();
        }
        if plan.consequences {
            self.consequences_before_integrate(&card, false);
        }
        if let Some(wid) = plan.stop_worker {
            tracing::info!(card = id, sid = wid, "card back to inbox: stopping the old worker's agent");
            self.stop_fenced_worker(wid, cx);
        }
        if plan.lane_changed {
            self.stop_finished_agents(Some(id), cx);
        }
        if let Some(n) = plan.notice {
            match n.wake {
                moe_host::orchestra::notices::Wake::Now => self.notify_coordinator(&project, n.text, n.urgent, cx),
                moe_host::orchestra::notices::Wake::Later => self.note_routine(&project, format!("#{id}"), format!("#{id} → {}", card.lane), n.text, cx),
            }
            self.plugins_card_moved(&card, &before.lane);
        }
        self.board_changed(cx);
        card
    }

    /// A worker that lost its card: stop its agent so it can't keep writing to the worktree (conversation kept).
    pub(crate) fn stop_fenced_worker(&mut self, wid: u64, cx: &mut Context<Self>) {
        if self.door_sessions().get(wid).is_some_and(moe_proto::SessionRead::running) {
            self.cancel_turn(wid, cx);
        }
        self.door_halt_fenced_worker(wid);
    }

    /// Plugins with the "board" permission (Backboard) hear every move made in Moe.
    fn plugins_card_moved(&self, card: &Card, from: &str) {
        self.door_plugins_card_moved(card, from);
    }

    /// For lane changes the store makes itself (a lease takes inbox → building, an expiry building →
    /// inbox): re-reads the card and tells the plugins if its lane really differs from `from`.
    pub(crate) fn card_lane_changed(&self, id: i64, from: &str) {
        if let Some(card) = self.cached_card(id)
            && let Some(from) = moved_from(from, &card)
        {
            self.plugins_card_moved(&card, from);
        }
    }

    /// On launch, after sessions are restored: picks up what the last run left in memory only
    /// (card #253): validating cards (gates or reviewer), an interrupted integrate, councils
    /// in flight, and workers whose last call may have hit the closed socket. The decisions are
    /// pure (`resume.rs`); `MOE_RESUME_DRY_RUN=1` only logs them. Runs once, on the UI thread,
    /// so a card is never resumed twice; the markers it writes keep a second crash consistent.
    pub fn resume_in_flight(&mut self, cx: &mut Context<Self>) {
        use moe_host::orchestra::resume as r;
        let dry = r::dry_run();
        let cards = store::read("cards", |db| db.cards(None)).unwrap_or_default();
        for card in cards {
            let events: Vec<r::Ev> = store::read("card events", |db| db.events(card.id)).unwrap_or_default().into_iter().map(|e| (e.kind, e.text)).collect();
            self.resume_integrate(&card, &events, dry, cx);
            if r::council_interrupted(&events) {
                tracing::info!(card = card.id, dry, "resume: council interrupted; the user decides");
                if !dry {
                    store::log_card("council note", card.id, "council", r::COUNCIL_FINISHED);
                    store::log_card("council note", card.id, "note", "Moe restarted while the council was deliberating; council interrupted, the user decides");
                }
            }
            if card.lane == "validating" {
                self.resume_validating(card, &events, dry, cx);
            }
        }
        self.nudge_idle_workers(dry, cx);
    }

    fn resume_integrate(&mut self, card: &Card, events: &[moe_host::orchestra::resume::Ev], dry: bool, cx: &mut Context<Self>) {
        use moe_host::orchestra::resume as r;
        let Some((base, head)) = r::pending_integrate(events) else { return };
        let project = PathBuf::from(&card.project);
        let plan = r::read_checkout(&project).map(|co| r::plan_integrate(&base, &head, &co));
        tracing::info!(card = card.id, dry, ?plan, "resume: integrate interrupted by the last run");
        if dry {
            return;
        }
        let result = plan.and_then(|p| r::apply_integrate(&project, &p));
        moe_host::store::log_card("gate log", card.id, "gate", r::INTEGRATE_FINISHED);
        match result {
            Ok(done) => {
                moe_host::store::log_card("gate log", card.id, "gate", &format!("Moe restarted mid-integrate: {done}; the card stays {}", card.lane));
            }
            Err(why) => {
                let _ = self.move_card(card.id, "needs_you", Some(&why), cx);
            }
        }
    }

    fn resume_validating(&mut self, card: Card, events: &[moe_host::orchestra::resume::Ev], dry: bool, cx: &mut Context<Self>) {
        // The card's HEAD is read in the background; the decision then runs on the state of that moment.
        let dir = card.worktree.clone().map(PathBuf::from);
        let events = events.to_vec();
        cx.spawn(async move |this, cx| {
            let head = cx.background_executor().spawn(async move { dir.and_then(|d| head_of_guarded(&d)) }).await;
            this.update(cx, |this, cx| this.resume_validating_with(card, &events, head, dry, cx)).ok();
        })
        .detach();
    }

    fn resume_validating_with(&mut self, card: Card, events: &[moe_host::orchestra::resume::Ev], head: Option<String>, dry: bool, cx: &mut Context<Self>) {
        use moe_host::orchestra::resume as r;
        let reviewer_live = self.door_reviewer_live(card.id);
        let over_budget = moe_core::budget::over_budget(card.spent_tokens, card.budget_tokens);
        let plan = r::plan_validating(&card.lane, events, head.as_deref(), reviewer_live, over_budget);
        tracing::info!(card = card.id, dry, ?plan, "resume: card left in validating by the last run");
        if dry {
            return;
        }
        match plan {
            r::ValidatingPlan::Leave => {}
            r::ValidatingPlan::Regate => {
                moe_host::store::log_card("gate log", card.id, "gate", &format!("Moe restarted while this card was in validating: running the gates again ({})", r::RESUMED));
                self.run_card_gates(card, cx);
            }
            r::ValidatingPlan::Reviewer(sha) => {
                moe_host::store::log_card("gate log", card.id, "gate", &format!("Moe restarted after the gates passed at {sha}: starting the reviewer again ({})", r::RESUMED));
                self.spawn_reviewer(&card, cx);
            }
            r::ValidatingPlan::NeedsYou(note) => {
                let _ = self.move_card(card.id, "needs_you", Some(&note), cx);
            }
        }
    }

    /// An idle worker whose card is still in building may have lost its last `board_move` to the closed socket.
    fn nudge_idle_workers(&mut self, dry: bool, cx: &mut Context<Self>) {
        let todo = self.door_workers_to_nudge();
        for sid in todo {
            tracing::info!(sid, dry, "resume: telling an idle worker that Moe restarted");
            if !dry {
                self.send_system(sid, moe_host::orchestra::resume::WORKER_NUDGE.into(), "note", cx);
            }
        }
    }

    fn run_card_gates(&mut self, card: Card, cx: &mut Context<Self>) {
        let dir = card_dir(&card);
        let root = PathBuf::from(&card.project);
        let id = card.id;
        // One run per card: a bounce validating -> building -> validating must not start a second thread (two slots, up to 20 min).
        // The run in flight is re-checked against HEAD when it ends and restarted if the code moved (ADR 0043).
        if !gates_in_flight().lock().map_or(true, |mut s| s.insert(id)) {
            moe_host::store::log_card("gate log", id, "gate", "gates already running for this card; waiting for that run");
            return;
        }
        let dir_after = dir.clone();
        // The commit the gates test is read inside the gate thread, once the slot is won: git never runs on the main thread.
        let rx = run_in_gate_slot_watched(
            Some(slot_watchdog(&root, id)),
            move || {
                let note = waiting_for_slot_note();
                moe_host::store::log_card("gate log", id, "gate", &note);
            },
            move || {
                let head = head_of_guarded(&dir);
                let (ok, out) = run_gates(&root, &dir);
                (ok, out, head)
            },
        );
        cx.spawn(async move |this, cx| {
            let (ok, out, head) = rx.await.unwrap_or_else(|_| (false, "gates thread died before finishing".into(), None));
            if let Ok(mut s) = gates_in_flight().lock() {
                s.remove(&card.id);
            }
            // Where the worktree is now, read off the main thread; gates_done compares it with `head`.
            let now = cx.background_executor().spawn(async move { head_of_guarded(&dir_after) }).await;
            this.update(cx, |this, cx| this.gates_done(card.id, ok, &out, head.as_deref(), now.as_deref(), cx)).ok();
        })
        .detach();
    }

    fn spawn_reviewer(&mut self, card: &Card, cx: &mut Context<Self>) {
        let Some(dir) = card.worktree.clone().map(PathBuf::from).filter(|d| d.is_dir()) else {
            let _ = self.move_card(card.id, "ready", Some("gates passed (no worktree to review)"), cx);
            return;
        };
        let project = PathBuf::from(&card.project);
        let base = base_branch(&project).unwrap_or_else(|| "HEAD~1".into());
        let parent = self.coordinator(&project);
        let orch = parent.and_then(|c| self.door_session_agent(c)).unwrap_or(self.agent);
        let (agent, model) = reviewer_pick(project_pick(&project, "reviewer_agent").as_deref(), project_pick(&project, "reviewer_model"), orch);
        let sid = self.create_background_session(agent, dir, parent, card.branch.clone(), cx);
        self.edit(sid, SessionEdit::Assign(Assign { role: Some("reviewer"), model, level: Some(moe_core::Level::Off), card_id: Some(card.id), title: Some(format!("#{} {}", card.id, card.title)), ..Default::default() }));
        self.save(sid);
        tracing::info!(card = card.id, sid, "clean-context reviewer started");
        let frames = store::read("card frames", |db| db.card_frames(card.id)).unwrap_or_default();
        let prompt = reviewer_prompt(card, &base, card.lease_epoch, &moe_host::orchestra::spec_mitigations(card), moe_host::orchestra::personas::for_card(card.id).as_ref().map(|p| p.name.as_str())) + &moe_host::design_link::review_instructions(&frames);
        self.send_system(sid, prompt, "worker", cx);
        self.board_changed(cx);
    }

    /// `now`: the worktree's HEAD when the gates ended, read in the background by the caller.
    fn gates_done(&mut self, id: i64, ok: bool, out: &str, started_at: Option<&str>, now: Option<&str>, cx: &mut Context<Self>) {
        let _g = crate::slow::guard("gates_done");
        // The result is for the code the gates ran on; if the worktree moved since, it says nothing about the new code.
        if !result_is_current(started_at, now) {
            moe_host::store::log_card("gate log", id, "gate", "gate result dropped: the code changed while the gates ran");
            if let Some(card) = self.cached_card(id).filter(|c| c.lane == "validating") {
                self.run_card_gates(card, cx);
            }
            return;
        }
        moe_host::store::log_card("gate log", id, "gate", &format!("{} {}", if ok { "pass" } else { "FAIL" }, short(out, 2000)));
        let Some(card) = self.cached_card(id) else { return };
        if card.lane != "validating" {
            return;
        }
        let verdict = judge_gate_result(id, ok, out);
        match verdict {
            GateVerdict::Pass => {
                // Gates pass: a reviewer with a clean context reads the diff before "ready".
                store::send("heal reset", move |db| db.reset_heal_attempts(id));
                // Written before the reviewer starts: a restart in between re-spawns the reviewer instead of re-running the gates.
                if let Some(sha) = card.worktree.as_deref().and_then(|w| git(std::path::Path::new(w), &["rev-parse", "HEAD"]).ok()) {
                    moe_host::store::log_card("gate log", id, "gate", &format!("{}{sha}", moe_host::orchestra::resume::GATES_PASSED));
                }
                moe_host::store::log_card("gate log", id, "gate", "gates passed; clean-context review started");
                self.spawn_reviewer(&card, cx);
                return;
            }
            // A full disk is not the code's fault: no heal round, no attempt counted; a person frees space and re-moves it.
            GateVerdict::NoSpace => {
                tracing::warn!(card = id, "gates stopped: {out}");
                let _ = self.move_card(id, "needs_you", Some(&format!("{out}. Free some disk and move the card back to validating; the code was not judged.")), cx);
                return;
            }
            // A killed timeout is not the code's fault either: no heal attempt is counted (ADR 0023). Once more, then a notice.
            GateVerdict::Requeue => {
                tracing::warn!(card = id, "gates timed out and were killed; running them once more");
                moe_host::store::log_card("gate log", id, "gate", "gates timed out (killed); the slot is free, running them once more");
                self.run_card_gates(card, cx);
                return;
            }
            GateVerdict::StuckInfra { last_command } => {
                tracing::warn!(card = id, ?last_command, "gates timed out twice in a row; stuck on infrastructure");
                let notice = stuck_infra_notice(id, last_command.as_deref());
                let project = PathBuf::from(&card.project);
                let _ = self.move_card(id, "needs_you", Some(&notice), cx);
                self.notify_coordinator(&project, notice, true, cx);
                return;
            }
            GateVerdict::CodeFailed => {}
        }
        // The limit comes from the project root, never the worktree: the worker can edit its own copy.
        let limit = max_heal_attempts(&PathBuf::from(&card.project));
        // The attempt counter is bumped atomically on moe-io and the decision reads its result: an awaited call.
        let fallback = card.heal_attempts + 1;
        let out = out.to_string();
        cx.spawn(async move |this, cx| {
            let attempt = store::call("heal bump", move |db| db.bump_heal_attempts(id)).await.unwrap_or(fallback);
            let _ = this.update(cx, move |this, cx| this.gate_failed_decide(card, attempt, limit, &out, cx));
        })
        .detach();
    }

    /// What a failed gate run leads to, once its attempt number is known.
    fn gate_failed_decide(&mut self, card: Card, attempt: i64, limit: u32, out: &str, cx: &mut Context<Self>) {
        let id = card.id;
        // The bump was awaited: the card may have left validating meanwhile (moved by the user), then nothing is decided.
        if self.cached_card(id).is_some_and(|c| c.lane != "validating") {
            return;
        }
        let excerpt = extract_gate_failure(out, 2_000);
        match decide_gate_failure(attempt, limit, card.spent_tokens, card.budget_tokens) {
            GateFailureAction::AutoHeal => {
                tracing::info!(card = id, attempt, limit, "gates failed; auto-heal round");
                let note = format!("gates failed (auto-heal {attempt}/{limit}):\n{excerpt}");
                let _ = self.move_card(id, "building", Some(&note), cx);
            }
            GateFailureAction::EscalateLimit => {
                tracing::warn!(card = id, attempt, limit, "gates keep failing; escalating to the user");
                let note = format!("gates failed {attempt} times in a row (auto-heal limit {limit}); a person needs to look:\n{excerpt}");
                let _ = self.move_card(id, "needs_you", Some(&note), cx);
            }
            GateFailureAction::EscalateBudget => {
                tracing::warn!(card = id, spent = card.spent_tokens, budget = ?card.budget_tokens, "gates failed with the token budget spent; escalating");
                let note = format!("gates failed and the card's token budget is spent ({} / {}); a person needs to look:\n{excerpt}", card.spent_tokens, card.budget_tokens.unwrap_or_default());
                let _ = self.move_card(id, "needs_you", Some(&note), cx);
            }
        }
    }

    /// Runs what the personas owe a move (ADR 0046); the learning from a finished card reads git in the background.
    fn run_persona_step(&mut self, step: moe_host::orchestra::cards::PersonaStep, card: &Card, note: Option<&str>, _cx: &mut Context<Self>) {
        use moe_host::orchestra::cards::PersonaStep as P;
        use moe_host::orchestra::personas as pe;
        match step {
            P::LearnDone(c) => {
                let (base, wt) = (base_branch(Path::new(&c.project)), c.worktree.clone());
                _cx.background_executor()
                    .spawn(async move {
                        let touched = base.zip(wt).map_or_default(|(b, w)| pe::touched_files(Path::new(&w), &b));
                        pe::learn(&c, moe_core::persona::Outcome::Done, "", &touched);
                        pe::release(c.id);
                    })
                    .detach();
            }
            P::Learn(o) => pe::learn(card, o, note.unwrap_or_default(), &[]),
            P::Release => pe::release(card.id),
            P::Nothing => {}
        }
    }

    /// Sets the card's worktree up in the background, then sends the worker its brief. Also run on launch
    /// for a worker whose first turn never started (Moe restarted seconds after the spawn).
    pub(crate) fn start_worker_brief(&mut self, sid: u64, id: i64, proj: PathBuf, base: String, epoch: i64, brief: String, cx: &mut Context<Self>) {
        let Some(card) = self.cached_card(id) else { return };
        let (dir, branch) = (worktree_dir(&proj, id), format!("moe/card-{id}"));
        // The consequences report's mitigations ride along with every brief (ADR 0030).
        let mitigations = moe_host::orchestra::shown_report(&card).map_or_default(|(_, r)| r.brief_block());
        let prompt = worker_prompt(&card, &dir, &branch, epoch, &format!("{brief}{mitigations}"), moe_host::orchestra::personas::for_card(id).as_ref());
        // The brief goes out once the warm target is in place, so no cargo runs mid-clone.
        let wdir = dir.clone();
        let br = branch.clone();
        // FigCraft is read alongside the worktree setup, with its own timeout: it never delays or blocks the spawn.
        let frames = store::read("card frames", |db| db.card_frames(id)).unwrap_or_default();
        let design_project = proj.clone();
        cx.spawn(async move |this, cx| {
            let design = cx.background_executor().spawn(async move { moe_host::design_link::design_section(&design_project, &frames) });
            let r = cx.background_executor().spawn(async move { ensure_worktree(&proj, id, &base).map(|(_, _, created)| (created, setup_worktree(&proj, &wdir, &br, id, created))) }).await;
            match r {
                Ok((_, failed)) => {
                    if let Some(e) = failed {
                        moe_host::store::log_card("setup note", id, "note", &e);
                    }
                    let prompt = prompt + &design.await;
                    let _ = this.update(cx, |this, cx| this.send_system(sid, prompt, "worker", cx));
                }
                Err(e) => {
                    let _ = this.update(cx, |this, cx| this.worker_not_started(sid, id, &e, cx));
                }
            }
        })
        .detach();
    }

    /// On launch: a worker that never got its first turn (no holder, no ACP session, no agent output) gets its brief again.
    pub(crate) fn resume_unbriefed_workers(&mut self, cx: &mut Context<Self>) {
        let todo = self.door_unbriefed_workers();
        for (sid, id) in todo {
            let Some(card) = self.cached_card(id) else { continue };
            if card.lane == "done" || card.session_key != self.door_session_key(sid) {
                continue;
            }
            let (Some(base), Some(brief)) = (base_branch(std::path::Path::new(&card.project)), moe_host::orchestra::autopilot::last_brief(id)) else { continue };
            // The unsent brief is already in the transcript; sending it again must not show it twice.
            self.edit(sid, SessionEdit::PopUnsentBrief);
            tracing::info!(sid, card = id, "resuming a worker whose brief never went out");
            self.start_worker_brief(sid, id, PathBuf::from(&card.project), base, card.lease_epoch, brief, cx);
        }
    }

    /// The worktree could not be made: the worker never started, so its lease and session go
    /// and the card returns to the inbox with the reason.
    fn worker_not_started(&mut self, sid: u64, card: i64, err: &str, cx: &mut Context<Self>) {
        tracing::error!(sid, card, error = %err, "worker worktree failed; spawn undone");
        // Autopilot must not retry this card in a loop; the orchestrator hears it through the move below.
        self.door_undo_worker_spawn(sid, card);
        moe_host::store::send("release", move |db| db.release(card));
        let _ = self.move_card(card, "inbox", Some(&format!("worker could not start: {err}")), cx);
        cx.notify();
    }

    /// Links design refs to a card off the UI thread (the design file is read), then refreshes the board.
    pub fn link_designs(&mut self, card: i64, refs: Vec<moe_host::design_link::DesignRef>, cx: &mut Context<Self>) {
        if refs.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .spawn(async move {
                    for r in refs {
                        if let Err(e) = moe_host::design_link::link_frame_to_card(card, &r.doc, r.frame) {
                            tracing::warn!(card, doc = %r.doc, frame = r.frame, error = %e, "design link failed");
                        }
                    }
                })
                .await;
            this.update(cx, super::super::app::Moe::board_changed).ok();
        })
        .detach();
    }

    /// The change is handled: re-links the card's frames at today's revision, which clears "design changed".
    pub fn design_seen(&mut self, card: i64, cx: &mut Context<Self>) {
        let frames = store::read("card frames", |db| db.card_frames(card)).unwrap_or_default();
        self.design_changed.remove(&card);
        self.link_designs(card, frames.into_iter().map(|f| moe_host::design_link::DesignRef { doc: f.doc, frame: f.frame }).collect(), cx);
    }

    /// The sessions MCP's kanban tools.
    pub fn board_tool(&mut self, tool: &str, a: &Value, from: Option<u64>, cx: &mut Context<Self>) -> Result<String, String> {
        let caller_role = self.caller_role(from);
        let caller_card = from.and_then(|f| self.door_session_card(f));
        let project = a["project"].as_str().map(PathBuf::from).or_else(|| from.and_then(|f| self.project_of(f))).ok_or("project is required (absolute path)")?;
        let card_arg = || a["card"].as_i64().or_else(|| a["card"].as_str().and_then(|s| s.trim_start_matches('#').parse().ok())).ok_or_else(|| "card is required".to_string());
        match tool {
            "board_link_design" => {
                let id = card_arg()?;
                let refs = moe_host::design_link::parse_refs(&a["design"])?;
                if refs.is_empty() {
                    return Err("design needs at least one {doc, frame}".into());
                }
                self.cached_card(id).ok_or("no such card")?;
                let n = refs.len();
                self.link_designs(id, refs, cx);
                Ok(format!("linking {n} frame(s) to card #{id}; FigCraft is read in the background"))
            }
            "board_design_reply" => {
                let id = card_arg()?;
                own_card_only(&caller_role, caller_card, id)?;
                let thread = a["thread"].as_i64().ok_or("thread (the comment thread id) is required")?;
                let text = a["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or("text is required")?.to_string();
                self.cached_card(id).ok_or("no such card")?;
                let agent = if caller_role == "coordinator" { "Moe orchestrator".to_string() } else { format!("Moe {caller_role} #{id}") };
                cx.spawn(async move |this, cx| {
                    let r = cx.background_executor().spawn(async move { moe_host::design_link::reply_as_agent(id, thread, &text, &agent) }).await;
                    if let Err(e) = &r {
                        tracing::warn!(card = id, thread, error = %e, "design reply failed");
                        moe_host::store::log_card("design reply note", id, "note", &format!("could not reply to FigCraft thread {thread}: {e}"));
                    }
                    this.update(cx, super::super::app::Moe::board_changed).ok();
                })
                .detach();
                Ok(format!("replying to FigCraft thread {thread} as the agent; a failure shows up as a note on card #{id}"))
            }
            "board_decide" => {
                let id = card_arg()?;
                let text = a["text"].as_str().ok_or("text is required")?;
                Ok(Self::decide_card(id, text))
            }
            "integrate" => {
                let id = card_arg()?;
                let job = match self.door_request_integrate(id, &project) {
                    Ok(job) => job,
                    Err(IntegrateRefusal::Said(e)) => return Err(e),
                    Err(IntegrateRefusal::NeedsReport(card, msg)) => {
                        self.consequences_before_integrate(&card, true);
                        return Err(msg);
                    }
                };
                let branch = job.branch.clone();
                let project2 = job.project.clone();
                // Merge and gates run on a gate slot thread; the UI thread only waits on the result.
                cx.spawn(async move |this, cx| {
                    let r = job.run().await;
                    this.update(cx, |this, cx| this.integrated(id, &project2, r, cx)).ok();
                })
                .detach();
                Ok(format!("integrating card #{id}: merging {branch} and running the gates; you will get a [moe] note"))
            }
            other => Err(format!("unknown board tool {other}")),
        }
    }

    /// The board tools that read git, `df` or the ADR folder. They never do it here (the main thread):
    /// each returns the work for the background executor plus the closure that finishes on the main
    /// thread, and the MCP reply goes out when that is done ([`crate::app::McpStep`]).
    pub fn board_deferred(&mut self, tool: &str, a: &Value, from: Option<u64>) -> Result<McpStep, String> {
        let project = a["project"].as_str().map(PathBuf::from).or_else(|| from.and_then(|f| self.project_of(f))).ok_or("project is required (absolute path)")?;
        match tool {
            "board_list" => {
                let cards = Self::board_cards(&project);
                let inputs = BoardListInputs {
                    project: project.clone(),
                    base: base_branch(&project),
                    wip: store::read("wip", |db| db.wip(&project_key(&project))).unwrap_or(0),
                    wip_limit: wip_limit(&project),
                    projects: self.door_projects(),
                    cards: self.door_cards_view(&cards, &moe_host::orchestra::BoardQuery::from_args(a)),
                };
                let recent_head = self.door_recent_head(&project);
                Ok(McpStep::Background(Box::new(move || {
                    let p = project.clone();
                    let reads = board_reads_job(recent_head, move || git(&project, &["symbolic-ref", "--short", "HEAD"]).ok(), move || list_adrs(&p))();
                    Box::new(move |_, _| Ok(board_list_body(&inputs, reads)))
                })))
            }
            "board_move" => {
                let id = a["card"].as_i64().or_else(|| a["card"].as_str().and_then(|s| s.trim_start_matches('#').parse().ok())).ok_or("card is required")?;
                let lane = a["lane"].as_str().ok_or("lane is required")?.to_string();
                let deps = a["depends_on"].as_array().map(|arr| arr.iter().filter_map(serde_json::Value::as_i64).collect());
                self.move_step(from, false, MoveArgs { id, lane, epoch: a["epoch"].as_i64(), note: a["note"].as_str().map(str::to_string), deps })
            }
            "board_add" => {
                let title = a["title"].as_str().ok_or("title is required")?;
                if a["project"].as_str().is_some() {
                    check_registered_project(&project, &self.door_projects())?;
                }
                let new = NewCard {
                    project: project_key(&project),
                    title: title.into(),
                    spec: a["spec"].as_str().unwrap_or_default().into(),
                    urgent: a["urgent"].as_bool().unwrap_or(false),
                    budget_tokens: a["budget_tokens"].as_i64(),
                    ..Default::default()
                };
                let deps: Vec<i64> = a["depends_on"].as_array().map_or_default(|arr| arr.iter().filter_map(serde_json::Value::as_i64).collect());
                let design = a["design"].clone();
                // The new id comes back from the insert: an awaited call on moe-io, off the UI thread.
                Ok(McpStep::Background(Box::new(move || {
                    let added = futures::executor::block_on(store::call("add card", move |db| {
                        let id = db.add_card(&new)?;
                        let deps_ok = deps.is_empty() || db.set_card_deps(id, &deps).is_ok();
                        Ok((id, deps_ok))
                    }));
                    Box::new(move |this, cx| {
                        let (id, deps_ok) = added.ok_or("could not add the card")?;
                        this.board_changed(cx);
                        if !deps_ok {
                            return Err(format!("card #{id} added, but could not set depends_on (check for missing card or cycle)"));
                        }
                        let refs = moe_host::design_link::parse_refs(&design).map_err(|e| format!("card #{id} added, but {e}"))?;
                        this.link_designs(id, refs, cx);
                        Ok(format!("card #{id} added to the inbox"))
                    })
                })))
            }
            "set_base_branch" => {
                let b = a["branch"].as_str().ok_or("branch is required")?.trim().to_string();
                Ok(McpStep::Background(Box::new(move || {
                    let known = git(&project, &["rev-parse", "--verify", "--quiet", &b]).is_ok();
                    Box::new(move |_, _| {
                        if !known {
                            return Err(format!("{b} is not a branch of this project"));
                        }
                        set_base_branch(&project, &b);
                        Ok(format!("base branch is now {b}: workers start from it and integration merges into it"))
                    })
                })))
            }
            "adr" => {
                // The file is written and the checkout read in the background; what to do with the commit
                // (defer behind an integrate, or commit now) is decided after, on the main thread.
                let a = a.clone();
                let base = base_branch(&project);
                Ok(McpStep::Background(Box::new(move || {
                    let written = write_adr(&project, &a);
                    let on_base = written.is_ok() && adr_on_base(&project, base.as_deref());
                    Box::new(move |this, cx| {
                        let (file, commit) = written?;
                        if let Some(c) = a["card"].as_i64() {
                            moe_host::store::log_card("decision", c, "decision", &format!("ADR {}", file.display()));
                        }
                        if !on_base {
                            return Ok(format!("ADR written: {} (not committed: the checkout is not on the base branch; commit it with the work)", file.display()));
                        }
                        let card = a["card"].as_i64();
                        if adr_decision(this.door_integrating_card()) == AdrDecision::Defer {
                            // An integrate is mid-merge in this checkout (index.lock): commit once it ends.
                            this.door_defer_adr_commit(project.clone(), card, commit);
                            return Ok(format!("ADR written: {} (an integrate is running; it is committed right after, a failure is logged as a note on the card)", file.display()));
                        }
                        spawn_adr_commit(project.clone(), card, commit, cx);
                        Ok(format!("ADR written: {} (committing in the background; a failure is logged as a note on the card)", file.display()))
                    })
                })))
            }
            "spawn_worker" => {
                if self.caller_role(from) == "worker" {
                    return Err("spawn depth is 1: a worker cannot spawn workers. Ask the orchestrator with a note on your card.".into());
                }
                let a = a.clone();
                // The disk reading (`df`) is the only slow step before the session is made. Everything
                // else, including every refusal, runs after it in the original order, on the state of that moment.
                let recent = self.door_recent_data_free();
                Ok(McpStep::Later(Box::new(move || {
                    let free = recent.or_else(|| moe_host::orchestra::autopilot::free_bytes(&moe_db::data_dir()));
                    Box::new(move |this, cx| this.spawn_worker_now(&project, &a, from, free, cx))
                })))
            }
            other => Err(format!("unknown deferred board tool {other}")),
        }
    }

    /// The one handler of a board move that carries an identity: the sessions MCP's `board_move` and the protocol's
    /// `MoveCard` (see `app/board_write.rs`) both end here. `user` is the person at the UI (no lease, no role gate).
    /// The write is a fenced check-and-set, awaited on moe-io off the UI thread (never `send`), because its result
    /// decides who owns the card; a UI move without an epoch takes [`Self::move_card`] instead (cache first, then send).
    pub(crate) fn move_step(&mut self, from: Option<u64>, user: bool, args: MoveArgs) -> Result<McpStep, String> {
        let MoveArgs { id, lane, epoch, note, deps } = args;
        let caller_role = if user { "user".to_string() } else { self.caller_role(from) };
        let caller_card = from.and_then(|f| self.door_session_card(f));
        if matches!(caller_role.as_str(), "worker" | "reviewer" | UNTRUSTED) {
            if caller_card != Some(id) {
                return Err(format!("you work on card #{}; you can only move that card", caller_card.unwrap_or_default()));
            }
            if epoch.is_none() {
                return Err("pass the card's lease epoch".into());
            }
        }
        let wrong_repo = caller_role == "worker" && note.as_deref().is_some_and(is_wrong_repo_note);
        let role = caller_role.clone();
        let (lane_w, note_w) = (lane, note.clone());
        Ok(McpStep::Background(Box::new(move || {
            let moved = futures::executor::block_on(store::call("move card", move |db| {
                // A fenced worker (stale or missing epoch) must not rewrite dependencies: the lease is checked first.
                if let Some(deps) = &deps
                    && let Err(e) = set_deps_fenced(db, &role, id, epoch, deps)
                {
                    return Ok(Err(e));
                }
                let Ok(before) = db.card(id) else { return Ok(Err("no such card".to_string())) };
                Ok(db.move_card(id, &lane_w, epoch, note_w.as_deref()).map(|card| (before, card)).map_err(|_| "move refused (stale lease epoch or bad lane)".to_string()))
            }));
            Box::new(move |this, cx| {
                let (before, c) = moved.ok_or("could not update depends_on (check for missing card or cycle)")??;
                // The fenced write landed: cache, plan and board view in one message to the Host.
                let (plan, view) = this.door_card_landed(&before, &c, note.as_deref());
                this.hub.card_changed(view);
                let c = this.after_card_move_planned(before, c, plan, note.as_deref(), cx);
                let wrong_repo = c.lane == "needs_you" && wrong_repo;
                if wrong_repo {
                    store::log_card("re-route note", id, "note", "worker asked to re-file this card in another repo; the orchestrator re-creates it there");
                }
                if c.lane == "needs_you" && caller_role == "worker" && !wrong_repo && let Some(q) = note.clone() {
                    this.council_consider(&c, moe_host::orchestra::council::Subject::Escalation, q);
                }
                Ok(moved_message(&c))
            })
        })))
    }

    /// `board_decide` and `DecideCard`: a decision on the card's log.
    pub(crate) fn decide_card(id: i64, text: &str) -> String {
        store::log_card("decision", id, "decision", text);
        format!("decision logged on card #{id}")
    }

    pub(crate) fn caller_role(&self, from: Option<u64>) -> String {
        from.and_then(|f| self.door_session_role(f)).unwrap_or_else(|| UNTRUSTED.to_string())
    }

    /// `spawn_worker`, once the disk reading is in hand (`free`: free bytes of Moe's data volume).
    /// Everything after the read runs in the order it always did: lane, disk, WIP, blockers, session,
    /// consequences, base branch, session, lease. MCP gets `free` from a background read
    /// ([`Self::board_deferred`]); Autopilot passes the value its tick already read.
    pub(super) fn spawn_worker_now(&mut self, project: &Path, a: &Value, from: Option<u64>, free: Option<u64>, cx: &mut Context<Self>) -> Result<futures::channel::oneshot::Receiver<Result<String, String>>, String> {
        let caller_role = self.caller_role(from);
        if caller_role == "worker" {
            return Err("spawn depth is 1: a worker cannot spawn workers. Ask the orchestrator with a note on your card.".into());
        }
        let id = a["card"].as_i64().or_else(|| a["card"].as_str().and_then(|s| s.trim_start_matches('#').parse().ok())).ok_or_else(|| "card is required".to_string())?;
        let brief = a["brief"].as_str().or(a["prompt"].as_str()).ok_or("brief is required")?.to_string();
        let card = self.cached_card(id).ok_or("no such card")?;
        self.door_spawn_refusal(project, &card, free)?;
        // Every refusal is behind us. Kept so Autopilot can re-spawn the card with its last
        // brief, including after the consequences gate below holds it for an answer.
        moe_host::store::log_card("brief", id, "brief", &brief);
        // The gate is decided on the Host (card #511) and answers when the actor has it: nothing here waits. What follows it runs when the
        // answer lands, and re-checks the refusals first: a second spawn that went through the same tick meanwhile has taken the slot.
        let gate = self.consequences_gate(&card, a["acknowledged"].as_bool().unwrap_or(false));
        let (tx, rx) = futures::channel::oneshot::channel();
        let project = project.to_path_buf();
        let agent_arg = a["agent"].as_str().and_then(AgentKind::from_code);
        cx.spawn(async move |this, cx| {
            let gated = gate.await;
            let _ = this.update(cx, move |this, cx| match gated {
                Err(e) => {
                    let _ = tx.send(Err(e));
                }
                Ok(Some(held)) => {
                    let _ = tx.send(Ok(held));
                }
                Ok(None) => match this.spawn_worker_go(&project, id, brief, agent_arg, from, free, cx) {
                    Ok(inner) => {
                        cx.spawn(async move |_, _| {
                            let _ = tx.send(inner.await.unwrap_or_else(|_| Err("moe is closing".into())));
                        })
                        .detach();
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                    }
                },
            });
        })
        .detach();
        Ok(rx)
    }

    /// `spawn_worker` past the consequences gate: the card is read again, the refusals run again (the gate answered a moment later), then the
    /// base branch, the session and the lease.
    fn spawn_worker_go(&mut self, project: &Path, id: i64, brief: String, agent_arg: Option<AgentKind>, from: Option<u64>, free: Option<u64>, cx: &mut Context<Self>) -> Result<futures::channel::oneshot::Receiver<Result<String, String>>, String> {
        let card = self.cached_card(id).ok_or("no such card")?;
        self.door_spawn_refusal(project, &card, free)?;
        let caller_agent = from.and_then(|f| self.door_session_agent(f));
        let base = base_branch(project).ok_or("no base branch yet: ask the user which branch the work starts from and merges into (suggest develop or main), then call set_base_branch")?;
        // Paths are known up front; the git work (worktree add) runs in the background below.
        let (dir, branch) = (worktree_dir(project, id), format!("moe/card-{id}"));
        // The user's pick for workers (project override, else global) wins over the orchestrator's.
        let (picked, raw_model) = role_pick(project, "worker");
        let agent = picked.or(agent_arg).or(caller_agent).unwrap_or(self.agent);
        let model = raw_model.filter(|_| picked.is_some_and(|p| p == agent));
        // Autopilot spawns with no caller; the worker still nests under the orchestrator in the sidebar.
        let parent = from.or_else(|| self.coordinator(project));
        let sid = self.create_background_session(agent, dir.clone(), parent, Some(branch.clone()), cx);
        let skey = self.session_key_of(sid);
        self.edit(sid, SessionEdit::Assign(Assign { role: Some("worker"), level: Some(moe_core::Level::Off), model, card_id: Some(id), branch_name: Some(branch.clone()), worktree: Some(dir.clone()), title: Some(format!("#{id} {}", card.title)), ..Default::default() }));
        self.save(sid);
        // The lease is a check-and-set that decides who owns the card: an awaited call on moe-io, never on the UI
        // thread. Until it lands the cards cache already shows the holder (and the building lane), so a second
        // spawn in the same tick sees the WIP slot taken and the card as held.
        let mut held = card.clone();
        held.session_key = Some(skey.clone());
        if held.lane == "inbox" {
            held.lane = "building".into();
        }
        self.put_card_in_cache(&held);
        let (tx, rx) = futures::channel::oneshot::channel();
        let (project, prev_lane, dir_s, card2) = (project.to_path_buf(), card.lane.clone(), dir.display().to_string(), card.clone());
        let (skey2, branch2) = (skey, branch.clone());
        cx.spawn(async move |this, cx| {
            let epoch = store::call("lease", move |db| db.lease(id, &skey2, Some(&branch2), Some(&dir_s), LEASE)).await;
            // Before the brief is built: the worker's prompt carries its persona (ADR 0046). A write, so on moe-io too.
            if epoch.is_some() {
                let _ = store::call("persona assign", move |db| moe_host::orchestra::personas::assign_in(db, &card2)).await;
            }
            let _ = this.update(cx, move |this, cx| {
                let Some(epoch) = epoch else {
                    tracing::warn!(card = id, sid, "spawn_worker: could not lease the card");
                    this.board_changed(cx);
                    let _ = tx.send(Err("could not lease the card".into()));
                    return;
                };
                // The lease moved the card inbox → building behind move_card's back: plugins hear it too.
                this.card_lane_changed(id, &prev_lane);
                this.start_worker_brief(sid, id, project, base, epoch, brief, cx);
                this.board_changed(cx);
                tracing::info!(card = id, sid, %branch, epoch, "worker spawned");
                let key = this.door_session_key(sid).unwrap_or_default();
                let _ = tx.send(Ok(json!({"session_id": key, "card": id, "branch": branch, "worktree": dir, "epoch": epoch}).to_string()));
            });
        })
        .detach();
        Ok(rx)
    }
}
