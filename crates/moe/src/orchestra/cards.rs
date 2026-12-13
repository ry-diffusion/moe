use std::path::{Path, PathBuf};

use gpui::Context;
use moe_acp::AgentKind;
use moe_db::{Card, NewCard};
use serde_json::Value;

use crate::app::{McpStep, Moe};
use moe_host::edit::SessionEdit;
use moe_host::store;
use moe_host::orchestra::UNTRUSTED;
use moe_host::orchestra::cards::{moved_from, head_of_guarded, own_card_only, BoardListInputs, board_reads_job, board_list_body, MoveArgs, check_registered_project, move_precheck, move_write, moved_message};
use moe_host::orchestra::{base_branch, project_key, git, wip_limit, list_adrs, record_adr, release_adr_number, reserved_adr_numbers, AdrCaller, set_base_branch};



/// The card id a kanban tool names (`7` or `"#7"`).
fn card_arg(a: &Value) -> Result<i64, String> {
    a["card"].as_i64().or_else(|| a["card"].as_str().and_then(|s| s.trim_start_matches('#').parse().ok())).ok_or_else(|| "card is required".to_string())
}

/// A tool step that answers "no such card" or, when the Host has the card, runs `then` on the UI thread. The Host decides it on its own
/// thread and the answer is awaited in a spawn: the UI never waits for the mailbox.
fn if_card_exists(id: i64, then: impl FnOnce(&mut Moe, &mut Context<Moe>) -> Result<String, String> + Send + 'static) -> McpStep {
    McpStep::Later(Box::new(move || {
        Box::new(move |this, cx| {
            let exists = this.hcall_async("card_exists", move |host| host.cached_card(id).is_some());
            let (tx, rx) = futures::channel::oneshot::channel();
            cx.spawn(async move |this, cx| {
                let closing = || "moe is closing".to_string();
                let reply = match exists.await {
                    Some(true) => this.update(cx, then).unwrap_or_else(|_| Err(closing())),
                    Some(false) => Err("no such card".to_string()),
                    None => Err(closing()),
                };
                let _ = tx.send(reply);
            })
            .detach();
            Ok(rx)
        })
    }))
}


impl Moe {
    /// Moves a card from the UI (no lease epoch): the Host changes the cards cache, queues the write on moe-io and plans what follows, in one
    /// message; the shell reacts (gates, notes, plugins) when the answer lands. The card (as it is after the move) comes by the task, which
    /// the UI never waits for; a caller that does not care detaches it. A move that carries a lease epoch is a fenced check-and-set: it goes
    /// through `move_step`, never through here.
    pub(crate) fn move_card_task(&mut self, id: i64, lane: &str, note: Option<&str>, cx: &mut Context<Self>) -> gpui::Task<Result<Card, String>> {
        let (lane_w, note_w) = (lane.to_string(), note.map(str::to_string));
        let reply = self.hcall_async("move_card", move |host| host.move_card_planned(id, &lane_w, note_w.as_deref()));
        cx.spawn(async move |this, cx| {
            let moved = reply.await.ok_or_else(|| "moe is closing".to_string())??;
            this.update(cx, |this, cx| {
                this.door_take_snapshot();
                this.after_card_moved(moved, cx)
            })
            .map_err(|_| "moe is closing".to_string())
        })
    }

    /// A move the Host made and ran (its cache, the queued write and everything that follows, in one message): the board view goes to the
    /// mirrors and the window repaints.
    pub(crate) fn after_card_moved(&mut self, moved: moe_host::orchestra::cards::CardMoved, cx: &mut Context<Self>) -> Card {
        let moe_host::orchestra::cards::CardMoved { card, view } = moved;
        self.hub.card_changed(view);
        cx.notify();
        self.board_changed(cx);
        card
    }

    /// The cards cache and the board hub, in place (a test puts a card there; the Host does it itself when it spawns a worker, card #533).
    #[cfg(test)]
    pub(crate) fn put_card_in_cache(&mut self, card: &Card) {
        self.publish_card(card);
        self.door_put_card_in_cache(card);
    }

