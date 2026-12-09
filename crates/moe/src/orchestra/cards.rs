use std::path::{Path, PathBuf};

use gpui::Context;
use moe_acp::AgentKind;
use moe_db::{Card, NewCard};
use serde_json::{Value, json};

use crate::app::{McpStep, Moe};
use crate::store;
use super::{short, run_gates, run_in_gate_slot, waiting_for_slot_note, base_branch, reviewer_prompt, project_key, git, wip_limit, list_adrs, write_adr, adr_decision, AdrDecision, spawn_adr_commit, adr_on_base, set_base_branch, ensure_worktree, project_pick, role_pick, blockers_list, LEASE, worker_prompt, setup_worktree, clean_target, worktree_dir, is_no_space, integrate_branch, max_heal_attempts, extract_gate_failure};

/// The role of an MCP caller that did not prove which session it is.
pub const UNTRUSTED: &str = "untrusted";

/// The role rules of the sessions MCP: what a session of `role` may call. `from_lane`/`to_lane`
/// matter only for `board_move`. Coordinators and chats may do all; a caller that proved no session
/// (role `untrusted`, or anything unknown, never "all") is held to the worker's limits.
pub fn tool_allowed(role: &str, tool: &str, from_lane: Option<&str>, to_lane: Option<&str>) -> Result<(), String> {
    let role = if matches!(role, "coordinator" | "chat" | "side" | "worker" | "reviewer") { role } else { UNTRUSTED };
    let r = match role {
        "worker" | "reviewer" | UNTRUSTED if matches!(tool, "spawn_worker" | "integrate" | "set_base_branch" | "board_add" | "board_link_design" | "start_session" | "spawn_task" | "restart_app") => Err(format!("a {role} cannot call {tool}; ask the orchestrator with a note on your card")),
        "worker" | "reviewer" if tool == "board_move" && from_lane == Some("done") => Err("this card was already integrated and is done; nothing to do, end your turn".into()),
        "worker" | UNTRUSTED if tool == "board_move" && !matches!(to_lane, Some("building" | "validating" | "needs_you")) => Err("a worker moves its card only to building, validating or needs_you".into()),
        "reviewer" if tool == "board_move" && !(from_lane == Some("validating") && matches!(to_lane, Some("ready" | "building"))) => Err("a reviewer moves a card only out of validating, to ready or building".into()),
        _ => Ok(()),
    };
    if let Err(e) = &r {
        tracing::warn!(role, tool, ?from_lane, ?to_lane, "sessions MCP call refused: {e}");
    }
    r
}

/// What a board move asks for, whichever door it came through.
pub(crate) struct MoveArgs {
    pub id: i64,
    pub lane: String,
    /// The lease epoch the caller holds; never on the wire, only a host-side caller (the MCP bridge) has one.
    pub epoch: Option<i64>,
    pub note: Option<String>,
    pub deps: Option<Vec<i64>>,
}

/// The answer to a move, the same text for the MCP tool and the command.
pub(crate) fn moved_message(c: &Card) -> String {
    format!("card #{} is now in {}{}", c.id, c.lane, if c.lane == "validating" { "; Moe is running the gates" } else { "" })
}

/// A worker or reviewer acts only on the card it works on; the orchestrator and outside callers on any.
fn own_card_only(role: &str, caller_card: Option<i64>, card: i64) -> Result<(), String> {
    if matches!(role, "worker" | "reviewer" | UNTRUSTED) && caller_card != Some(card) {
        return Err(format!("you work on card #{}; you can only reply on that card's designs", caller_card.unwrap_or_default()));
    }
    Ok(())
}

/// Whether the card's `session_key` still names a live (non-archived) session: a second worker
/// on the card would fight the first over its branch.
fn holds_session<'a>(key: Option<&str>, mut sessions: impl Iterator<Item = (&'a str, bool)>) -> bool {
    key.is_some_and(|k| sessions.any(|(sk, archived)| sk == k && !archived))
}

/// What happens to a card whose gates failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GateFailureAction {
    /// Send it back to its worker to fix (attempt is within the limit and budget).
    AutoHeal,
    /// Too many consecutive failed attempts: a person decides.
    EscalateLimit,
    /// The card's token budget is spent: a person decides.
    EscalateBudget,
}

/// Pure rule for a failed gate run: `attempt` is the consecutive failure count (already bumped).
pub(crate) fn decide_gate_failure(attempt: i64, limit: u32, spent: i64, budget: Option<i64>) -> GateFailureAction {
    if moe_core::budget::over_budget(spent, budget) {
        return GateFailureAction::EscalateBudget;
    }
    if attempt > i64::from(limit) {
        return GateFailureAction::EscalateLimit;
    }
    GateFailureAction::AutoHeal
}

impl Moe {
    /// Moves a card from the UI (no lease epoch): the cards cache changes now and the write is queued on moe-io
    /// (`send`, in order with every other write), then reacts (gates, notes, plugins). A move that carries a
    /// lease epoch is a fenced check-and-set: it goes through [`Self::move_card_fenced`], never through here.
    pub fn move_card(&mut self, id: i64, lane: &str, note: Option<&str>, cx: &mut Context<Self>) -> Result<Card, String> {
        let _g = crate::slow::guard("move_card");
        let before = self.cached_card(id).ok_or("no such card")?;
        let card = before.moved(lane, note, moe_db::now()).map_err(|_| "move refused (bad lane)".to_string())?;
        self.put_card_in_cache(&card);
        let (lane_w, note_w) = (lane.to_string(), note.map(str::to_string));
        store::send("move card", move |db| db.move_card(id, &lane_w, None, note_w.as_deref()).map(|_| ()));
        Ok(self.after_card_move(before, card, note, cx))
    }

