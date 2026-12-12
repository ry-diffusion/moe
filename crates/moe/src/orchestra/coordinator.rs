use std::path::{Path, PathBuf};
use gpui::Context;
use crate::app::Moe;
use moe_host::edit::{Assign, SessionEdit};
use moe_host::orchestra::{is_worker_worktree, role_pick, coordinator_prompt};

impl Moe {
    /// Switches the orchestrator on for a project (or opens its coordinator). A new one is created when the board is read, off the UI
    /// thread, and selected when it exists.
    pub fn start_orchestrator(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        if is_worker_worktree(&project) {
            tracing::warn!(project = %project.display(), "no orchestrator for a worker's worktree");
            return;
        }
        if let Some(id) = self.coordinator(&project) {
            self.select(id, cx);
            return;
        }
        let created = self.spawn_coordinator(project, None, cx);
        cx.spawn(async move |this, cx| {
            if let Some(id) = created.await {
                let _ = this.update(cx, |this, cx| this.select(id, cx));
            }
        })
        .detach();
    }

    /// Creates the project's coordinator without leaving the current view. The id comes by the future: the board is read first, off the UI
    /// thread, and the session is made when it is here (`None`: the Host is gone).
    pub(crate) fn spawn_coordinator(&mut self, project: PathBuf, request: Option<String>, cx: &mut Context<Self>) -> gpui::Task<Option<u64>> {
        cx.spawn(async move |this, cx| {
            let p = project.clone();
            let cards = moe_host::store::call("coordinator cards", move |db| db.cards(Some(&moe_host::orchestra::project_key(&p)))).await.unwrap_or_default();
            let board_now = this.update(cx, |this, _| this.door_cards_json(cards)).ok()?.await?;
            this.update(cx, |this, cx| this.create_coordinator(project, request, &board_now, cx)).ok()
        })
    }

    /// The session itself, once the board is known. The user stays where they are *now*, not where they were when they asked.
    fn create_coordinator(&mut self, project: PathBuf, request: Option<String>, board_now: &serde_json::Value, cx: &mut Context<Self>) -> u64 {
        let (current, board, nav) = (self.door_current_id(), self.board.clone(), self.nav.clone());
        // The project's (or global) main agent and model, if the user picked them.
        let (agent, model) = role_pick(&project, "orch");
        let agent = agent.unwrap_or(self.agent);
        let id = self.create_session(agent, project.clone(), None, cx);
        let title = self.i18n.t("orchestrator");
        self.edit(id, SessionEdit::Assign(Assign { role: Some("coordinator"), title: Some(title), level: Some(moe_core::Level::Off), model, ..Default::default() }));
        self.save(id);
        tracing::info!(id, project = %project.display(), "orchestrator started");
        let instructions = coordinator_prompt(&project, board_now);
        match request {
            // One message: the instructions ride ahead of the user's request (two prompts in
            // a row would start two turns); the transcript shows both, the request as a bubble.
            Some(r) => {
                self.edit(id, SessionEdit::Assign(Assign { brief: Some(instructions), ..Default::default() }));
                self.send_user(id, r, vec![], cx);
            }
            // Opened from the sidebar: nothing is sent until the user writes; their first
            // message carries the instructions (no turn spent on a greeting).
            None => {
                self.edit(id, SessionEdit::Assign(Assign { brief: Some(instructions), ..Default::default() }));
            }
        }
        // create_session selects the new session; stay where the user was.
        self.door_set_current(current);
        self.board = board;
        self.nav = nav;
        self.save_nav();
        cx.notify();
        id
    }