    /// The async door of a user's move (card #510): the Host moves and plans in one message, the shell runs what follows when the
    /// answer lands. Nothing here waits: a busy actor delays the confirmation, never the click.
    pub(crate) fn move_card_async(&mut self, id: i64, lane: &str, note: Option<&str>, cx: &mut Context<Self>) {
        // Optimistic: the board shows the new lane now; the Host's answer confirms it (its event replaces the guess) or the guess is undone.
        let guess = moe_proto::Lane::from_code(lane).and_then(|new| {
            let bc = self.board_client.as_mut()?;
            bc.1.show_lane(id, new).map(|old| (new, old))
        });
        if guess.is_some() {
            cx.notify();
        }
        let moved = self.move_card_task(id, lane, note, cx);
        cx.spawn(async move |this, cx| {
            let Err(e) = moved.await else { return };
            tracing::warn!(card = id, error = %e, "card not moved");
            if let Some((new, old)) = guess {
                let _ = this.update(cx, |this, cx| {
                    if let Some(bc) = this.board_client.as_mut() {
                        bc.1.undo_lane(id, new, old);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// A worker that lost its card: stop its agent so it can't keep writing to the worktree (conversation kept).
    pub(crate) fn stop_fenced_worker(&mut self, wid: u64, cx: &mut Context<Self>) {
        if self.door_sessions().get(wid).is_some_and(moe_proto::SessionRead::running) {
            self.cancel_turn(wid, cx);
        }
        self.door_halt_fenced_worker(wid);
    }

    /// For lane changes the store makes itself (a lease takes inbox → building, an expiry building →
    /// inbox): re-reads the card and tells the plugins if its lane really differs from `from`.
    pub(crate) fn card_lane_changed(&self, id: i64, from: &str) {
        // The Host re-reads its cache and tells the plugins in one message.
        let from = from.to_owned();
        self.hpost("card_lane_changed", move |host| {
            if let Some(card) = host.cached_card(id)
                && let Some(from) = moved_from(&from, &card)
            {
                host.plugins.card_moved(&card, from);
            }
        });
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
                self.move_card_task(card.id, "needs_you", Some(&why), cx).detach();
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
                self.door_run_card_gates(card);
            }
            r::ValidatingPlan::Reviewer(sha) => {
                moe_host::store::log_card("gate log", card.id, "gate", &format!("Moe restarted after the gates passed at {sha}: starting the reviewer again ({})", r::RESUMED));
                self.spawn_reviewer(&card, cx);
            }
            r::ValidatingPlan::NeedsYou(note) => {
                self.move_card_task(card.id, "needs_you", Some(&note), cx).detach();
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

    /// The gates passed: the Host starts the clean-context reviewer (card #534). Posted; it never waits.
    fn spawn_reviewer(&mut self, card: &Card, _cx: &mut Context<Self>) {
        self.door_spawn_reviewer(card.clone());
    }

    /// On launch: a worker that never got its first turn (no holder, no ACP session, no agent output) gets its brief again.
    pub(crate) fn resume_unbriefed_workers(&mut self, cx: &mut Context<Self>) {
        let todo = self.door_unbriefed_workers();
        cx.spawn(async move |this, cx| {
            let todo = todo.await;
            let Ok(cards) = this.update(cx, |this, _| todo.iter().map(|&(_, id)| this.door_card_now(id)).collect::<Vec<_>>()) else { return };
            let mut found = Vec::with_capacity(todo.len());
            for ((sid, id), card) in todo.into_iter().zip(cards) {
                found.push((sid, id, card.await.flatten()));
            }
            let _ = this.update(cx, |this, _| {
                for (sid, id, card) in found {
                    let Some(card) = card else { continue };
                    if card.lane == "done" || card.session_key != this.door_session_key(sid) {
                        continue;
                    }
                    let (Some(base), Some(brief)) = (base_branch(std::path::Path::new(&card.project)), moe_host::orchestra::autopilot::last_brief(id)) else { continue };
                    // The unsent brief is already in the transcript; sending it again must not show it twice.
                    this.post_edit(sid, SessionEdit::PopUnsentBrief);
                    tracing::info!(sid, card = id, "resuming a worker whose brief never went out");
                    this.door_start_worker_brief(sid, id, PathBuf::from(&card.project), base, card.lease_epoch, brief);
                }
            });
        })
        .detach();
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
    pub fn board_tool(&mut self, tool: &str, a: &Value, from: Option<u64>) -> Result<String, String> {
        // Every kanban tool names its project (the caller's own when it is not given).
        a["project"].as_str().map(PathBuf::from).or_else(|| from.and_then(|f| self.project_of(f))).ok_or("project is required (absolute path)")?;
        match tool {
            "board_decide" => {
                let id = card_arg(a)?;
                let text = a["text"].as_str().ok_or("text is required")?;
                Ok(Self::decide_card(id, text))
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
                let (snap, query) = (self.door_snapshot(), moe_host::orchestra::BoardQuery::from_args(a));
                let mut inputs = BoardListInputs {
                    project: project.clone(),
                    base: base_branch(&project),
                    // Read in the job below, off the UI thread.
                    wip: 0,
                    wip_limit: wip_limit(&project),
                    projects: self.door_projects(),
                    cards: serde_json::Value::Null,
                };
                let recent_head = self.door_recent_head(&project);
                Ok(McpStep::Background(Box::new(move || {
                    // Answered by the Host while this job runs off the UI thread.
                    let recent_head = futures::executor::block_on(recent_head);
                    let p = project.clone();
                    // The cards and the WIP count are read from the database here, off the UI thread, and so is the cards' view
                    // (it reads the dependencies); the workers' status comes from the snapshot (display only).
                    let cards = Self::board_cards(&project);
                    inputs.wip = store::read("wip", |db| db.wip(&project_key(&project))).unwrap_or(0);
                    inputs.cards = moe_host::orchestra::cards_view(&cards, &snap.sessions, &query);
                    let reads = board_reads_job(recent_head, move || git(&project, &["symbolic-ref", "--short", "HEAD"]).ok(), move || list_adrs(&p))();
                    Box::new(move |_, _| Ok(board_list_body(&inputs, reads)))
                })))
            }
            "board_link_design" => {
                let id = card_arg(a)?;
                let refs = moe_host::design_link::parse_refs(&a["design"])?;
                if refs.is_empty() {
                    return Err("design needs at least one {doc, frame}".into());
                }
                Ok(if_card_exists(id, move |this, cx| {
                    let n = refs.len();
                    this.link_designs(id, refs, cx);
                    Ok(format!("linking {n} frame(s) to card #{id}; FigCraft is read in the background"))
                }))
            }
            "board_design_reply" => {
                let id = card_arg(a)?;
                let (caller_role, caller_card) = (self.caller_role(from), from.and_then(|f| self.door_session_card(f)));
                own_card_only(&caller_role, caller_card, id)?;
                let thread = a["thread"].as_i64().ok_or("thread (the comment thread id) is required")?;
                let text = a["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or("text is required")?.to_string();
                let agent = if caller_role == "coordinator" { "Moe orchestrator".to_string() } else { format!("Moe {caller_role} #{id}") };
                Ok(if_card_exists(id, move |_this, cx| {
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
                }))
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
                // Number, reservation and file are done in the background (git, disk, database); what to do with
                // the commit (defer behind an integrate, or commit now) is decided after, on the main thread.
                // A worker's ADR goes into its own worktree and travels with its branch; the orchestrator's is
                // committed by Moe on the base checkout, or refused (card #572).
                let a = a.clone();
                let base = base_branch(&project);
                if let Some(n) = a["release"].as_u64() {
                    if self.caller_role(from) == "worker" {
                        return Err("only the orchestrator releases a reserved ADR number".into());
                    }
                    let n = u32::try_from(n).map_err(|_| "release is not an ADR number")?;
                    return Ok(McpStep::Background(Box::new(move || {
                        let freed = release_adr_number(&project, n);
                        Box::new(move |_, _| if freed { Ok(format!("ADR number {n:04} released")) } else { Err(format!("ADR number {n:04} is not reserved")) })
                    })));
                }
                let is_worker = self.caller_role(from) == "worker";
                let worker_card = if is_worker { from.and_then(|f| self.door_session_card(f)) } else { None };
                if is_worker && worker_card.is_none() {
                    return Err("this worker has no card, so there is no worktree to write the ADR in".into());
                }
                let card = a["card"].as_i64().or(worker_card);
                Ok(McpStep::Background(Box::new(move || {
                    let who = match worker_card {
                        Some(c) => {
                            let wt = store::read("card worktree", |db| db.card(c)).and_then(|k| k.worktree).map_or_else(|| moe_host::orchestra::worktree_dir(&project, c), PathBuf::from);
                            Ok(AdrCaller::Worker { worktree: wt })
                        }
                        None => Ok(AdrCaller::Orchestrator),
                    };
                    let recorded = who.and_then(|w| record_adr(&project, base.as_deref(), &w, card, &a));
                    let held = reserved_adr_numbers(&project);
                    Box::new(move |this, _cx| {
                        let rec = recorded?;
                        if let Some(c) = card {
                            moe_host::store::log_card("decision", c, "decision", &format!("ADR {}", rec.file.display()));
                        }
                        let held = held.iter().map(|(n, c, _)| format!("{n:04}{}", c.map_or(String::new(), |c| format!(" (#{c})")))).collect::<Vec<_>>().join(", ");
                        let reserved = format!("Numbers reserved so far (unreleased): {held}.");
                        let Some(commit) = rec.commit else {
                            return Ok(format!("ADR {:04} written in your worktree: {}. Commit it with your work, it goes with the card's branch. {reserved}", rec.number, rec.file.display()));
                        };
                        // The Host decides on its own state (an integrate holds the checkout: commit once it ends).
                        this.door_adr_written(project.clone(), card, commit);
                        Ok(format!("ADR {:04} written: {} (committed as docs(adr) in the background, or right after an integrate that holds the checkout; a failure is logged as a note on the card). {reserved}", rec.number, rec.file.display()))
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
                    let recent = futures::executor::block_on(recent);
                    let free = recent.or_else(|| moe_host::orchestra::autopilot::free_bytes(&moe_db::data_dir()));
                    Box::new(move |this, cx| this.spawn_worker_now(&project, &a, from, free, cx))
                })))
            }
            "integrate" => {
                let id = a["card"].as_i64().or_else(|| a["card"].as_str().and_then(|s| s.trim_start_matches('#').parse().ok())).ok_or("card is required")?;
                // The Host decides and starts it (card #511): the reply is the refusal or "integrating ...", and the end comes by Done.
                Ok(McpStep::Later(Box::new(move || {
                    Box::new(move |this, cx| {
                        let reply = this.integrate_async(id, &project);
                        let (tx, rx) = futures::channel::oneshot::channel();
                        cx.spawn(async move |_, _| {
                            let _ = tx.send(reply.await);
                        })
                        .detach();
                        Ok(rx)
                    })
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
        let caller_role = if user { "user".to_string() } else { self.caller_role(from) };
        let caller_card = from.and_then(|f| self.door_session_card(f));
        move_precheck(&caller_role, caller_card, args.id, args.epoch)?;
        let (id, note) = (args.id, args.note.clone());
        Ok(McpStep::Later(Box::new(move || {
            let role = caller_role.clone();
            let moved = futures::executor::block_on(store::call("move card", {
                let args = args;
                move |db| move_write(db, &role, &args)
            }));
            Box::new(move |this, cx| {
                let (before, c) = moved.ok_or("could not update depends_on (check for missing card or cycle)")??;
                // The fenced write landed: the cache, the plan, its execution and the board view are one message to the Host, answered to this spawn.
                let landed = this.door_card_landed(&before, &c, note.as_deref(), &caller_role);
                let (tx, rx) = futures::channel::oneshot::channel();
                cx.spawn(async move |this, cx| {
                    let reply = match landed.await {
                        Some(moved) => this.update(cx, |this, cx| {
                            this.door_take_snapshot();
                            Ok(moved_message(&this.after_card_moved(moved, cx)))
                        }).unwrap_or_else(|_| Err("moe is closing".into())),
                        None => Err("moe is closing".into()),
                    };
                    let _ = tx.send(reply);
                })
                .detach();
                let _ = id;
                Ok(rx)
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

    /// `spawn_worker`, once the disk reading is in hand (`free`: free bytes of Moe's data volume). The Host decides and does all of it (card #533:
    /// the refusals, the consequences gate, the session, the lease, the worktree and the brief); the window only asks and waits for the answer
    /// off the UI thread. MCP gets `free` from a background read ([`Self::board_deferred`]); Autopilot passes the value its tick already read.
    pub(super) fn spawn_worker_now(&mut self, project: &Path, a: &Value, from: Option<u64>, free: Option<u64>, cx: &mut Context<Self>) -> Result<futures::channel::oneshot::Receiver<Result<String, String>>, String> {
        let card = a["card"].as_i64().or_else(|| a["card"].as_str().and_then(|s| s.trim_start_matches('#').parse().ok())).ok_or_else(|| "card is required".to_string())?;
        let brief = a["brief"].as_str().or(a["prompt"].as_str()).ok_or("brief is required")?.to_string();
        let req = moe_host::orchestra::spawn::SpawnRequest { project: project.to_path_buf(), card, brief, acknowledged: a["acknowledged"].as_bool().unwrap_or(false), agent: a["agent"].as_str().and_then(AgentKind::from_code), from, free };
        let asked = self.hcall_async("spawn_worker", move |host| host.spawn_worker(req));
        let (tx, rx) = futures::channel::oneshot::channel();
        cx.spawn(async move |_, _| {
            let answer = match asked.await {
                Some(inner) => inner.await.unwrap_or_else(|_| Err("moe is closing".into())),
                None => Err("moe is closing".into()),
            };
            let _ = tx.send(answer);
        })
        .detach();
        Ok(rx)
    }
}