    /// What follows a move once the card is in its new lane: notes, gates, workers, notices, plugins.
    pub(crate) fn after_card_move(&mut self, before: Card, card: Card, note: Option<&str>, cx: &mut Context<Self>) -> Card {
        let id = card.id;
        let project = PathBuf::from(&card.project);
        self.persona_learns(&before, &card, note, cx);
        // Read before the unarchive below: it reopens the worker a card sent back needs.
        let worker_alive = before.session_key.as_ref().is_some_and(|k| self.host.sessions.iter().any(|s| &s.key == k && s.role == "worker" && !s.archived));
        // Before anything is sent: an archived worker/reviewer that is needed again comes back first.
        if before.lane != card.lane {
            self.auto_unarchive_for_card(id, &card.lane, cx);
        }
        if card.lane == "validating" && before.lane != "validating" {
            self.run_card_gates(card.clone(), cx);
        }
        // The lease ran out while the card sat in validating/ready; back in building, its clock starts again.
        if card.lane == "building" && before.lane != "building" && card.session_key.is_some() {
            // A lease write: an awaited check-and-set on moe-io, never a fire-and-forget send.
            let epoch = card.lease_epoch;
            cx.background_executor().spawn(async move { store::call("renew lease", move |db| db.heartbeat(id, epoch, LEASE)).await }).detach();
        }
        // Sent back from validating (review or gates) with a note: the worker that owns the
        // branch fixes it.
        if matches!(before.lane.as_str(), "validating" | "ready") && card.lane == "building"
            && let Some(n) = note
            && let Some(wid) = card.session_key.as_ref().and_then(|k| self.host.sessions.iter().find(|s| &s.key == k && s.role == "worker" && !s.running)).map(|s| s.id)
        {
            let msg = format!("[moe] Your card came back from validation. Fix this, then move it to validating again (epoch {}):\n{}", card.lease_epoch, short(n, 3000));
            // The target was cleaned when the card left validating (ADR 0036): warm it again before the worker builds.
            match card.worktree.clone().map(PathBuf::from).zip(card.branch.clone()) {
                Some((wt, br)) => {
                    let proj = project.clone();
                    cx.spawn(async move |this, cx| {
                        let note = cx.background_executor().spawn(async move { setup_worktree(&proj, &wt, &br, id, false) }).await;
                        if let Some(e) = note {
                            crate::store::log_card("setup note", id, "note", &e);
                        }
                        let _ = this.update(cx, |this, cx| this.send_system(wid, msg, "note", cx));
                    })
                    .detach();
                }
                None => self.send_system(wid, msg, "note", cx),
            }
        }
        // A card that left building/validating needs no target: free it (ADR 0036). A card sent back to
        // building is warmed again by setup_worktree (here or on its spawn).
        if frees_target(&before.lane, &card.lane)
            && let Some(w) = card.worktree.clone().map(PathBuf::from)
        {
            cx.background_executor().spawn(async move { clean_target(&w) }).detach();
        }
        if card.lane == "ready" && before.lane != "ready" {
            self.consequences_before_integrate(&card, false, cx);
        }
        // Sent back to the inbox: the old worker lost the lease; stop its agent (conversation kept).
        if moe_db::ends_lease_on_move(&before.lane, &card.lane)
            && let Some(k) = &before.session_key
            && let Some(wid) = self.host.sessions.iter().find(|s| &s.key == k && s.role == "worker").map(|s| s.id)
        {
            tracing::info!(card = id, sid = wid, "card back to inbox: stopping the old worker's agent");
            self.stop_fenced_worker(wid, cx);
        }
        if before.lane != card.lane {
            self.stop_finished_agents(Some(id), cx);
            let mut text = format!("card #{id} \"{}\" moved {} → {}", card.title, before.lane, card.lane);
            if let Some(n) = note {
                text.push_str(&format!(": {}", short(n, 600)));
            }
            // If a card moves back to building, warn any active dependent cards (ADR 0019).
            if card.lane == "building" {
                let deps = store::read("card dependents", |db| db.card_dependents(id)).unwrap_or_default();
                let mut affected = vec![];
                for dep_id in deps {
                    if let Some(dc) = self.cached_card(dep_id)
                        && matches!(dc.lane.as_str(), "building" | "validating" | "ready")
                    {
                        store::log_card("dep note", dep_id, "note", &format!("dependency #{id} moved back to building"));
                        affected.push(format!("#{dep_id}"));
                    }
                }
                if !affected.is_empty() {
                    text.push_str(&format!(" (affects dependent cards: {})", affected.join(", ")));
                }
            }
            let urgent_inbox = card.urgent && card.lane == "inbox";
            match super::notices::move_wake(&before.lane, &card.lane, note.is_some(), worker_alive, urgent_inbox) {
                super::notices::Wake::Now => self.notify_coordinator(&project, text, urgent_inbox, cx),
                super::notices::Wake::Later => self.note_routine(&project, format!("#{id}"), format!("#{id} → {}", card.lane), text, cx),
            }
            self.plugins_card_moved(&card, &before.lane);
        }
        self.board_changed(cx);
        card
    }

    /// A worker that lost its card: stop its agent so it can't keep writing to the worktree (conversation kept).
    pub(crate) fn stop_fenced_worker(&mut self, wid: u64, cx: &mut Context<Self>) {
        if self.host.sessions.iter().any(|s| s.id == wid && s.running) {
            self.cancel_turn(wid, cx);
        }
        if let Some(s) = self.session_mut(wid) {
            s.halt_agent();
        }
        self.save(wid);
    }

