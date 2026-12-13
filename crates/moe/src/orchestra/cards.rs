use std::path::PathBuf;

use gpui::Context;
use moe_db::Card;

use crate::app::{McpStep, Moe};
use moe_host::edit::SessionEdit;
use moe_host::store;
use moe_host::orchestra::UNTRUSTED;
use moe_host::orchestra::cards::{moved_from, head_of_guarded, MoveArgs, move_precheck, move_write, moved_message};
use moe_host::orchestra::base_branch;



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
}