    /// Makes a chat session its project's orchestrator, keeping its conversation. A previous
    /// coordinator of the project is stopped and archived; the instructions ride on the next message.
    pub fn promote_to_orchestrator(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(project) = self.door_chat_cwd(id) else { return };
        if is_worker_worktree(&project) {
            tracing::warn!(project = %project.display(), "no orchestrator for a worker's worktree");
            return;
        }
        if self.coordinator(&project).is_some() {
            self.stop_orchestrator(&project, cx);
        }
        cx.spawn(async move |this, cx| {
            let p = project.clone();
            let cards = moe_host::store::call("coordinator cards", move |db| db.cards(Some(&moe_host::orchestra::project_key(&p)))).await.unwrap_or_default();
            let Some(board) = this.update(cx, |this, _| this.door_cards_json(cards)).ok()?.await else { return Some(()) };
            this.update(cx, |this, cx| {
                let instructions = coordinator_prompt(&project, &board);
                let title = this.i18n.t("orchestrator");
                let promoted = Assign { role: Some("coordinator"), title: Some(title), level: Some(moe_core::Level::Off), brief: Some(instructions), ..Default::default() };
                if this.edit(id, SessionEdit::Assign(promoted)).is_none() {
                    return;
                }
                this.save(id);
                tracing::info!(id, project = %project.display(), "session promoted to orchestrator");
                this.board_changed(cx);
            })
            .ok()
        })
        .detach();
    }

    /// Switches the orchestrator off: its session is stopped and archived; workers already
    /// running keep their cards until they finish.
    pub fn stop_orchestrator(&mut self, project: &Path, cx: &mut Context<Self>) {
        let Some(cid) = self.coordinator(project) else { return };
        self.edit(cid, SessionEdit::HaltAndArchive);
        self.door_forget_coordinator(cid);
        self.save(cid);
        tracing::info!(project = %project.display(), cid, "orchestrator stopped");
        self.board_changed(cx);
    }

    /// Tells the project's coordinator something; queued while it works, urgent first. The Host queues, saves and sends it (card #512).
    pub fn notify_coordinator(&mut self, project: &Path, text: String, urgent: bool, _cx: &mut Context<Self>) {
        let _g = crate::slow::guard("notify_coordinator");
        let project = project.to_path_buf();
        self.hpost("notify_coordinator", move |host| host.notify_coordinator(&project, text, urgent));
    }

    /// Holds a routine event for the digest instead of waking the coordinator. Goes out with the
    /// next waking notice, or alone after the project's delay (the Host's timer). Batching off: wakes at once.
    pub fn note_routine(&mut self, project: &Path, key: String, line: String, full: String, _cx: &mut Context<Self>) {
        let project = project.to_path_buf();
        self.hpost("note_routine", move |host| host.note_routine(&project, key, line, full));
    }

    /// After any card change: refresh cache, repaint and let plugins (Backboard) sync.
    pub fn board_changed(&mut self, cx: &mut Context<Self>) {
        let _g = crate::slow::guard("board_changed");
        self.board_version += 1;
        self.refresh_settings();
        self.refresh_board_async(cx);
        cx.notify();
    }

    /// Re-reads the board on moe-io, in order after every queued write (a plain read connection could miss a
    /// `send` that has not landed and put the old lane back), off the UI thread. Bursts coalesce into one more
    /// read. A snapshot read before an in-place edit of the cards cache is dropped and read again.
    pub(crate) fn refresh_board_async(&mut self, cx: &mut Context<Self>) {
        // The flags (in flight, asked again, edits of the cache) are the Host's, and each step decides on the live value: three
        // messages awaited here, never read from the snapshot (card #535).
        let request = self.door_board_refresh_request();
        cx.spawn(async move |this, cx| {
            if request.await != Some(true) {
                return;
            }
            loop {
                let Ok(edits) = this.update(cx, |this, _| this.door_card_edits()) else { return };
                let Some(edits) = edits.await else { return };
                let snap = moe_host::store::call("board snapshot", |db| moe_host::board::build_board_snapshot(db)).await;
                let Ok(landed) = this.update(cx, |this, _| this.door_board_snapshot_landed(edits)) else { return };
                let (current, mut again) = landed.await.unwrap_or((false, false));
                let applied = match snap {
                    Some(snap) if current => {
                        let Ok(applied) = this.update(cx, |this, _| this.door_apply_board_snapshot(snap, this.hub.board_watched())) else { return };
                        applied.await
                    }
                    Some(_) => {
                        again = true;
                        None
                    }
                    None => None,
                };
                let again = this.update(cx, |this, cx| {
                    if let Some(applied) = applied {
                        this.publish_applied(&applied);
                        this.ensure_consequences(&applied.cards, &applied.revs);
                        this.autopilot_soon(cx);
                    }
                    if !again {
                        this.door_board_refresh_end();
                    }
                    cx.notify();
                    again
                });
                if !again.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }
}