    /// Plugins with the "board" permission (Backboard) hear every move made in Moe.
    fn plugins_card_moved(&self, card: &Card, from: &str) {
        self.host.plugins.card_moved(card, from);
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
        use super::resume as r;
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

    fn resume_integrate(&mut self, card: &Card, events: &[super::resume::Ev], dry: bool, cx: &mut Context<Self>) {
        use super::resume as r;
        let Some((base, head)) = r::pending_integrate(events) else { return };
        let project = PathBuf::from(&card.project);
        let plan = r::read_checkout(&project).map(|co| r::plan_integrate(&base, &head, &co));
        tracing::info!(card = card.id, dry, ?plan, "resume: integrate interrupted by the last run");
        if dry {
            return;
        }
        let result = plan.and_then(|p| r::apply_integrate(&project, &p));
        crate::store::log_card("gate log", card.id, "gate", r::INTEGRATE_FINISHED);
        match result {
            Ok(done) => {
                crate::store::log_card("gate log", card.id, "gate", &format!("Moe restarted mid-integrate: {done}; the card stays {}", card.lane));
            }
            Err(why) => {
                let _ = self.move_card(card.id, "needs_you", Some(&why), cx);
            }
        }
    }

    fn resume_validating(&mut self, card: Card, events: &[super::resume::Ev], dry: bool, cx: &mut Context<Self>) {
        // The card's HEAD is read in the background; the decision then runs on the state of that moment.
        let dir = card.worktree.clone().map(PathBuf::from);
        let events = events.to_vec();
        cx.spawn(async move |this, cx| {
            let head = cx.background_executor().spawn(async move { dir.and_then(|d| head_of_guarded(&d)) }).await;
            this.update(cx, |this, cx| this.resume_validating_with(card, &events, head, dry, cx)).ok();
        })
        .detach();
    }

    fn resume_validating_with(&mut self, card: Card, events: &[super::resume::Ev], head: Option<String>, dry: bool, cx: &mut Context<Self>) {
        use super::resume as r;
        let reviewer_live = self.host.sessions.iter().any(|s| s.role == "reviewer" && s.card_id == Some(card.id) && !s.archived && s.client.is_some());
        let over_budget = moe_core::budget::over_budget(card.spent_tokens, card.budget_tokens);
        let plan = r::plan_validating(&card.lane, events, head.as_deref(), reviewer_live, over_budget);
        tracing::info!(card = card.id, dry, ?plan, "resume: card left in validating by the last run");
        if dry {
            return;
        }
        match plan {
            r::ValidatingPlan::Leave => {}
            r::ValidatingPlan::Regate => {
                crate::store::log_card("gate log", card.id, "gate", &format!("Moe restarted while this card was in validating: running the gates again ({})", r::RESUMED));
                self.run_card_gates(card, cx);
            }
            r::ValidatingPlan::Reviewer(sha) => {
                crate::store::log_card("gate log", card.id, "gate", &format!("Moe restarted after the gates passed at {sha}: starting the reviewer again ({})", r::RESUMED));
                self.spawn_reviewer(&card, cx);
            }
            r::ValidatingPlan::NeedsYou(note) => {
                let _ = self.move_card(card.id, "needs_you", Some(&note), cx);
            }
        }
    }

    /// An idle worker whose card is still in building may have lost its last `board_move` to the closed socket.
    fn nudge_idle_workers(&mut self, dry: bool, cx: &mut Context<Self>) {
        let cards = self.host.cards_by_id.clone();
        let todo: Vec<u64> = self
            .host.sessions
            .iter()
            .filter(|s| s.role == "worker")
            .filter_map(|s| {
                let cid = s.card_id?;
                let card = cards.get(&cid)?;
                let owns = card.session_key.as_deref() == Some(s.key.as_str());
                super::resume::should_nudge_worker(&card.lane, owns, s.running, !s.queued.is_empty(), !needs_brief(s.archived, &s.t.items), s.archived).then_some(s.id)
            })
            .collect();
        for sid in todo {
            tracing::info!(sid, dry, "resume: telling an idle worker that Moe restarted");
            if !dry {
                self.send_system(sid, super::resume::WORKER_NUDGE.into(), "note", cx);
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
            crate::store::log_card("gate log", id, "gate", "gates already running for this card; waiting for that run");
            return;
        }
        let dir_after = dir.clone();
        // The commit the gates test is read inside the gate thread, once the slot is won: git never runs on the main thread.
        let rx = run_in_gate_slot(
            move || {
                let note = waiting_for_slot_note();
                crate::store::log_card("gate log", id, "gate", &note);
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
        let orch = parent.and_then(|c| self.host.sessions.iter().find(|s| s.id == c)).map_or(self.agent, |s| s.agent);
        let (agent, model) = reviewer_pick(project_pick(&project, "reviewer_agent").as_deref(), project_pick(&project, "reviewer_model"), orch);
        let sid = self.create_background_session(agent, dir, parent, card.branch.clone(), cx);
        if let Some(s) = self.session_mut(sid) {
            s.role = "reviewer".into();
            if model.is_some() {
                s.model = model;
            }
            s.level = moe_core::Level::Off;
            s.card_id = Some(card.id);
            s.title = format!("#{} {}", card.id, card.title);
        }
        self.save(sid);
        tracing::info!(card = card.id, sid, "clean-context reviewer started");
        let frames = store::read("card frames", |db| db.card_frames(card.id)).unwrap_or_default();
        let prompt = reviewer_prompt(card, &base, card.lease_epoch, &super::spec_mitigations(card), super::personas::for_card(card.id).as_ref().map(|p| p.name.as_str())) + &crate::design_link::review_instructions(&frames);
        self.send_system(sid, prompt, "worker", cx);
        self.board_changed(cx);
    }

    /// `now`: the worktree's HEAD when the gates ended, read in the background by the caller.
    fn gates_done(&mut self, id: i64, ok: bool, out: &str, started_at: Option<&str>, now: Option<&str>, cx: &mut Context<Self>) {
        let _g = crate::slow::guard("gates_done");
        // The result is for the code the gates ran on; if the worktree moved since, it says nothing about the new code.
        if !result_is_current(started_at, now) {
            crate::store::log_card("gate log", id, "gate", "gate result dropped: the code changed while the gates ran");
            if let Some(card) = self.cached_card(id).filter(|c| c.lane == "validating") {
                self.run_card_gates(card, cx);
            }
            return;
        }
        crate::store::log_card("gate log", id, "gate", &format!("{} {}", if ok { "pass" } else { "FAIL" }, short(out, 2000)));
        let Some(card) = self.cached_card(id) else { return };
        if card.lane != "validating" {
            return;
        }
        if ok {
            // Gates pass: a reviewer with a clean context reads the diff before "ready".
            store::send("heal reset", move |db| db.reset_heal_attempts(id));
            // Written before the reviewer starts: a restart in between re-spawns the reviewer instead of re-running the gates.
            if let Some(sha) = card.worktree.as_deref().and_then(|w| git(std::path::Path::new(w), &["rev-parse", "HEAD"]).ok()) {
                crate::store::log_card("gate log", id, "gate", &format!("{}{sha}", super::resume::GATES_PASSED));
            }
            crate::store::log_card("gate log", id, "gate", "gates passed; clean-context review started");
            self.spawn_reviewer(&card, cx);
            return;
        }
        // A full disk is not the code's fault: no heal round, no attempt counted; a person frees space and re-moves it.
        if is_no_space(out) {
            tracing::warn!(card = id, "gates stopped: {out}");
            let _ = self.move_card(id, "needs_you", Some(&format!("{out}. Free some disk and move the card back to validating; the code was not judged.")), cx);
            return;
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

    /// A bounce from validation or a finished card teaches the card's persona a lesson; a finished card or
    /// one back in the inbox frees it (ADR 0046).
    fn persona_learns(&mut self, before: &Card, card: &Card, note: Option<&str>, cx: &mut Context<Self>) {
        use super::personas as pe;
        let outcome = pe::outcome_of(&before.lane, &card.lane, note);
        match outcome {
            Some(moe_core::persona::Outcome::Done) => {
                let (c, base, wt) = (card.clone(), base_branch(Path::new(&card.project)), card.worktree.clone());
                cx.background_executor()
                    .spawn(async move {
                        let touched = base.zip(wt).map_or_default(|(b, w)| pe::touched_files(Path::new(&w), &b));
                        pe::learn(&c, moe_core::persona::Outcome::Done, "", &touched);
                        pe::release(c.id);
                    })
                    .detach();
            }
            Some(o) => pe::learn(card, o, note.unwrap_or_default(), &[]),
            None if moe_db::ends_lease_on_move(&before.lane, &card.lane) => pe::release(card.id),
            None => {}
        }
    }

    /// Sets the card's worktree up in the background, then sends the worker its brief. Also run on launch
    /// for a worker whose first turn never started (Moe restarted seconds after the spawn).
    pub(crate) fn start_worker_brief(&mut self, sid: u64, id: i64, proj: PathBuf, base: String, epoch: i64, brief: String, cx: &mut Context<Self>) {
        let Some(card) = self.cached_card(id) else { return };
        let (dir, branch) = (worktree_dir(&proj, id), format!("moe/card-{id}"));
        // The consequences report's mitigations ride along with every brief (ADR 0030).
        let mitigations = super::shown_report(&card).map_or_default(|(_, r)| r.brief_block());
        let prompt = worker_prompt(&card, &dir, &branch, epoch, &format!("{brief}{mitigations}"), super::personas::for_card(id).as_ref());
        // The brief goes out once the warm target is in place, so no cargo runs mid-clone.
        let wdir = dir.clone();
        let br = branch.clone();
        // FigCraft is read alongside the worktree setup, with its own timeout: it never delays or blocks the spawn.
        let frames = store::read("card frames", |db| db.card_frames(id)).unwrap_or_default();
        let design_project = proj.clone();
        cx.spawn(async move |this, cx| {
            let design = cx.background_executor().spawn(async move { crate::design_link::design_section(&design_project, &frames) });
            let r = cx.background_executor().spawn(async move { ensure_worktree(&proj, id, &base).map(|(_, _, created)| (created, setup_worktree(&proj, &wdir, &br, id, created))) }).await;
            match r {
                Ok((_, failed)) => {
                    if let Some(e) = failed {
                        crate::store::log_card("setup note", id, "note", &e);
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
        let todo: Vec<(u64, i64)> = self.host.sessions.iter().filter(|s| s.role == "worker" && s.acp_id.is_none() && s.queued.is_empty() && needs_brief(s.archived, &s.t.items) && !moe_acp::hold::alive(&s.key)).filter_map(|s| Some((s.id, s.card_id?))).collect();
        for (sid, id) in todo {
            let Some(card) = self.cached_card(id) else { continue };
            if card.lane == "done" || card.session_key.as_deref() != self.host.sessions.iter().find(|s| s.id == sid).map(|s| s.key.as_str()) {
                continue;
            }
            let (Some(base), Some(brief)) = (base_branch(std::path::Path::new(&card.project)), moe_host::orchestra::autopilot::last_brief(id)) else { continue };
            // The unsent brief is already in the transcript; sending it again must not show it twice.
            if let Some(s) = self.session_mut(sid)
                && matches!(s.t.items.last(), Some(moe_core::Item::User { system: Some(k), .. }) if k == "worker")
            {
                s.t.items.pop();
            }
            tracing::info!(sid, card = id, "resuming a worker whose brief never went out");
            self.start_worker_brief(sid, id, PathBuf::from(&card.project), base, card.lease_epoch, brief, cx);
        }
    }

    /// The worktree could not be made: the worker never started, so its lease and session go
    /// and the card returns to the inbox with the reason.
    fn worker_not_started(&mut self, sid: u64, card: i64, err: &str, cx: &mut Context<Self>) {
        tracing::error!(sid, card, error = %err, "worker worktree failed; spawn undone");
        // Autopilot must not retry this card in a loop; the orchestrator hears it through the move below.
        self.host.autopilot.spawn_failed.insert(card);
        if let Some(s) = self.host.sessions.iter().find(|s| s.id == sid) {
            store::delete(&s.key);
        }
        self.host.sessions.retain(|s| s.id != sid);
        crate::store::send("release", move |db| db.release(card));
        let _ = self.move_card(card, "inbox", Some(&format!("worker could not start: {err}")), cx);
        cx.notify();
    }

    /// Links design refs to a card off the UI thread (the design file is read), then refreshes the board.
    pub fn link_designs(&mut self, card: i64, refs: Vec<crate::design_link::DesignRef>, cx: &mut Context<Self>) {
        if refs.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .spawn(async move {
                    for r in refs {
                        if let Err(e) = crate::design_link::link_frame_to_card(card, &r.doc, r.frame) {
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
        self.link_designs(card, frames.into_iter().map(|f| crate::design_link::DesignRef { doc: f.doc, frame: f.frame }).collect(), cx);
    }

    /// The sessions MCP's kanban tools.
    pub fn board_tool(&mut self, tool: &str, a: &Value, from: Option<u64>, cx: &mut Context<Self>) -> Result<String, String> {
        let caller = from.and_then(|f| self.host.sessions.iter().find(|s| s.id == f));
        let caller_role = caller.map_or_else(|| UNTRUSTED.to_string(), |s| s.role.clone());
        let caller_card = caller.and_then(|s| s.card_id);
        let project = a["project"].as_str().map(PathBuf::from).or_else(|| from.and_then(|f| self.project_of(f))).ok_or("project is required (absolute path)")?;
        let card_arg = || a["card"].as_i64().or_else(|| a["card"].as_str().and_then(|s| s.trim_start_matches('#').parse().ok())).ok_or_else(|| "card is required".to_string());
        match tool {
            "board_link_design" => {
                let id = card_arg()?;
                let refs = crate::design_link::parse_refs(&a["design"])?;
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
                    let r = cx.background_executor().spawn(async move { crate::design_link::reply_as_agent(id, thread, &text, &agent) }).await;
                    if let Err(e) = &r {
                        tracing::warn!(card = id, thread, error = %e, "design reply failed");
                        crate::store::log_card("design reply note", id, "note", &format!("could not reply to FigCraft thread {thread}: {e}"));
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
                let card = self.cached_card(id).ok_or("no such card")?;
                if card.lane != "ready" {
                    return Err(format!("card #{id} is in {}, not ready: only ready cards are integrated", card.lane));
                }
                if let Some(list) = blockers_list(id) {
                    return Err(format!("card #{id} cannot be integrated while blocked by {list}"));
                }
                if self.host.integrating.is_some() {
                    return Err("another card is being integrated; merges are serial. Try again when it is done.".into());
                }
                let branch = card.branch.clone().ok_or("this card has no branch to merge")?;
                let Some(revision) = moe_host::orchestra::consequences::ready_diff_revision(&card, &self.host.consequences) else {
                    self.consequences_before_integrate(&card, true, cx);
                    return Err(format!("card #{id} is waiting for its pre-integrate consequences report; Moe is computing it in the background. Try integrate again when it appears on the card."));
                };
                self.host.integrating = Some(id);
                // Written before the merge: a crash mid-integrate is found from this marker and the checkout.
                crate::store::log_card("gate log", id, "gate", &format!("{}base={} head={}", super::resume::INTEGRATE_STARTED, revision.base, revision.head));
                let project2 = project.clone();
                cx.spawn(async move |this, cx| {
                    let p = project2.clone();
                    let b = branch.clone();
                    let wt = card.worktree.clone().map(PathBuf::from);
                    let rx = run_in_gate_slot(
                        move || {
                            let note = waiting_for_slot_note();
                            crate::store::log_card("gate log", id, "gate", &note);
                        },
                        move || integrate_branch(&p, &b, wt.as_deref(), &revision),
                    );
                    let r = rx.await.unwrap_or_else(|_| Err("integrate thread died before finishing".into()));
                    this.update(cx, |this, cx| this.integrated(id, &project2, r, cx)).ok();
                })
                .detach();
                Ok(format!("integrating card #{id}: merging {} and running the gates; you will get a [moe] note", card.branch.unwrap_or_default()))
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
                    projects: self.projects.clone(),
                    cards: super::cards_view(&cards, &self.host.sessions, &super::BoardQuery::from_args(a)),
                };
                let recent_head = self.host.autopilot.recent_head(&project);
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
                    check_registered_project(&project, &self.projects)?;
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
                        let refs = crate::design_link::parse_refs(&design).map_err(|e| format!("card #{id} added, but {e}"))?;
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
                            crate::store::log_card("decision", c, "decision", &format!("ADR {}", file.display()));
                        }
                        if !on_base {
                            return Ok(format!("ADR written: {} (not committed: the checkout is not on the base branch; commit it with the work)", file.display()));
                        }
                        let card = a["card"].as_i64();
                        if adr_decision(this.host.integrating) == AdrDecision::Defer {
                            // An integrate is mid-merge in this checkout (index.lock): commit once it ends.
                            this.host.adr_deferred.push((project.clone(), card, commit));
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
                let recent = self.host.autopilot.recent_data_free();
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
        let caller_card = from.and_then(|f| self.host.sessions.iter().find(|s| s.id == f)).and_then(|s| s.card_id);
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
                this.put_card_in_cache(&c);
                let c = this.after_card_move(before, c, note.as_deref(), cx);
                let wrong_repo = c.lane == "needs_you" && wrong_repo;
                if wrong_repo {
                    store::log_card("re-route note", id, "note", "worker asked to re-file this card in another repo; the orchestrator re-creates it there");
                }
                if c.lane == "needs_you" && caller_role == "worker" && !wrong_repo && let Some(q) = note.clone() {
                    this.council_consider(&c, moe_host::orchestra::council::Subject::Escalation, q, cx);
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
        from.and_then(|f| self.host.sessions.iter().find(|s| s.id == f)).map_or_else(|| UNTRUSTED.to_string(), |s| s.role.clone())
    }

    /// `spawn_worker`, once the disk reading is in hand (`free`: free bytes of Moe's data volume).
    /// Everything after the read runs in the order it always did: lane, disk, WIP, blockers, session,
    /// consequences, base branch, session, lease. MCP gets `free` from a background read
    /// ([`Self::board_deferred`]); Autopilot passes the value its tick already read.
    pub(super) fn spawn_worker_now(&mut self, project: &Path, a: &Value, from: Option<u64>, free: Option<u64>, cx: &mut Context<Self>) -> Result<futures::channel::oneshot::Receiver<Result<String, String>>, String> {
        let caller = from.and_then(|f| self.host.sessions.iter().find(|s| s.id == f));
        let caller_role = caller.map_or_else(|| UNTRUSTED.to_string(), |s| s.role.clone());
        if caller_role == "worker" {
            return Err("spawn depth is 1: a worker cannot spawn workers. Ask the orchestrator with a note on your card.".into());
        }
        let id = a["card"].as_i64().or_else(|| a["card"].as_str().and_then(|s| s.trim_start_matches('#').parse().ok())).ok_or_else(|| "card is required".to_string())?;
        let brief = a["brief"].as_str().or(a["prompt"].as_str()).ok_or("brief is required")?.to_string();
        let card = self.cached_card(id).ok_or("no such card")?;
        if let Some(e) = spawn_lane_refusal(id, &card.lane) {
            crate::store::log_card("spawn refused", id, "note", &format!("spawn_worker refused: {e}"));
            return Err(e);
        }
        let min = moe_host::orchestra::autopilot::min_free_bytes(project);
        if let Some(free) = free.filter(|f| !moe_host::orchestra::autopilot::disk_ok(*f, min)) {
            tracing::warn!(free, card = id, "spawn_worker refused: low disk");
            return Err(format!("low disk: {} GB free, workers need at least {} GB. Free some space first; Autopilot resumes by itself.", free >> 30, min >> 30));
        }
        let wip = self.project_cards(project).iter().filter(|c| c.in_wip()).count() as i64;
        let limit = wip_limit(project);
        if let Some(e) = wip_refusal(wip, super::gates_running() as i64, limit) {
            return Err(e);
        }
        if let Some(list) = blockers_list(id) {
            return Err(format!("card #{id} is blocked by {list}; finish dependencies first"));
        }
        if holds_session(card.session_key.as_deref(), self.host.sessions.iter().map(|s| (s.key.as_str(), s.archived))) {
            return Err(format!("card #{id} already has a worker session; call stop_session(end) on it first, then spawn again"));
        }
        // Every refusal is behind us. Kept so Autopilot can re-spawn the card with its last
        // brief, including after the consequences gate below holds it for an answer.
        crate::store::log_card("brief", id, "brief", &brief);
        let caller_agent = caller.map(|c| c.agent);
        if let Some(held) = self.consequences_gate(&card, a["acknowledged"].as_bool().unwrap_or(false), cx)? {
            let (tx, rx) = futures::channel::oneshot::channel();
            let _ = tx.send(Ok(held));
            return Ok(rx);
        }
        let base = base_branch(project).ok_or("no base branch yet: ask the user which branch the work starts from and merges into (suggest develop or main), then call set_base_branch")?;
        // Paths are known up front; the git work (worktree add) runs in the background below.
        let (dir, branch) = (worktree_dir(project, id), format!("moe/card-{id}"));
        // The user's pick for workers (project override, else global) wins over the orchestrator's.
        let (picked, raw_model) = role_pick(project, "worker");
        let agent = picked.or_else(|| a["agent"].as_str().and_then(AgentKind::from_code)).or(caller_agent).unwrap_or(self.agent);
        let model = raw_model.filter(|_| picked.is_some_and(|p| p == agent));
        // Autopilot spawns with no caller; the worker still nests under the orchestrator in the sidebar.
        let parent = from.or_else(|| self.coordinator(project));
        let sid = self.create_background_session(agent, dir.clone(), parent, Some(branch.clone()), cx);
        let skey = self.session_mut(sid).map_or_default(|s| s.key.clone());
        if let Some(s) = self.session_mut(sid) {
            s.role = "worker".into();
            s.level = moe_core::Level::Off;
            if model.is_some() {
                s.model = model;
            }
            s.card_id = Some(id);
            s.branch_name = Some(branch.clone());
            s.worktree = Some(dir.clone());
            s.title = format!("#{id} {}", card.title);
        }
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
                let _ = store::call("persona assign", move |db| super::personas::assign_in(db, &card2)).await;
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
                let key = this.host.sessions.iter().find(|s| s.id == sid).map_or_default(|s| s.key.clone());
                let _ = tx.send(Ok(json!({"session_id": key, "card": id, "branch": branch, "worktree": dir, "epoch": epoch}).to_string()));
            });
        })
        .detach();
        Ok(rx)
    }
}

/// An archived worker was put away on purpose: it is never revived.
/// A card that left building/validating needs no target (ADR 0036).
/// The lane a card left, when `card` (read after a change) sits in another one.
pub(crate) fn moved_from<'a>(before: &'a str, card: &Card) -> Option<&'a str> {
    (before != card.lane).then_some(before)
}

pub(crate) fn frees_target(before: &str, after: &str) -> bool {
    matches!(before, "building" | "validating") && matches!(after, "ready" | "done" | "inbox")
}

fn needs_brief(archived: bool, items: &[moe_core::Item]) -> bool {
    !archived && first_turn_never_started(items)
}

/// Nothing but what Moe itself sent: the agent never answered, so the first turn never started.
fn first_turn_never_started(items: &[moe_core::Item]) -> bool {
    items.iter().all(|i| matches!(i, moe_core::Item::User { .. }))
}

/// Engine and model for a card's reviewer: the project's `reviewer_*` picks, else the orchestrator's engine
/// with Sonnet on Claude (reviews cost more than workers otherwise).
pub fn reviewer_pick(agent_code: Option<&str>, model: Option<String>, orch: AgentKind) -> (AgentKind, Option<String>) {
    let agent = agent_code.and_then(AgentKind::from_code).unwrap_or(orch);
    let model = model.or_else(|| (agent == AgentKind::Claude).then(|| "sonnet".to_string()));
    (agent, model)
}

/// The spawn refusal when every worker slot is busy. Cards in validating/ready do not count as workers, but
/// the gate runs holding a gate slot do count as busy: each is a heavy cargo build next to the workers.
/// (A card bounced from validating back to building never goes through this check, as #239 decided.)
fn wip_refusal(wip: i64, gates: i64, limit: i64) -> Option<String> {
    (wip + gates >= limit).then(|| format!("WIP limit reached ({wip} workers + {gates} gate runs busy, limit {limit}). Wait for one to finish, or do it yourself."))
}

/// Cards whose gates are running now (in memory: a restart re-runs them anyway).
fn gates_in_flight() -> &'static std::sync::Mutex<std::collections::HashSet<i64>> {
    static S: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<i64>>> = std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

/// Where a card's gates run: its worktree, or the project root when it has none.
fn card_dir(card: &Card) -> PathBuf {
    card.worktree.clone().map_or_else(|| PathBuf::from(&card.project), PathBuf::from)
}

fn head_of(dir: &std::path::Path) -> Option<String> {
    git(dir, &["rev-parse", "HEAD"]).ok()
}

/// One lock per worktree: Moe's own reads of a card's HEAD (gate start, gate end, restart recovery) take
/// turns instead of stacking git processes on a worktree a worker is busy writing. A worker's own commits
/// cannot be locked out; the HEAD comparison of [`result_is_current`] is what catches those.
fn worktree_guard(dir: &std::path::Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    static GUARDS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<PathBuf, std::sync::Arc<std::sync::Mutex<()>>>>> = std::sync::OnceLock::new();
    let mut m = GUARDS.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    m.entry(dir.to_path_buf()).or_default().clone()
}

/// [`head_of`] under the worktree's guard. Runs git: off the main thread only.
fn head_of_guarded(dir: &std::path::Path) -> Option<String> {
    let g = worktree_guard(dir);
    let _held = g.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    head_of(dir)
}

/// What `board_list` reads from git and disk.
#[derive(Debug, PartialEq)]
struct BoardReads {
    checked_out: Option<String>,
    adrs: Vec<(u32, String, String, PathBuf)>,
}

/// The reads of `board_list` as a job for the background executor: nothing runs until it is called.
/// `recent_head` is the checked-out branch Autopilot's last tick already read; it saves the git call.
fn board_reads_job(
    recent_head: Option<String>,
    head: impl FnOnce() -> Option<String> + Send + 'static,
    adrs: impl FnOnce() -> Vec<(u32, String, String, PathBuf)> + Send + 'static,
) -> impl FnOnce() -> BoardReads + Send + 'static {
    move || BoardReads { checked_out: recent_head.or_else(head), adrs: adrs() }
}

/// What `board_list` knows without reading anything.
struct BoardListInputs {
    project: PathBuf,
    base: Option<String>,
    wip: i64,
    wip_limit: i64,
    projects: Vec<PathBuf>,
    cards: Value,
}

fn board_list_body(i: &BoardListInputs, reads: BoardReads) -> String {
    let adrs: Vec<Value> = reads.adrs.iter().map(|(n, t, s, f)| json!({"n": n, "title": t, "status": s, "file": f})).collect();
    serde_json::to_string_pretty(&json!({"project": i.project, "base_branch": i.base, "checked_out": reads.checked_out, "wip": i.wip, "wip_limit": i.wip_limit, "projects": i.projects, "adrs": adrs, "cards": i.cards})).unwrap_or_default()
}

/// A gate result applies only if the worktree is still at the commit the run started on.
fn result_is_current(started_at: Option<&str>, now: Option<&str>) -> bool {
    started_at == now
}

/// `spawn_worker` starts a card that is waiting or between workers. A card in validating, ready or
/// done has a live reviewer or is finished: leasing it would fence the reviewer and start a second
/// worker.
fn spawn_lane_refusal(id: i64, lane: &str) -> Option<String> {
    (!matches!(lane, "inbox" | "building" | "needs_you")).then(|| format!("card #{id} is in {lane}: spawn_worker only starts cards in inbox, building or needs_you"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// `board_list`'s git and ADR reads are a job: building it reads nothing, calling it (the background closure) reads once.
    #[test]
    fn board_list_reads_happen_only_inside_the_job() {
        let (git_calls, adr_calls) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (g, a) = (git_calls.clone(), adr_calls.clone());
        let job = board_reads_job(
            None,
            move || {
                g.fetch_add(1, Ordering::SeqCst);
                Some("develop".into())
            },
            move || {
                a.fetch_add(1, Ordering::SeqCst);
                vec![(1, "t".into(), "accepted".into(), PathBuf::from("docs/adr/0001-t.md"))]
            },
        );
        assert_eq!((git_calls.load(Ordering::SeqCst), adr_calls.load(Ordering::SeqCst)), (0, 0), "nothing is read while the job is only built");
        let reads = std::thread::spawn(job).join().unwrap();
        assert_eq!((git_calls.load(Ordering::SeqCst), adr_calls.load(Ordering::SeqCst)), (1, 1));
        assert_eq!(reads.checked_out.as_deref(), Some("develop"));
        assert_eq!(reads.adrs.len(), 1);
    }

    /// A branch the last Autopilot tick already read is reused: no second git call.
    #[test]
    fn board_list_reuses_the_autopilot_head() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let job = board_reads_job(Some("main".into()), move || { c.fetch_add(1, Ordering::SeqCst); None }, Vec::new);
        assert_eq!(job().checked_out.as_deref(), Some("main"));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    /// The reply body is built from the gathered values alone (no git, no disk).
    #[test]
    fn board_list_body_is_pure() {
        let i = BoardListInputs { project: "/p".into(), base: Some("develop".into()), wip: 1, wip_limit: 3, projects: vec!["/p".into()], cards: json!([]) };
        let out: Value = serde_json::from_str(&board_list_body(&i, BoardReads { checked_out: Some("develop".into()), adrs: vec![(2, "T".into(), "accepted".into(), "f.md".into())] })).unwrap();
        assert_eq!(out["base_branch"], "develop");
        assert_eq!(out["checked_out"], "develop");
        assert_eq!(out["wip_limit"], 3);
        assert_eq!(out["adrs"][0]["n"], 2);
    }

    /// One guard per worktree, the same one every time; two worktrees do not share it.
    #[test]
    fn worktree_guard_is_per_worktree() {
        let a = worktree_guard(std::path::Path::new("/w/a"));
        assert!(Arc::ptr_eq(&a, &worktree_guard(std::path::Path::new("/w/a"))));
        assert!(!Arc::ptr_eq(&a, &worktree_guard(std::path::Path::new("/w/b"))));
    }

    /// Lane changes the store makes itself (lease, expiry) must be seen as moves, so plugins hear them.
    #[test]
    fn lease_and_expiry_lane_changes_are_reported_as_moves() {
        use moe_db::{Db, NewCard};
        let db = Db::memory().unwrap();
        let id = db.add_card(&NewCard { project: "p".into(), title: "c".into(), ..Default::default() }).unwrap();
        let mut events: Vec<(String, String)> = vec![];
        let mut record = |before: &str, db: &Db| {
            let card = db.card(id).unwrap();
            if let Some(from) = super::moved_from(before, &card) {
                events.push((from.into(), card.lane));
            }
        };
        db.lease(id, "w1", None, None, std::time::Duration::from_secs(60)).unwrap();
        record("inbox", &db);
        record("building", &db); // nothing moved: no event
        assert_eq!(db.expire_leases(moe_db::now() + 3600).unwrap(), vec![id]);
        record("building", &db);
        assert_eq!(events, vec![("inbox".into(), "building".into()), ("building".into(), "inbox".into())]);
        assert!(super::frees_target("building", "inbox"), "expiry frees the idle target like a move to the inbox");
    }

    #[test]
    fn spawn_only_starts_cards_in_inbox_building_or_needs_you() {
        for lane in ["inbox", "building", "needs_you"] {
            assert_eq!(super::spawn_lane_refusal(1, lane), None, "{lane}");
        }
        for lane in ["validating", "ready", "done"] {
            let e = super::spawn_lane_refusal(1, lane).unwrap();
            assert!(e.contains(lane), "{e}");
        }
    }

    #[test]
    fn a_card_without_a_worktree_uses_the_project_for_start_and_end_heads() {
        use moe_db::{Db, NewCard};
        let db = Db::memory().unwrap();
        let id = db.add_card(&NewCard { project: "/some/project".into(), title: "t".into(), ..Default::default() }).unwrap();
        let card = db.card(id).unwrap();
        assert!(card.worktree.is_none());
        assert_eq!(super::card_dir(&card), std::path::PathBuf::from("/some/project"));
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let (a, b) = (super::head_of(here), super::head_of(&super::card_dir(&card_with_dir(here))));
        assert!(super::result_is_current(a.as_deref(), b.as_deref()), "same dir, same HEAD: result applies");
    }

    fn card_with_dir(dir: &std::path::Path) -> moe_db::Card {
        use moe_db::{Db, NewCard};
        let db = Db::memory().unwrap();
        let id = db.add_card(&NewCard { project: dir.display().to_string(), title: "t".into(), ..Default::default() }).unwrap();
        db.card(id).unwrap()
    }

    #[test]
    fn a_gate_result_for_other_code_is_ignored() {
        use super::result_is_current;
        assert!(result_is_current(Some("abc"), Some("abc")));
        assert!(!result_is_current(Some("abc"), Some("def")), "HEAD moved: stale result");
        assert!(!result_is_current(Some("abc"), None));
    }

    #[test]
    fn spawn_is_refused_only_when_working_cards_fill_the_limit() {
        use moe_db::{Db, NewCard};
        let db = Db::memory().unwrap();
        let ttl = std::time::Duration::from_secs(60);
        let mut ids = vec![];
        for n in 0..3 {
            let id = db.add_card(&NewCard { project: "p".into(), title: format!("c{n}"), ..Default::default() }).unwrap();
            let e = db.lease(id, &format!("s{n}"), None, None, ttl).unwrap();
            ids.push((id, e));
        }
        assert!(super::wip_refusal(db.wip("p").unwrap(), 0, 3).is_some());
        db.move_card(ids[0].0, "validating", Some(ids[0].1), None).unwrap();
        assert!(super::wip_refusal(db.wip("p").unwrap(), 0, 3).is_none(), "a validating card frees its slot");
    }

    #[test]
    fn running_gates_count_as_busy_for_the_spawn_check() {
        assert!(super::wip_refusal(2, 1, 3).is_some(), "2 workers + 1 gate at limit 3");
        assert!(super::wip_refusal(2, 0, 3).is_none(), "2 workers + 0 gates at limit 3");
    }

    #[test]
    fn target_is_freed_only_when_leaving_work_and_a_full_disk_is_not_a_gate_failure() {
        for (b, a, want) in [("validating", "ready", true), ("building", "inbox", true), ("validating", "done", true), ("validating", "building", false), ("building", "validating", false), ("ready", "done", false), ("validating", "needs_you", false)] {
            assert_eq!(super::frees_target(b, a), want, "{b} -> {a}");
        }
        // gates_done sends this output to needs_you before bump_heal_attempts, so no heal round is counted
        assert!(super::is_no_space(&format!("{}: 1.0 GB livres (gates: x)", crate::orchestra::NO_SPACE)));
        assert!(!super::is_no_space("error[E0308]: mismatched types"));
    }

    #[test]
    fn reviewer_pick_defaults_and_overrides() {
        use super::*;
        // Claude orchestrator, nothing picked: same engine, Sonnet.
        assert_eq!(reviewer_pick(None, None, AgentKind::Claude), (AgentKind::Claude, Some("sonnet".into())));
        // Another engine has no cheap default: its own default model.
        assert_eq!(reviewer_pick(None, None, AgentKind::Codex), (AgentKind::Codex, None));
        assert_eq!(reviewer_pick(None, Some("opus".into()), AgentKind::Claude), (AgentKind::Claude, Some("opus".into())));
        assert_eq!(reviewer_pick(Some("codex"), Some("gpt".into()), AgentKind::Claude), (AgentKind::Codex, Some("gpt".into())));
        assert_eq!(reviewer_pick(Some("claude"), None, AgentKind::Codex), (AgentKind::Claude, Some("sonnet".into())));
        assert_eq!(reviewer_pick(Some("nope"), None, AgentKind::Claude).0, AgentKind::Claude);
    }

    #[test]
    fn a_first_turn_that_never_started_is_resumed() {
        use moe_core::Item;
        let brief = Item::User { text: "brief".into(), images: vec![], at: 0, system: Some("worker".into()) };
        assert!(first_turn_never_started(&[]), "empty transcript");
        assert!(first_turn_never_started(std::slice::from_ref(&brief)), "brief only");
        assert!(!first_turn_never_started(&[brief, Item::Agent { text: "on it".into(), images: vec![] }]), "agent output");
        assert!(needs_brief(false, &[]));
        assert!(!needs_brief(true, &[]), "archived");
    }

    #[test]
    fn roles_limit_the_tools() {
        for role in ["worker", "reviewer"] {
            for t in ["spawn_worker", "integrate", "set_base_branch", "board_add", "board_link_design", "start_session", "spawn_task", "restart_app"] {
                assert!(tool_allowed(role, t, None, None).is_err(), "{role} {t}");
                assert!(tool_allowed("coordinator", t, None, None).is_ok());
            }
            assert!(tool_allowed(role, "board_list", None, None).is_ok());
        }
        for role in ["", UNTRUSTED, "made-up"] {
            for t in ["spawn_worker", "integrate", "restart_app", "start_session", "board_add"] {
                assert!(tool_allowed(role, t, None, None).is_err(), "{role:?} {t}");
            }
            assert!(tool_allowed(role, "board_list", None, None).is_ok());
            assert!(tool_allowed(role, "board_move", Some("building"), Some("ready")).is_err(), "{role:?} cannot ready a card");
        }
        assert!(tool_allowed("chat", "start_session", None, None).is_ok());
        for to in ["building", "validating", "needs_you"] {
            assert!(tool_allowed("worker", "board_move", Some("building"), Some(to)).is_ok(), "{to}");
        }
        for to in ["ready", "done", "inbox", "wontdo"] {
            assert!(tool_allowed("worker", "board_move", Some("building"), Some(to)).is_err(), "{to}");
        }
        assert!(tool_allowed("reviewer", "board_move", Some("validating"), Some("ready")).is_ok());
        assert!(tool_allowed("reviewer", "board_move", Some("validating"), Some("building")).is_ok());
        assert!(tool_allowed("reviewer", "board_move", Some("building"), Some("ready")).is_err());
        assert!(tool_allowed("reviewer", "board_move", Some("validating"), Some("done")).is_err());
        assert!(tool_allowed("coordinator", "board_move", Some("ready"), Some("done")).is_ok());
        // A late reaction to an old failure must not reopen an integrated card (#206).
        for role in ["worker", "reviewer"] {
            for to in ["validating", "building", "needs_you", "ready"] {
                assert!(tool_allowed(role, "board_move", Some("done"), Some(to)).unwrap_err().contains("already integrated"), "{role} {to}");
            }
        }
        for who in ["coordinator", ""] {
            assert!(tool_allowed(who, "board_move", Some("done"), Some("building")).is_ok(), "reopen by {who:?}");
        }
    }

    #[test]
    fn design_replies_stay_on_the_callers_own_card() {
        for role in ["worker", "reviewer"] {
            assert!(own_card_only(role, Some(5), 5).is_ok());
            assert!(own_card_only(role, Some(5), 6).is_err());
            assert!(own_card_only(role, None, 6).is_err());
        }
        assert!(own_card_only("coordinator", None, 6).is_ok());
        assert!(own_card_only(UNTRUSTED, None, 6).is_err());
        assert!(own_card_only("chat", None, 6).is_ok());
    }

    #[test]
    fn a_card_with_any_unarchived_session_refuses_a_second_worker() {
        let s = [("a", false), ("b", true)];
        assert!(holds_session(Some("a"), s.into_iter()), "idle but not archived");
        assert!(!holds_session(Some("b"), s.into_iter()), "archived");
        assert!(!holds_session(Some("z"), s.into_iter()));
        assert!(!holds_session(None, s.into_iter()));
    }

    #[test]
    fn gate_failures_heal_until_the_limit_or_budget() {
        use GateFailureAction::*;
        assert_eq!(decide_gate_failure(1, 3, 0, None), AutoHeal);
        assert_eq!(decide_gate_failure(3, 3, 0, None), AutoHeal);
        assert_eq!(decide_gate_failure(4, 3, 0, None), EscalateLimit);
        assert_eq!(decide_gate_failure(1, 0, 0, None), EscalateLimit, "limit 0 disables auto-heal");
        assert_eq!(decide_gate_failure(1, 3, 500, Some(500)), EscalateBudget);
        assert_eq!(decide_gate_failure(1, 3, 499, Some(500)), AutoHeal);
        assert_eq!(decide_gate_failure(1, 3, 10, Some(0)), AutoHeal, "zero budget means unset");
    }
}

/// A worker or reviewer whose lease epoch is missing, unreadable or no longer the card's lost the card: it may not touch it, its dependencies included. Fails closed.
fn is_fenced(role: &str, epoch: Option<i64>, current: Option<i64>) -> bool {
    (role == "worker" || role == "reviewer") && (epoch.is_none() || current.is_none() || epoch != current)
}

/// Writes `deps` of card `id` only if the caller still holds the card (see `is_fenced`).
fn set_deps_fenced(db: &mut moe_db::Db, role: &str, id: i64, epoch: Option<i64>, deps: &[i64]) -> Result<(), String> {
    if (role == "worker" || role == "reviewer") && epoch.is_none() {
        return Err("lease epoch required to change depends_on".into());
    }
    let current = db.card(id).ok().map(|c| c.lease_epoch);
    if is_fenced(role, epoch, current) {
        return Err(format!("stale lease epoch for card #{id} (or card unreadable); you lost the card"));
    }
    db.set_card_deps(id, deps).map_err(|e| format!("could not update depends_on (check for missing card or cycle): {e}"))
}

#[cfg(test)]
mod fence_tests {
    use super::{is_fenced, set_deps_fenced};

    #[test]
    fn a_stale_epoch_fences_workers_and_reviewers_before_deps_are_written() {
        assert!(is_fenced("worker", Some(1), Some(2)));
        assert!(is_fenced("reviewer", Some(1), Some(2)));
        assert!(!is_fenced("worker", Some(2), Some(2)));
        assert!(!is_fenced("orchestrator", Some(1), Some(2)), "the orchestrator has no lease");
        assert!(!is_fenced("orchestrator", None, None));
        assert!(is_fenced("worker", Some(1), None), "a failed card read fails closed");
        assert!(is_fenced("worker", None, Some(1)), "a missing epoch fails closed");
        assert!(is_fenced("reviewer", None, None));
    }

    #[test]
    fn a_stale_epoch_leaves_card_deps_unchanged() {
        let mut db = moe_db::Db::memory().unwrap();
        let mk = |db: &moe_db::Db, t: &str| db.add_card(&moe_db::NewCard { project: "p".into(), title: t.into(), ..Default::default() }).unwrap();
        let (a, b, c) = (mk(&db, "a"), mk(&db, "b"), mk(&db, "c"));
        db.set_card_deps(c, &[a]).unwrap();
        let e1 = db.lease(c, "w1", None, None, std::time::Duration::from_secs(60)).unwrap();
        assert_eq!(db.expire_leases(i64::MAX / 2).unwrap().len(), 1);
        let e2 = db.lease(c, "w2", None, None, std::time::Duration::from_secs(60)).unwrap();
        assert!(e2 > e1);
        // The fenced worker (old epoch) tries to clear and to rewrite; a missing epoch and an unknown card too.
        assert!(set_deps_fenced(&mut db, "worker", c, Some(e1), &[]).is_err());
        assert!(set_deps_fenced(&mut db, "worker", c, Some(e1), &[b]).is_err());
        assert!(set_deps_fenced(&mut db, "worker", c, None, &[]).is_err());
        assert!(set_deps_fenced(&mut db, "reviewer", 999, Some(1), &[]).is_err());
        assert_eq!(db.card_deps(c).unwrap(), vec![a], "dependencies untouched");
        // The current holder and the orchestrator can still write.
        set_deps_fenced(&mut db, "worker", c, Some(e2), &[b]).unwrap();
        assert_eq!(db.card_deps(c).unwrap(), vec![b]);
        set_deps_fenced(&mut db, "orchestrator", c, None, &[a]).unwrap();
        assert_eq!(db.card_deps(c).unwrap(), vec![a]);
    }
}

/// A worker's "the change is in another repo" hand-off: not a question for the council or the user.
pub(super) fn is_wrong_repo_note(note: &str) -> bool {
    note.trim_start().starts_with("WRONG REPO:")
}

/// `board_add` into an explicit `project` only works for a registered Moe project; the error lists them so the caller can retry.
pub(super) fn check_registered_project(project: &Path, registered: &[PathBuf]) -> Result<(), String> {
    let norm = |p: &Path| p.components().collect::<PathBuf>();
    if registered.iter().any(|r| norm(r) == norm(project)) {
        return Ok(());
    }
    let list = if registered.is_empty() { "none".to_string() } else { registered.iter().map(|r| r.display().to_string()).collect::<Vec<_>>().join(", ") };
    Err(format!("{} is not a registered Moe project, so no card was added. Registered projects: {list}. If the repo is not a Moe project, ask the user to add it instead of guessing.", project.display()))
}

#[cfg(test)]
mod multi_repo_tests {
    use super::*;

    #[test]
    fn wrong_repo_note_is_recognised() {
        assert!(is_wrong_repo_note("  WRONG REPO: /git/knot\nfound it"));
        assert!(!is_wrong_repo_note("which repo?"));
    }

    #[test]
    fn unknown_project_lists_registered_ones() {
        let reg = vec![PathBuf::from("/git/knot"), PathBuf::from("/git/universo")];
        assert!(check_registered_project(Path::new("/git/knot/"), &reg).is_ok());
        let e = check_registered_project(Path::new("/git/other"), &reg).unwrap_err();
        assert!(e.contains("/git/other is not a registered Moe project"), "{e}");
        assert!(e.contains("/git/knot") && e.contains("/git/universo"), "{e}");
    }
}
