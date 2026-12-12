//! The one place the shell's session areas ask the Host for things that are not a session read or a `SessionEdit`
//! (card #503, ADR 0061). Every method is a named, typed call: the swap of the Host's owner (#502) replaces the body of
//! each with a Command on the mailbox, and no area file changes. The areas (connect, migrate, retry, load, read, write,
//! send, queue) never write `.host.`; the ratchet in `characterization/host_access.rs` keeps it so.


use std::sync::Arc;

use super::Moe;

impl Moe {
    /// A message that changes the Host: waits for the actor (a handler, never a render), then takes the sessions it published.
    pub(crate) fn hcall<R: Send>(&mut self, name: &'static str, f: impl FnOnce(&mut moe_host::host::Host) -> R + Send) -> R {
        let r = self.host.call(name, f).unwrap_or_else(|| panic!("the host actor is unavailable ({name})"));
        self.snap = self.host.snapshot();
        self.opt_rebuild();
        r
    }

    /// A message that only reads the Host. Not for the render: it waits for the mailbox.
    pub(crate) fn hread<R: Send>(&self, name: &'static str, f: impl FnOnce(&moe_host::host::Host) -> R + Send) -> R {
        self.host.read(name, f).unwrap_or_else(|| panic!("the host actor is unavailable ({name})"))
    }
}

impl Moe {
    /// A message that changes the Host and does not wait (card #505): owned and `'static`, run on the actor in order. The shell does not
    /// touch `self.snap` here: the actor republishes and wakes the UI, which re-reads the snapshot (see `watch_host`).
    pub(crate) fn hpost(&self, name: &'static str, f: impl FnOnce(&mut moe_host::host::Host) + Send + 'static) {
        self.host.post_named(name, f);
    }

    /// Returns once every message posted before it has run (the mailbox is FIFO): the quit and the restart call it before the final save
    /// and before the writer closes, so a post of the queue made just before leaving is not lost. Tests use it as their barrier.
    /// False when the actor is gone.
    pub(crate) fn barrier(&self) -> bool {
        // A message that answers when the actor reaches it: everything posted before it has run. Not `call`/`read` of the handle (card #554).
        futures::executor::block_on(self.host.call_async("barrier", |_| ())).is_some()
    }

    /// Takes the snapshot the actor published last, without drawing.
    pub(crate) fn door_take_snapshot(&mut self) {
        self.snap = self.host.snapshot();
        self.opt_rebuild();
    }

    /// Re-reads the snapshot the actor published and draws it. The wake-up is a hint, the snapshot is the truth: calling this twice,
    /// late or out of order, shows the last state and nothing older.
    pub(crate) fn refresh_snapshot(&mut self, cx: &mut gpui::Context<Self>) {
        let fresh = self.host.snapshot();
        if !Arc::ptr_eq(&fresh, &self.snap) {
            self.snap = fresh;
            self.opt_rebuild();
            self.sync_mirror();
            cx.notify();
        }
    }

    /// Wakes the UI when the actor publishes after a posted message (card #505). Wake-ups coalesce: one flag, one channel message, however
    /// many snapshots the actor published meanwhile; the refresh reads the last.
    pub(crate) fn watch_host(&self, cx: &mut gpui::Context<Self>) {
        use futures::StreamExt as _;
        let pending = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        let flag = pending.clone();
        self.host.set_notifier(move || {
            if !flag.swap(true, std::sync::atomic::Ordering::AcqRel) {
                tx.unbounded_send(()).ok();
            }
        });
        cx.spawn(async move |this, cx| {
            while rx.next().await.is_some() {
                pending.store(false, std::sync::atomic::Ordering::Release);
                if this.update(cx, Self::refresh_snapshot).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// A message with an answer that does not wait: the future resolves with the actor's reply, to be awaited inside a `cx.spawn`
    /// (card #505). The snapshot is already republished when it resolves.
    pub(crate) fn hcall_async<R: Send + 'static, F: FnOnce(&mut moe_host::host::Host) -> R + Send + 'static>(&self, name: &'static str, f: F) -> impl std::future::Future<Output = Option<R>> + Send + 'static + use<R, F> {
        self.host.call_async(name, f)
    }
}

impl Moe {
    /// `SessionEdit`, answered later (card #507): posted now, in order, and awaited inside a `cx.spawn`; the UI thread never waits.
    pub(crate) fn door_edit_async(&self, sid: u64, edit: super::SessionEdit) -> impl std::future::Future<Output = Option<super::Edited>> + Send + 'static + use<> {
        let reply = self.hcall_async("door_edit_async", move |host| host.edit(sid, edit));
        async move { reply.await.flatten() }
    }

    /// `SessionEdit` nobody waits for (card #554): posted in the mailbox's order, the actor republishes and wakes the UI. For the edits whose
    /// `Edited` the caller ignores; a later post of the shell (a save, the queue to persist) runs after it.
    pub(crate) fn door_edit_post(&self, sid: u64, edit: super::SessionEdit) {
        self.hpost("door_edit_post", move |host| {
            host.edit(sid, edit);
        });
    }

    /// After a restart: the Host sends what the coordinators had waiting (card #512).
    pub(crate) fn door_flush_restored_coordinators(&self) {
        self.hpost("flush_restored_coordinators", moe_host::host::Host::flush_restored_coordinators);
    }

    /// Marks `sid`'s transcript loading and reads it off-thread; nothing to wait for.
    pub(crate) fn door_ensure_loaded(&self, sid: u64) {
        self.hpost("door_ensure_loaded", move |host| host.begin_load(sid));
    }
}

impl Moe {
    /// The session's oldest local message goes out when the agent is idle: one posted message, decided and sent on the Host (card #534).
    pub(crate) fn door_send_queued(&self, sid: u64) {
        self.hpost("door_send_queued", move |host| host.send_queued(sid));
    }

    /// The gates passed: the Host starts the reviewer (card #534). Posted.
    pub(crate) fn door_spawn_reviewer(&self, card: moe_db::Card) {
        self.hpost("door_spawn_reviewer", move |host| host.spawn_reviewer(&card));
    }

    /// The setting `auto_archive`, for the turn ends the Host handles with no window (card #534). Posted.
    pub(crate) fn door_set_auto_archive(&self, on: bool) {
        self.hpost("door_set_auto_archive", move |host| host.auto_archive = on);
    }

    /// A steer starts: the session comes back from the archive when it was put there, then the Host builds the request. Whether it was
    /// unarchived, and the request. One message, so a steer decides in the order it was clicked.
    pub(crate) fn door_begin_steer(&self, sid: u64, mid: u64, blocks_of: fn(&moe_host::session::PendingMessage) -> Vec<serde_json::Value>) -> impl std::future::Future<Output = Option<(bool, Option<super::Edited>)>> + Send + 'static + use<> {
        self.hcall_async("door_begin_steer", move |host| {
            let unarchived = host.auto_unarchive(sid);
            (unarchived, host.edit(sid, super::SessionEdit::BeginSteer { mid, blocks_of }))
        })
    }
}

impl Moe {
    // ---- retry (card #458) ----

    /// Posted: the probe, the decision and the booking all happen on the actor.
    pub(crate) fn door_retry_tick(&self, now: i64) {
        self.hpost("door_retry_tick", move |host| host.retry_tick(now));
    }
}

impl Moe {
    // ---- load ----
    pub(crate) fn door_apply_loaded(&self, loaded: Vec<moe_host::store::LoadedTranscript>) -> impl std::future::Future<Output = Option<Vec<u64>>> + Send + 'static + use<> {
        self.hcall_async("door_apply_loaded", move |host| {
        host.apply_loaded(loaded)
        })
    }

    /// The launch probe's branches land on the sessions that had none.
    pub(crate) fn door_fill_branches(&self, branches: std::collections::HashMap<String, String>) {
        self.hpost("door_fill_branches", move |host| {
        for s in &mut host.sessions {
            if s.branch_name.is_none() {
                s.branch_name = branches.get(&s.key).cloned();
            }
        }
        });
    }
}

impl Moe {
    // ---- startup (card #509) ----
    /// Posted: the Host restores the saved sessions, the cuts and the pending queues, loads the transcripts and starts its own timers.
    /// The shell finishes the launch when the load lands by `Done`.
    pub(crate) fn door_startup(&self) {
        self.hpost("door_startup", move |host| {
            host.startup();
        });
    }

    /// Posted: refreshes the settings cache (the Host skips it while one read is in flight).
    pub(crate) fn door_refresh_settings(&self) {
        self.hpost("door_refresh_settings", move |host| {
            host.refresh_settings();
        });
    }

    // ---- queue (ADR 0038) ----
    pub(crate) fn door_persist_pending(&self) {
        self.hpost("door_persist_pending", move |host| {
        host.persist_pending();
        });
    }

    /// A read command, answered by a future (card #545): the Host builds the reply in the mailbox's order, the shell awaits it in a spawn.
    pub(crate) fn door_read_command(&self, cmd: moe_proto::Command, caller: Option<u64>) -> impl std::future::Future<Output = Result<moe_proto::Reply, moe_proto::ProtoError>> + Send + 'static + use<> {
        let version = self.hub.board_version();
        let answer = self.hcall_async("door_read_command", move |host| host.read_command(&cmd, caller, version));
        async move { answer.await.unwrap_or_else(|| Err(moe_proto::ProtoError::new(moe_proto::ErrorCode::Internal, "moe is closing"))) }
    }

    /// A card changed: the Host builds its board view (it keeps the blockers, frames and persona beside the card) and records it for the
    /// clients following the board. Posted (card #535): the view is built where its parts live and nobody waits for it.
    pub(crate) fn door_publish_card(&self, card: &moe_db::Card, shown: moe_host::orchestra::Shown) {
        let (card, hub) = (card.clone(), self.hub.clone());
        self.hpost("door_publish_card", move |host| hub.card_changed(host.card_view(&card, &shown)));
    }
}

impl Moe {
    // ---- write ----
    pub(crate) fn door_delivery_how(&self, user: bool, id: u64, priority: &str) -> Result<moe_host::mcp_rules::Delivery, String> {
        self.hread("door_delivery_how", move |host| {
        host.delivery_how(user, id, priority)
        })
    }

    pub(crate) fn door_sender_label(&self, from: Option<u64>) -> String {
        self.hread("door_sender_label", move |host| {
        host.sender_label(from)
        })
    }

    pub(crate) fn door_start_target(&self, from: Option<u64>, agent: Option<&str>, cwd: Option<std::path::PathBuf>, default_agent: moe_acp::AgentKind, default_cwd: &std::path::Path) -> (moe_acp::AgentKind, std::path::PathBuf) {
        self.hread("door_start_target", move |host| {
        host.start_target(from, agent, cwd, default_agent, default_cwd)
        })
    }

    pub(crate) fn door_name_new_session(&mut self, id: u64, title: Option<&str>, prompt: Option<&str>) {
        let title = title.map(str::to_owned);
        let prompt = prompt.map(str::to_owned);
        self.hcall("door_name_new_session", move |host| {
            let title = title.as_deref();
            let prompt = prompt.as_deref();
        host.name_new_session(id, title, prompt);
        });
    }

    pub(crate) fn door_stop_target(&self, from: Option<u64>, id: u64) -> Result<moe_host::write::StopTarget, String> {
        self.hread("door_stop_target", move |host| {
        host.stop_target(from, id)
        })
    }

    pub(crate) fn door_stash_image(&mut self, img: moe_core::Img) -> moe_proto::ImageRef {
        self.hcall("door_stash_image", move |host| {
        host.stash_image(img)
        })
    }

    pub(crate) fn door_take_stashed(&mut self, r: &moe_proto::ImageRef) -> Result<moe_core::Img, moe_proto::ProtoError> {
        self.hcall("door_take_stashed", move |host| {
        host.take_stashed(r)
        })
    }

    pub(crate) fn door_apply_new_session_choices(&mut self, key: &str, model: Option<String>, effort: Option<String>, perm_mode: Option<String>) {
        let key = key.to_owned();
        self.hcall("door_apply_new_session_choices", move |host| {
            let key = key.as_str();
        host.apply_new_session_choices(key, &model, &effort, &perm_mode);
        });
    }
}

impl Moe {
    // ---- migrate (ADR 0017/0018) ----
    /// The coordinator's prompt for a migration: the board of `cwd` with the sessions on it.
    pub(crate) fn door_coordinator_prompt(&self, cwd: std::path::PathBuf, cards: Vec<moe_db::Card>) -> impl std::future::Future<Output = Option<String>> + Send + 'static + use<> {
        self.hcall_async("door_coordinator_prompt", move |host| {
            let board = moe_host::orchestra::cards_json(&cards, &host.sessions);
            moe_host::orchestra::coordinator_prompt(&cwd, &board)
        })
    }

    pub(crate) fn door_limit_mode(&self) -> moe_core::sleep::LimitMode {
        self.snap.limit_mode
    }

    pub(crate) fn door_agent_profiles(&self) -> Vec<moe_host::accounts::AgentProfile> {
        self.snap.agent_profiles.clone()
    }
}

impl Moe {
    // ---- connect and the turn's end ----
    /// The MCP servers the plugins add to every agent.
    pub(crate) fn door_plugin_mcp_servers(&self) -> Vec<serde_json::Value> {
        self.snap.plugin_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).mcp_servers()
    }

    /// Posted (card #514): the Host migrates the session whole (decision, swap, handoff, cuts, save).
    pub(crate) fn door_migrate(&self, sid: u64, target_agent: moe_acp::AgentKind, target_profile: Option<String>, target_model: Option<String>) {
        self.hpost("door_migrate", move |host| host.migrate_session(sid, target_agent, target_profile, target_model));
    }

    /// Posted (card #508): the Host marks the session, attaches and decides; the shell hears by `Done`.
    pub(crate) fn door_reattach(&self, sid: u64) {
        self.hpost("door_reattach", move |host| host.reattach(sid));
    }

    /// An agent event, whole, as one message (card #537): `None` when a newer connection took over, else the Host's effects for the shell
    /// and what the fold did. The consumer awaits it in its own task, event by event, so the order of the agent's events holds.
    pub(crate) fn door_take_event(&self, sid: u64, generation: u64, ev: moe_acp::Event, lang: moe_i18n::Lang) -> impl std::future::Future<Output = Option<Option<(Vec<moe_host::agent_event::UiEffect>, moe_host::connect::Applied)>>> + Send + 'static + use<> {
        self.hcall_async("door_take_event", move |host| host.take_event(sid, generation, ev, lang))
    }
}

impl Moe {
    // ---- sessions: the read-model and the edit door, and what the session screens ask ----
    /// The read model of the sessions (card #460). #502 replaces what is behind it with the session mirror.
    pub(crate) fn door_sessions(&self) -> &dyn moe_proto::SessionsRead {
        match &self.opt_view {
            Some(v) => v,
            None => &*self.snap,
        }
    }

    pub(crate) fn door_current_id(&self) -> Option<u64> {
        match self.current_pending.get() {
            Some((token, pick)) if token > self.snap.current_token => pick,
            _ => self.snap.current,
        }
    }

    pub(crate) fn door_set_current(&mut self, id: Option<u64>) {
        // Posted, not called (card #510): a click does not wait for the actor. The shell shows its pick until the snapshot that
        // carries the token arrives; the Host runs the picks in the order they were posted.
        self.current_seq += 1;
        let token = self.current_seq;
        self.current_pending.set(Some((token, id)));
        self.hpost("door_set_current", move |host| {
            host.current = id;
            host.current_token = token;
        });
    }

    /// The session on screen as the Host's own type. Kept for the callers that still read `Session` fields; they move to
    /// `current()` (a read model) as they are touched.
    pub(crate) fn door_cur(&self) -> Option<&moe_host::session::Session> {
        self.door_current_id().and_then(|id| match &self.opt_view {
            Some(v) => v.session(id),
            None => self.snap.session(id),
        })
    }

    pub(crate) fn door_save_all(&self) -> moe_host::store::QuitStats {
        // Every post made before the quit (a queue to persist, a save) runs first: the mailbox is FIFO, the barrier makes it explicit.
        self.barrier();
        // The quit is the one place the process waits for the Host on purpose: it must not leave before the last save landed. Not a render
        // and not a handler of a frame, so the wait is not the UI's latency.
        futures::executor::block_on(self.hcall_async("door_save_all", move |host| host.save_all())).unwrap_or_default()
    }

    pub(crate) fn door_save(&self, sid: u64) {
        self.hpost("door_save", move |host| {
        host.save(sid);
        });
    }

    /// Shown at once, decided on the Host, taken back if it refuses (card #536): the sidebar and the header never wait for the actor.
    pub(crate) fn door_rename_session(&mut self, id: u64, title: &str, cx: &mut gpui::Context<Self>) {
        if title.is_empty() {
            return;
        }
        let title = title.to_owned();
        let token = self.opt_begin(super::optimistic::Opt::Rename { id, title: title.clone() });
        let reply = self.hcall_async("door_rename_session", move |host| host.rename_session(id, &title));
        self.opt_settle(token, reply, cx);
    }

    /// From the snapshot (card #536): what a fork starts from.
    pub(crate) fn door_fork_seed(&self, sid: u64, upto: Option<usize>) -> Option<moe_host::sessions::ForkSeed> {
        self.snap.session(sid).map(|s| moe_host::sessions::fork_seed_of(s, upto))
    }

    /// Posted (card #536): the new session exists already (its id came back from the insert), so the Host plants the conversation in it
    /// in the mailbox's order, before anything the shell posts next for it.
    pub(crate) fn door_plant_fork(&self, id: u64, seed: moe_host::sessions::ForkSeed) {
        self.hpost("door_plant_fork", move |host| host.plant_fork(id, seed));
    }

    /// Posted (card #536): the composer is filled from the snapshot's copy of the message, the Host cuts the conversation and saves.
    pub(crate) fn door_rewind_session(&self, sid: u64, idx: usize) {
        self.hpost("door_rewind_session", move |host| {
            host.rewind_session(sid, idx);
        });
    }

    /// Posted: the Host stops the agent and saves, in the mailbox's order (card #536).
    pub(crate) fn door_halt_session(&self, sid: u64) {
        self.hpost("door_halt_session", move |host| host.halt_session(sid));
    }

    pub(crate) fn door_stop_all_agents(&self) {
        self.hpost("door_stop_all_agents", move |host| {
        host.sessions.iter().for_each(moe_host::session::stop_agent);
        });
    }

    /// What a side chat forks from: the main session's agent, folder, title and a markdown of its conversation.
    /// From the snapshot (card #536): the main session's agent, folder, title and a markdown of its conversation.
    pub(crate) fn door_side_fork_source(&self, main: u64) -> Option<(moe_acp::AgentKind, std::path::PathBuf, String, String)> {
        let m = self.snap.session(main)?;
        Some((m.agent, m.cwd.clone(), m.display_title().to_string(), moe_host::sessions::transcript_markdown(m)))
    }

    /// Shown at once, decided on the Host, taken back if it refuses (card #536). One target for the whole set, as the Host computes it
    /// (`archive_target`): the sidebar shows the same.
    pub(crate) fn door_archive_sessions(&mut self, ids: &[u64], cx: &mut gpui::Context<Self>) {
        let target = moe_host::sessions::archive_target(ids.iter().filter_map(|id| self.sessions().get(*id)).map(moe_proto::SessionRead::archived));
        let ids = ids.to_vec();
        let token = self.opt_begin(super::optimistic::Opt::Archive { ids: ids.clone(), target });
        let reply = self.hcall_async("door_archive_sessions", move |host| host.archive_sessions(&ids));
        self.opt_settle(token, reply, cx);
    }

    /// Hidden at once, deleted on the Host; `done` runs with what it removed when the Host answers (the shell forgets its own traces),
    /// and a refusal (nothing deleted) shows the rows again (card #536).
    pub(crate) fn door_delete_sessions(&mut self, ids: Vec<u64>, cx: &mut gpui::Context<Self>, done: impl FnOnce(&mut Self, moe_host::sessions::Deleted, &mut gpui::Context<Self>) + 'static) {
        let token = self.opt_begin(super::optimistic::Opt::Delete { ids: ids.clone() });
        let reply = self.hcall_async("door_delete_sessions", move |host| host.delete_sessions(ids));
        cx.spawn(async move |this, cx| {
            let deleted = reply.await;
            this.update(cx, |this, cx| {
                this.opt_end(token, deleted.as_ref().is_some_and(|d| !d.ids.is_empty()));
                if let Some(d) = deleted.filter(|d| !d.ids.is_empty()) {
                    done(this, d, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Posted (card #536): the Host reorders and remembers it, the sidebar takes the new order from the snapshot.
    pub(crate) fn door_move_session(&self, moved: u64, before: u64) {
        self.hpost("door_move_session", move |host| {
            host.move_session(moved, before);
        });
    }

    /// From the snapshot: the worktrees are published with it, so no wait (card #536).
    pub(crate) fn door_in_worktree(&self, cwd: &std::path::Path) -> bool {
        self.snap.worktrees.values().flatten().any(|w| w.path == cwd)
    }

    /// Shown at once, decided on the Host, taken back if it does not take it (card #552): the id is reserved on the handle, the session is
    /// built here and shown by `Opt::Insert` over the snapshot, and the same session (same key) goes to the actor in the mailbox's order,
    /// before whatever the shell posts next for it. The UI never waits for the actor.
    pub(crate) fn door_insert_session(&mut self, agent: moe_acp::AgentKind, cwd: std::path::PathBuf, parent: Option<u64>, branch: Option<String>, level: moe_core::Level, mode: &str, cx: &mut gpui::Context<Self>) -> u64 {
        let id = self.host.reserve_session_id();
        let session = moe_host::sessions::fresh_session(id, agent, cwd, parent, branch, level, mode);
        let token = self.opt_begin(super::optimistic::Opt::Insert { session: Arc::new(session.read_copy()), prev: self.door_current_id() });
        let reply = self.hcall_async("door_insert_session", move |host| {
            host.adopt_session(session);
            true
        });
        self.opt_settle(token, reply, cx);
        id
    }

    /// Plugins hear that session `sid` took the focus.
    pub(crate) fn door_emit_focus(&self, sid: u64) {
        self.hpost("door_emit_focus", move |host| {
        if let Some(s) = host.session(sid) {
            host.plugins.emit(moe_plugins::wit::Event::Focus(moe_host::plugin_glue::wit_session(s)));
        }
        });
    }

    /// The notices held for coordinator `id` go with its /clear.
    pub(crate) fn door_forget_coord_notices(&self, id: u64) {
        self.hpost("door_forget_coord_notices", move |host| {
        host.coord_queue.remove(&id);
        host.coord_later.remove(&id);
        });
    }
}

impl Moe {
    // ---- sleep (card #151) ----
    /// When the agent account of session `sid` wakes up, if it sleeps.
    pub(crate) fn door_sleep_until(&self, sid: u64) -> Option<i64> {
        self.snap.sleep_until(sid)
    }

    /// Posted: a rejected `rate_limit_event` saw `(agent, profile)` blocked.
    pub(crate) fn door_quota_hit(&self, agent: moe_acp::AgentKind, profile: Option<String>) {
        self.hpost("door_quota_hit", move |host| host.quota_hit(agent, profile.as_deref(), super::sleep::now_secs()));
    }

    /// Posted: "Wake now" on a sleeping session.
    pub(crate) fn door_wake_now(&self, sid: u64) {
        self.hpost("door_wake_now", move |host| host.wake_now(sid));
    }

    /// Posted: the minute tick wakes the agents whose reset has passed (the probe runs off the actor).
    pub(crate) fn door_wake_due(&self) {
        self.hpost("door_wake_due", move |host| host.wake_due(super::sleep::now_secs()));
    }

}

impl Moe {
    // ---- the screens' reads of cards, personas and plugins ----
    pub(crate) fn door_cards_by_id(&self) -> std::sync::Arc<std::collections::HashMap<i64, moe_db::Card>> {
        self.snap.cards_by_id.clone()
    }

    pub(crate) fn door_card(&self, id: i64) -> Option<moe_db::Card> {
        self.snap.cards_by_id.get(&id).cloned()
    }

    pub(crate) fn door_persona(&self, card: i64) -> Option<moe_host::orchestra::personas::PersonaView> {
        self.snap.personas_by_card.get(&card).cloned()
    }

    /// The plugin that is loading now, for the splash.
    pub(crate) fn door_plugins_loading(&self) -> Option<String> {
        self.snap.plugin_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).loading.clone()
    }
}

// ---- orchestration (card #463, ADR 0061): integrate, consequences, council, leases, board ----
// Each call is one Command for the mailbox in #502: owned arguments, owned results, nothing borrowed from the Host.
impl Moe {
    // integrate (ADR 0041, 0043)
    // who is who
    pub(crate) fn door_coordinator(&self, project: &std::path::Path) -> Option<u64> {
        self.snap.coordinator(project)
    }

    pub(crate) fn door_project_of(&self, sid: u64) -> Option<std::path::PathBuf> {
        self.snap.project_of(sid)
    }

    // consequences (ADR 0030, 0052)
    /// The reports run whole on the Host (card #511): the checks, the model calls and the notices; the shell hands it the board.
    pub(crate) fn door_consequences_ensure(&self, all: Vec<moe_db::Card>, revs: moe_host::orchestra::consequences::Revs) {
        self.hpost("door_consequences_ensure", move |host| {
        host.consequences_ensure(&all, &revs);
        });
    }

    pub(crate) fn door_consequences_before_integrate(&self, card: moe_db::Card, retry: bool) {
        self.hpost("door_consequences_before_integrate", move |host| {
        host.consequences_before_integrate(&card, retry);
        });
    }

    /// The council runs whole on the Host (card #511): admit, the model calls off the actor, the decision back on it.
    pub(crate) fn door_council_consider(&self, card: moe_db::Card, subject: moe_host::orchestra::council::Subject, question: String) {
        self.hpost("door_council_consider", move |host| {
        host.council_consider(card, subject, question);
        });
    }

    /// Checks an overturn before the atomic flip, answered by a future (card #537): the decision and its project, or why it is refused.
    pub(crate) fn door_overturn_check(&self, id: i64) -> impl std::future::Future<Output = Option<Result<(moe_db::CouncilDecision, String), moe_host::orchestra::council::OverturnRefusal>>> + Send + 'static + use<> {
        self.hcall_async("door_overturn_check", move |host| host.overturn_check(id))
    }

    /// The flip landed: what it does to the card and the worker, decided on the Host and answered by a future (card #537).
    pub(crate) fn door_overturned(&self, d: moe_db::CouncilDecision, id: i64) -> impl std::future::Future<Output = Option<moe_host::orchestra::council::OverturnPlan>> + Send + 'static + use<> {
        self.hcall_async("door_overturned", move |host| host.overturned(&d, id))
    }

    /// A worker's tool-permission prompt goes to the council (card #537): posted. The Host decides on its own sessions whether the prompt is the
    /// council's to answer (see `Host::permission_question`), and starts the council; the shell waits for nothing.
    pub(crate) fn door_council_permission(&self, project: std::path::PathBuf, sid: u64, idx: usize) {
        self.hpost("door_council_permission", move |host| {
            let Some((question, card_id)) = host.permission_question(sid, idx) else { return };
            let card = card_id.and_then(|id| host.cached_card(id));
            host.council_start(&project, card, moe_host::orchestra::council::Subject::Permission { sid, idx }, question);
        });
    }

    // leases (#314: the check-and-set stays in moe-host's lease_tick_job)
    /// Posted (card #538): in order with the delivery that follows it on the mailbox.
    pub(crate) fn door_auto_unarchive(&self, sid: u64) {
        self.hpost("door_auto_unarchive", move |host| {
        host.auto_unarchive(sid);
        });
    }


    /// The minute pass on the Host (card #510): posted, the shell hears the rest by `Done`.
    pub(crate) fn door_minute_pass(&self, idle_on: bool, auto_archive: bool, now: std::time::SystemTime) {
        self.hpost("door_minute_pass", move |host| host.minute_pass(idle_on, auto_archive, now));
    }

    /// The cards no live session holds are released on the Host; the board is re-read when it released one.
    pub(crate) fn door_release_orphaned_leases(&self) {
        self.hpost("door_release_orphaned_leases", move |host| host.release_orphans());
    }






}

impl Moe {
    // ---- coordinator notices and the board refresh (ADR 0038, 0052) ----
    /// The board as the coordinator's prompt shows it, built on the Host (it names the cards' sessions); answered later, `None` when the Host is gone.
    pub(crate) fn door_cards_json(&self, cards: Vec<moe_db::Card>) -> impl std::future::Future<Output = Option<serde_json::Value>> + Send + 'static + use<> {
        self.hcall_async("door_cards_json", move |host| moe_host::orchestra::cards_json(&cards, &host.sessions))
    }

    /// The folder of the chat session `id`, when it is a chat (the one a promotion makes the orchestrator).
    pub(crate) fn door_chat_cwd(&self, id: u64) -> Option<std::path::PathBuf> {
        self.snap.sessions.iter().find(|s| s.id == id && s.role == "chat").map(|s| s.cwd.clone())
    }

    pub(crate) fn door_forget_coordinator(&self, cid: u64) {
        self.hpost("door_forget_coordinator", move |host| {
        host.forget_coordinator(cid);
        });
    }

    /// Asks for a board read (card #535): true when the caller starts one, false when one is in flight (it will run once more). A decision
    /// on the live flags, so it is one message answered later, in order with the posts before it.
    pub(crate) fn door_board_refresh_request(&self) -> impl std::future::Future<Output = Option<bool>> + Send + 'static + use<> {
        self.hcall_async("door_board_refresh_request", move |host| {
            if host.board_inflight {
                host.board_again = true;
                return false;
            }
            host.board_inflight = true;
            true
        })
    }

    /// The count of in-place edits of the cards cache: a snapshot read before one is stale. Answered later.
    pub(crate) fn door_card_edits(&self) -> impl std::future::Future<Output = Option<u64>> + Send + 'static + use<> {
        self.hcall_async("door_card_edits", move |host| host.card_edits)
    }

    pub(crate) fn door_board_refresh_end(&self) {
        self.hpost("door_board_refresh_end", move |host| {
        host.board_inflight = false;
        });
    }

}

impl Moe {
    // ---- autopilot (ADR 0052) ----
    /// The project's cards in the board's order, from the snapshot: for display only (card #535). A decision that needs the live board is
    /// a message to the Host (`Host::project_cards` on the actor).
    pub(crate) fn door_project_cards(&self, project: &std::path::Path) -> Vec<moe_db::Card> {
        let key = moe_host::orchestra::project_key(project);
        self.snap.cards_sorted.iter().filter(|c| c.project == key).cloned().collect()
    }

    /// What only the window knows about being quiet (card #533): posted when the composer or a popup changes, so the Host decides alone.
    pub(crate) fn door_window_quiet(&self, typed_text: bool, popup_open: bool) {
        self.hpost("door_window_quiet", move |host| host.set_window_quiet(moe_host::orchestra::state::WindowQuiet { typed_text, popup_open }));
    }

    /// A tick is wanted soon (a board change landed): the Host queues one and runs it (card #533). Posted.
    pub(crate) fn door_autopilot_soon(&self) {
        self.hpost("door_autopilot_soon", moe_host::host::Host::autopilot_soon);
    }

    /// A tick now (the minute pass). Posted: the Host reads, probes, decides and acts on its own.
    pub(crate) fn door_autopilot_tick(&self) {
        self.hpost("door_autopilot_tick", moe_host::host::Host::autopilot_tick);
    }

    pub(crate) fn door_autopilot_postpone(&self) {
        self.hpost("door_autopilot_postpone", move |host| {
        host.autopilot_postpone();
        });
    }

}

impl Moe {
    // ---- cards, spawn and the board tools (ADR 0051) ----


    /// A card as the Host has it now (its cache, the database on a miss), asked as a message and answered later: the decisions that need the
    /// current value wait for this in a spawn, never for the mailbox on the UI thread. `None` when the Host is gone, `Some(None)` for no such card.
    pub(crate) fn door_card_now(&self, id: i64) -> impl std::future::Future<Output = Option<Option<moe_db::Card>>> + Send + 'static + use<> {
        self.hcall_async("door_card_now", move |host| host.cached_card(id))
    }

    /// A card a fenced write moved: into the cache, and the plan and board view of what follows (one message).
    pub(crate) fn door_card_landed(&self, before: &moe_db::Card, card: &moe_db::Card, note: Option<&str>) -> impl std::future::Future<Output = Option<(moe_host::orchestra::cards::MovePlan, moe_proto::CardView)>> + Send + 'static + use<> {
        let (before, card, note) = (before.clone(), card.clone(), note.map(str::to_string));
        self.hcall_async("door_card_landed", move |host| host.card_landed(&before, &card, note.as_deref()))
    }

    /// The card goes into the Host's cache in place, posted: later messages (the mailbox is FIFO) see it.
    #[cfg(test)]
    pub(crate) fn door_put_card_in_cache(&self, card: &moe_db::Card) {
        let card = card.clone();
        self.hpost("door_put_card_in_cache", move |host| host.put_card_in_cache(&card));
    }

    pub(crate) fn door_halt_fenced_worker(&self, wid: u64) {
        self.hpost("door_halt_fenced_worker", move |host| {
        host.halt_fenced_worker(wid);
        });
    }

    /// Plugins with the "board" permission hear a move.
    pub(crate) fn door_plugins_card_moved(&self, card: &moe_db::Card, from: &str) {
        let card = card.clone();
        let from = from.to_owned();
        self.hpost("door_plugins_card_moved", move |host| {
            let card = &card;
            let from = from.as_str();
        host.plugins.card_moved(card, from);
        });
    }

    /// A live, unarchived reviewer session works on `card`.
    pub(crate) fn door_reviewer_live(&self, card: i64) -> bool {
        self.snap.sessions.iter().any(|s| s.role == "reviewer" && s.card_id == Some(card) && !s.archived && s.client.is_some())
    }

    /// The idle workers whose card is still in building and may have lost its last `board_move` (restart resume).
    pub(crate) fn door_workers_to_nudge(&self) -> Vec<u64> {
        let cards = &self.snap.cards_by_id;
        self.snap
            .sessions
            .iter()
            .filter(|s| s.role == "worker")
            .filter_map(|s| {
                let cid = s.card_id?;
                let card = cards.get(&cid)?;
                let owns = card.session_key.as_deref() == Some(s.key.as_str());
                moe_host::orchestra::resume::should_nudge_worker(&card.lane, owns, s.running, !s.queued.is_empty(), !moe_host::orchestra::cards::needs_brief(s.archived, &s.t.items, moe_host::orchestra::cards::ran_before(&s.t)), s.archived).then_some(s.id)
            })
            .collect()
    }

    /// The workers that never got their first turn (no holder, no ACP session, no agent output), with their card.
    pub(crate) fn door_unbriefed_workers(&self) -> Vec<(u64, i64)> {
        self.snap.sessions.iter().filter(|s| s.role == "worker" && s.acp_id.is_none() && s.queued.is_empty() && moe_host::orchestra::cards::needs_brief(s.archived, &s.t.items, moe_host::orchestra::cards::ran_before(&s.t)) && !moe_acp::hold::alive(&s.key)).filter_map(|s| Some((s.id, s.card_id?))).collect()
    }

    /// The session's role (`None` when there is no such session).
    pub(crate) fn door_session_role(&self, sid: u64) -> Option<String> {
        self.snap.session(sid).map(|s| s.role.clone())
    }

    pub(crate) fn door_session_card(&self, sid: u64) -> Option<i64> {
        self.snap.session(sid).and_then(|s| s.card_id)
    }

    pub(crate) fn door_session_key(&self, sid: u64) -> Option<String> {
        self.snap.session(sid).map(|s| s.key.clone())
    }

    pub(crate) fn door_projects(&self) -> Vec<std::path::PathBuf> {
        self.snap.projects.clone()
    }

    /// The sessions as the last snapshot has them, for a view built off the UI thread (the board list's worker status): display only.
    pub(crate) fn door_snapshot(&self) -> Arc<moe_host::actor::Snapshot> {
        self.snap.clone()
    }

    /// The branch the last autopilot tick read (card #538): a future, awaited by the job that needs it off the UI thread.
    pub(crate) fn door_recent_head(&self, project: &std::path::Path) -> impl std::future::Future<Output = Option<String>> + Send + 'static + use<> {
        let project = project.to_path_buf();
        let answer = self.hcall_async("door_recent_head", move |host| host.autopilot.recent_head(&project));
        async move { answer.await.flatten() }
    }

    /// The free bytes the last autopilot tick read: a future, awaited off the UI thread.
    pub(crate) fn door_recent_data_free(&self) -> impl std::future::Future<Output = Option<u64>> + Send + 'static + use<> {
        let answer = self.hcall_async("door_recent_data_free", move |host| host.autopilot.recent_data_free());
        async move { answer.await.flatten() }
    }

    /// A written ADR: the Host commits it or holds it behind an integrate, on its own state (posted, never awaited).
    pub(crate) fn door_adr_written(&self, project: std::path::PathBuf, card: Option<i64>, commit: moe_host::orchestra::AdrCommit) {
        self.hpost("door_adr_written", move |host| {
            host.adr_written(project, card, commit);
        });
    }

    /// A worker whose first turn never started gets its brief again: the Host sets the worktree up and sends it (card #533). Posted.
    pub(crate) fn door_start_worker_brief(&self, sid: u64, id: i64, proj: std::path::PathBuf, base: String, epoch: i64, brief: String) {
        self.hpost("door_start_worker_brief", move |host| host.start_worker_brief(sid, id, proj, base, epoch, brief));
    }

    /// What a session Moe starts on its own begins with (the agent, level and permission mode the user last picked), posted when it changes.
    pub(crate) fn door_new_session_defaults(&self) {
        let defaults = moe_host::orchestra::spawn::NewSessionDefaults { agent: self.agent, level: self.level, perm_mode: self.new_perm_mode.clone() };
        self.hpost("door_new_session_defaults", move |host| host.set_new_session_defaults(defaults));
    }

}

impl Moe {
    // ---- GitHub check monitors (card #464) ----
    /// `watch_pr` whole on the Host (card #535): the key of the caller, then list, stop or start, on the live registry. The answer
    /// arrives later; the MCP reply goes out when it does.
    pub(crate) fn door_watch_pr(&self, sid: u64, args: serde_json::Value) -> impl std::future::Future<Output = Option<Result<String, String>>> + Send + 'static + use<> {
        self.hcall_async("door_watch_pr", move |host| host.watch_pr(sid, &args))
    }

    pub(crate) fn door_start_check_timer(&self) {
        self.hpost("door_start_check_timer", move |host| {
        host.start_check_timer();
        });
    }

    /// Probes the watches still waiting, on the host runtime.
    pub(crate) fn door_probe_pending_checks(&self) {
        self.hpost("door_probe_pending_checks", move |host| {
        host.probe_checks(host.watches_pending());
        });
    }

    /// Probe results applied and the delivery decided on the Host, in one message (card #535): which finished watches send a note and
    /// which are dropped. The shell sends the notes, which needs the window. Answered later.
    pub(crate) fn door_check_results(&self, results: Vec<(String, Result<Option<String>, String>)>) -> impl std::future::Future<Output = Option<Result<moe_host::check_watches::CheckDelivery, String>>> + Send + 'static + use<> {
        self.hcall_async("door_check_results", move |host| host.check_results(results))
    }

    /// Drops the watches whose note went out (or whose session is gone), posted: it runs after the notes that were sent before it.
    pub(crate) fn door_watches_remove(&self, ids: Vec<String>) {
        self.hpost("door_watches_remove", move |host| {
            if let Err(error) = host.watches_remove(&ids) {
                tracing::error!(%error, "could not remove completed check monitors");
            }
        });
    }
}

impl Moe {
    // ---- what the sidebar and the task manager read of the cards cache (card #464) ----
    pub(crate) fn door_card_brief(&self, id: i64) -> Option<super::cache::CardBrief> {
        let c = self.snap.cards_by_id.get(&id)?;
        Some(super::cache::CardBrief { project: std::path::PathBuf::from(&c.project), branch: c.branch.clone().unwrap_or_default(), done: c.lane == "done" })
    }

    pub(crate) fn door_card_title(&self, id: i64) -> Option<String> {
        self.snap.cards_by_id.get(&id).map(|c| c.title.clone())
    }

    /// (lane, sent back, in review, being integrated)
    pub(crate) fn door_card_badge_state(&self, id: i64) -> Option<(String, bool, bool, bool)> {
        let c = self.snap.cards_by_id.get(&id)?;
        let (back, reviewing) = self.snap.card_flags.get(&id).copied().unwrap_or_default();
        Some((c.lane.clone(), back, reviewing, self.snap.integrating == Some(id)))
    }

    pub(crate) fn door_persona_name(&self, card: i64) -> Option<String> {
        self.snap.personas_by_card.get(&card).map(|p| p.name.clone())
    }

    pub(crate) fn door_worktrees_of(&self, project: &std::path::Path) -> Vec<moe_host::projects::Worktree> {
        self.snap.worktrees.get(project).cloned().unwrap_or_default()
    }

    pub(crate) fn door_keep_awake_hold(&self) -> Option<usize> {
        self.snap.keep_awake_hold
    }
}

impl Moe {
    // ---- caches, frames and the settings refresh (card #464) ----
    #[cfg(test)]
    pub(crate) fn door_set_projects(&self, projects: Vec<std::path::PathBuf>) {
        self.hpost("door_set_projects", move |host| {
        host.projects = projects;
        });
    }

    /// One repaint after `d` (the 60 fps coalescing of streaming updates).
    pub(crate) fn door_frame_after(&self, d: std::time::Duration) {
        self.hpost("door_frame_after", move |host| {
        host.frame_after(d);
        });
    }

    pub(crate) fn door_cards_sorted(&self) -> std::sync::Arc<Vec<moe_db::Card>> {
        self.snap.cards_sorted.clone()
    }
}

impl Moe {
    // ---- plugins, limits and the board snapshot (ADR 0014/0015, card #464) ----
    /// The plugin host's shared UI state (bands, panels, views, load state): an owned handle, locked by the caller.
    pub(crate) fn door_plugin_shared(&self) -> std::sync::Arc<std::sync::Mutex<moe_plugins::Shared>> {
        self.snap.plugin_shared.clone()
    }

    pub(crate) fn door_busy_plugins(&self) -> std::collections::HashSet<String> {
        self.snap.plugin_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).busy.clone()
    }

    pub(crate) fn door_plugin_is_busy(&self, plugin: &str) -> bool {
        self.snap.plugin_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).busy.contains(plugin)
    }

    pub(crate) fn door_take_plugin_notes(&self) -> Vec<moe_plugins::NoteOp> {
        // The notes live in the plugins' shared state, a Mutex the snapshot carries: no wasm runs inside its critical sections.
        std::mem::take(&mut self.snap.plugin_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).notes)
    }

    /// A board snapshot read at `edits` goes into the Host's caches, if it is still current, in ONE message: checked and applied between two
    /// other messages (a user's move edits the cache) it would put an older lane back. Answers the change set (none when the read failed or
    /// went stale) and whether another read was asked meanwhile.
    pub(crate) fn door_apply_board_snapshot(&self, snap: Option<moe_host::board::BoardSnapshot>, edits: u64, watched: bool) -> impl std::future::Future<Output = Option<(Option<moe_host::board::Applied>, bool)>> + Send + 'static + use<> {
        self.hcall_async("door_apply_board_snapshot", move |host| {
            let current = edits == host.card_edits;
            let mut again = std::mem::take(&mut host.board_again);
            let applied = match snap {
                Some(snap) if current => Some(host.apply_board_snapshot(snap, watched)),
                Some(_) => {
                    again = true;
                    None
                }
                None => None,
            };
            (applied, again)
        })
    }

    /// Where a click on `card #id` goes. Posted now, answered later (card #507); `None` when the Host is gone.
    pub(crate) fn door_card_target(&self, id: i64) -> impl std::future::Future<Output = Option<moe_host::plugin_glue::CardTarget>> + Send + 'static + use<> {
        self.hcall_async("door_card_target", move |host| host.card_target(id))
    }

    pub(crate) fn door_plugin_action(&self, plugin: &str, action: String) {
        let plugin = plugin.to_owned();
        self.hpost("door_plugin_action", move |host| {
            let plugin = plugin.as_str();
        host.plugin_action(plugin, action);
        });
    }

    pub(crate) fn door_set_plugin_enabled(&self, name: &str, on: bool, lang: &str) {
        let name = name.to_owned();
        let lang = lang.to_owned();
        self.hpost("door_set_plugin_enabled", move |host| {
            let name = name.as_str();
            let lang = lang.as_str();
        host.set_plugin_enabled(name, on, lang);
        });
    }
}

/// The part of the saved settings the Host owns, as plain owned data (card #464): the shell adds its own window state.
pub(crate) struct HostSettings {
    pub projects: Vec<std::path::PathBuf>,
    pub plugins: std::collections::BTreeMap<String, bool>,
    pub plugin_approved: std::collections::BTreeMap<String, Vec<String>>,
    pub names: std::collections::BTreeMap<String, String>,
    pub icons: std::collections::BTreeMap<String, String>,
    pub limit_mode: moe_core::sleep::LimitMode,
    pub auto_continue: bool,
    pub keep_awake: moe_host::keep_awake::KeepAwakeMode,
    pub thinking_display: String,
}

impl Moe {
    // ---- settings writes (card #464) ----
    /// Saves the settings: `build` gets the Host's half (projects, plugins, names, icons, limit mode...) on the actor and returns the
    /// whole; the shell hands its own half over inside the closure, owned. Posted, nothing to wait for (card #507).
    pub(crate) fn door_save_settings(&self, build: impl FnOnce(HostSettings) -> moe_host::settings::Settings + Send + 'static) {
        self.hpost("door_save_settings", move |host| {
            build(HostSettings {
                projects: host.projects.clone(),
                plugins: host.plugin_overrides.clone(),
                plugin_approved: host.plugin_approved.clone(),
                names: host.project_names.clone(),
                icons: host.custom_icons.clone(),
                limit_mode: host.limit_mode,
                auto_continue: host.auto_continue,
                keep_awake: host.keep_awake_mode,
                thinking_display: host.thinking_display.clone(),
            })
            .save();
        });
    }

    pub(crate) fn door_set_keep_awake_mode(&self, mode: moe_host::keep_awake::KeepAwakeMode) {
        self.hpost("door_set_keep_awake_mode", move |host| {
        host.keep_awake_mode = mode;
        });
    }

    pub(crate) fn door_keep_awake_tick(&self) {
        self.hpost("door_keep_awake_tick", move |host| {
        host.keep_awake_tick();
        });
    }

    pub(crate) fn door_set_perm_mode(&self, mode: &str) {
        let mode = mode.to_owned();
        self.hpost("door_set_perm_mode", move |host| {
            let mode = mode.as_str();
        host.set_perm_mode(mode);
        });
    }

    /// `Some(save)` when the pick went to the open session (`save` is the session to persist), `None` when it is for the next new one.
    /// `Host::set_choice`: `None` = for the next new session, `Some(None)` = the open session, nothing to save. The Host saves the session. The outer `None` is a Host that is gone.
    #[allow(clippy::option_option)]
    pub(crate) fn door_set_choice(&self, model: Option<String>, effort: Option<String>) -> impl std::future::Future<Output = Option<Option<Option<u64>>>> + Send + 'static + use<> {
        self.hcall_async("door_set_choice", move |host| {
            let chosen = host.set_choice(&model, &effort);
            if let Some(Some(sid)) = chosen {
                host.save(sid);
            }
            chosen
        })
    }

    /// Posted (card #514): the window's choice reaches the Host, which the next connect and the saved settings read.
    pub(crate) fn door_set_thinking_display(&self, value: String) {
        self.hpost("door_set_thinking_display", move |host| host.thinking_display = value);
    }

    pub(crate) fn door_plugins_set_lang(&self, lang: &str) {
        let lang = lang.to_owned();
        self.hpost("door_plugins_set_lang", move |host| {
            let lang = lang.as_str();
        host.plugins.set_lang(lang);
        if let Some(l) = moe_i18n::Lang::from_code(lang) {
            host.set_lang(l);
        }
        });
    }

    pub(crate) fn door_set_level(&self, level: moe_core::Level) {
        self.hpost("door_set_level", move |host| {
        host.set_level(level);
        });
    }

    pub(crate) fn door_set_agent_unstarted(&self, agent: moe_acp::AgentKind, models: Vec<moe_host::session::ModelOpt>) {
        self.hpost("door_set_agent_unstarted", move |host| {
            if let Some(id) = host.set_agent_unstarted(agent, models) {
                host.save(id);
            }
        });
    }

    pub(crate) fn door_set_auto_continue(&self, on: bool) {
        self.hpost("door_set_auto_continue", move |host| {
        host.auto_continue = on;
        });
    }

    pub(crate) fn door_auto_continue(&self) -> bool {
        self.snap.auto_continue
    }
}

impl Moe {
    // ---- projects and the mirror (card #464) ----
    pub(crate) fn door_plugin_manifests_async(&self) -> impl std::future::Future<Output = Option<Vec<moe_plugins::Manifest>>> + Send + 'static + use<> {
        self.hcall_async("door_plugin_manifests_async", move |host| host.plugins.plugins())
    }

    pub(crate) fn door_plugin_manifests(&self) -> Vec<moe_plugins::Manifest> {
        self.snap.plugin_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).plugins.clone()
    }

    /// Asked of the Host without waiting (card #538): true once per stretch, answered later; `None` when the Host is gone.
    pub(crate) fn door_take_lid_warning(&self) -> impl std::future::Future<Output = Option<bool>> + Send + 'static + use<> {
        self.hcall_async("door_take_lid_warning", move |host| {
        host.take_lid_warning()
        })
    }

    pub(crate) fn door_set_limit_mode(&self, mode: moe_core::sleep::LimitMode) {
        self.hpost("door_set_limit_mode", move |host| {
        host.limit_mode = mode;
        });
    }

    /// Whether the project was new (card #507: posted now, answered later; `None` when the Host is gone).
    pub(crate) fn door_add_project(&self, p: std::path::PathBuf) -> impl std::future::Future<Output = Option<bool>> + Send + 'static + use<> {
        self.hcall_async("door_add_project", move |host| host.add_project(p))
    }

    /// Whether the icon lookup of `project` was reserved now (false: already asked for).
    pub(crate) fn door_icon_begin(&self, project: &std::path::Path) -> impl std::future::Future<Output = Option<bool>> + Send + 'static + use<> {
        let project = project.to_path_buf();
        self.hcall_async("door_icon_begin", move |host| host.icon_begin(&project))
    }

    pub(crate) fn door_icon_found(&self, project: std::path::PathBuf, found: Option<std::path::PathBuf>) {
        self.hpost("door_icon_found", move |host| {
        host.icon_found(project, found);
        });
    }

    pub(crate) fn door_worktrees_found(&self, project: std::path::PathBuf, found: Vec<moe_host::projects::Worktree>) {
        self.hpost("door_worktrees_found", move |host| {
        host.worktrees_found(project, found);
        });
    }

    pub(crate) fn door_project_name(&self, project: &std::path::Path) -> String {
        self.snap.project_name(project)
    }

    pub(crate) fn door_project_icon_file(&self, project: &std::path::Path) -> Option<std::path::PathBuf> {
        self.snap.project_icon_file(project)
    }

    pub(crate) fn door_rename_project(&self, project: &std::path::Path, name: &str) {
        let project = project.to_path_buf();
        let name = name.to_owned();
        self.hpost("door_rename_project", move |host| {
            let project = project.as_path();
            let name = name.as_str();
        host.rename_project(project, name);
        });
    }

    pub(crate) fn door_set_project_icon(&self, project: &std::path::Path, icon: Option<std::path::PathBuf>) {
        let project = project.to_path_buf();
        self.hpost("door_set_project_icon", move |host| {
            let project = project.as_path();
        host.set_project_icon(project, icon);
        });
    }

    pub(crate) fn door_remove_project(&self, project: &std::path::Path) {
        let project = project.to_path_buf();
        self.hpost("door_remove_project", move |host| {
            let project = project.as_path();
        host.remove_project(project);
        });
    }

    pub(crate) fn door_plan_new_project(&self, picked: std::path::PathBuf) -> impl std::future::Future<Output = Option<(std::path::PathBuf, moe_host::projects::NewProjectAction)>> + Send + 'static + use<> {
        self.hcall_async("door_plan_new_project", move |host| host.plan_new_project(picked))
    }
}

impl Moe {
    // ---- permission rules, MCP and the host's change channel (card #464) ----
    /// `AnswerPermission` as one message (card #537): the Host decides the plan and applies it in order; the answer is a future.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn door_answer_permission(&self, session: String, caller: Option<u64>, index: usize, option_id: Option<String>, answers: Option<moe_proto::Answers>, remember: Option<moe_proto::Remember>, skipped: String, lang: moe_i18n::Lang) -> impl std::future::Future<Output = Option<Result<(), moe_proto::ProtoError>>> + Send + 'static + use<> {
        self.hcall_async("door_answer_permission", move |host| host.answer_permission(&session, caller, index, option_id, answers, remember, skipped, &moe_i18n::I18n::new(lang)))
    }

    pub(crate) fn door_set_perm_rules(&self, rules: Vec<moe_core::permrules::PermRule>) {
        self.hpost("door_set_perm_rules", move |host| {
        host.set_perm_rules(rules);
        });
    }

    pub(crate) fn door_resolve_session(&self, v: &str, caller: Option<u64>) -> Result<u64, String> {
        self.hread("door_resolve_session", move |host| {
        host.resolve_session(v, caller)
        })
    }

    /// The Host's half of a sessions-MCP call, as one message (card #537): the caller, the role guard, the target and the read-only tools.
    pub(crate) fn door_mcp_prepare(&self, req: &moe_mcp::Request) -> impl std::future::Future<Output = Option<moe_host::mcp::McpPrepared>> + Send + 'static + use<> {
        let (tool, args, from, token) = (req.tool.clone(), req.args.clone(), req.from.clone(), req.token.clone());
        self.hcall_async("door_mcp_prepare", move |host| host.mcp_prepare(&tool, &args, from.as_deref(), token.as_deref()))
    }

    /// `artifact` as one message (card #537): the Host publishes it and saves the session that made it.
    pub(crate) fn door_publish_artifact(&self, from: Option<u64>, a: serde_json::Value) -> impl std::future::Future<Output = Option<Result<String, String>>> + Send + 'static + use<> {
        self.hcall_async("door_publish_artifact", move |host| {
            let r = host.publish_artifact(from, &a);
            if r.is_ok()
                && let Some(sid) = from
            {
                host.save(sid);
            }
            r
        })
    }

    /// `update_plan`, `mark_chapter` and `wrap_up` as one message (card #537).
    pub(crate) fn door_transcript_tool(&self, tool: &str, from: Option<u64>, a: serde_json::Value) -> impl std::future::Future<Output = Option<Result<String, String>>> + Send + 'static + use<> {
        let tool = tool.to_owned();
        self.hcall_async("door_transcript_tool", move |host| host.transcript_tool(&tool, from, &a))
    }

    pub(crate) fn door_subscribe_changes(&self) -> impl std::future::Future<Output = Option<futures::channel::mpsc::UnboundedReceiver<moe_host::host::Change>>> + Send + 'static + use<> {
        self.hcall_async("door_subscribe_changes", move |host| host.changes.subscribe())
    }

    pub(crate) fn door_settings_landed(&self) {
        self.hpost("door_settings_landed", move |host| {
        host.settings_inflight = false;
        });
    }
}

impl Moe {
    // ---- the background-tasks panel and keep-awake across a restart (card #464) ----
    /// The children of `sid` (id, title, status, working) and its own background tasks.
    pub(crate) fn door_tasks_panel(&self, sid: u64) -> (Vec<(u64, String, &'static str, bool)>, Vec<moe_core::BgTask>) {
        let sessions = &self.snap.sessions;
        let kids = sessions
            .iter()
            .filter(|s| s.parent == Some(sid) && !s.archived && s.role != "side")
            .map(|s| (s.id, s.display_title().to_string(), s.status(), s.working()))
            .collect();
        let tasks = sessions.iter().find(|s| s.id == sid).map_or_default(|s| s.t.tasks.clone());
        (kids, tasks)
    }

    /// Holds the keep-awake bridge across the gap of a restart (ADR 0054); true when one is held.
    /// Posted, then the mailbox is drained: the bridge is asked before the process leaves (card #538).
    pub(crate) fn door_keep_awake_bridge(&self) {
        self.hpost("door_keep_awake_bridge", |host| {
            host.keep_awake_bridge();
        });
        self.barrier();
    }
}

impl Moe {
    // ---- startup, accounts, search snapshots and models (card #464) ----
    /// Notes a keystroke for the autopilot's quiet window.
    pub(crate) fn door_note_input(&self) {
        self.hpost("door_note_input", move |host| {
        host.autopilot.last_input = Some(std::time::Instant::now());
        });
    }

    /// Sessions still on the placeholder model list get the discovered one.
    /// Posted (card #514): the lists found at startup land on the Host, which publishes them in the snapshot.
    pub(crate) fn door_models_discovered(&self, found: Vec<(moe_acp::AgentKind, Vec<moe_host::session::ModelOpt>)>) {
        self.hpost("door_models_discovered", move |host| host.models_discovered(found));
    }

    pub(crate) fn door_council_decisions(&self, project: &str) -> Vec<moe_db::CouncilDecision> {
        self.snap.council_cache.get(project).cloned().unwrap_or_default()
    }

    pub(crate) fn door_profile_label(&self, agent: moe_acp::AgentKind, profile_id: &str) -> Option<String> {
        self.snap.agent_profiles.iter().find(|p| p.id == profile_id && p.agent_kind() == Some(agent)).map(|p| p.label.clone())
    }

    pub(crate) fn door_limits_for(&self, agent: moe_acp::AgentKind, profile_id: Option<&str>) -> Option<moe_host::limits::PlanLimits> {
        self.snap.limits_for(agent, profile_id).cloned()
    }

    /// Makes a new account profile and launches its CLI login (card #538: posted; the profile reaches the settings window with the next snapshot).
    pub(crate) fn door_add_agent_profile(&self, agent: moe_acp::AgentKind) {
        self.hpost("door_add_agent_profile", move |host| {
        let Some(profile) = moe_host::accounts::create_profile(agent, &host.agent_profiles, None) else { return };
        if let Err(e) = moe_host::accounts::launch_profile_login(&profile) {
            tracing::warn!(profile = %profile.id, error = %e, "could not launch profile login");
        }
        host.agent_profiles.push(profile);
        moe_host::accounts::save_profiles(&host.agent_profiles);
        host.limits_fetched = None;
        });
    }

    pub(crate) fn door_remove_agent_profile(&self, id: &str) {
        let id = id.to_owned();
        self.hpost("door_remove_agent_profile", move |host| {
            let id = id.as_str();
        host.agent_profiles.retain(|p| p.id != id);
        moe_host::accounts::save_profiles(&host.agent_profiles);
        host.profile_limits.retain(|(_, pid), _| pid.as_deref() != Some(id));
        });
    }

    /// Brings the search snapshots up to date with the sessions (all, or only the archived ones); the vec goes in and comes back.
    pub(crate) fn door_refresh_search_snapshots(&self, mut snaps: Vec<crate::search::SnapSession>, archived_only: bool) -> Vec<crate::search::SnapSession> {
        // From the snapshot (card #538): a search shows what the last published state has, and the next keystroke refreshes again.
        crate::search::refresh_snapshots(&mut snaps, self.snap.sessions.iter().filter(|s| !archived_only || s.archived));
        snaps
    }
}

impl Moe {
    /// Posted (card #538): the Host stops and archives on its own state; the sidebar changes with the next snapshot.
    pub(crate) fn door_stop_finished_agents(&self, card_id: Option<i64>, auto: bool) {
        self.hpost("door_stop_finished_agents", move |host| {
        host.stop_finished_agents(card_id, auto);
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::app::characterization::{add_session, moe, settle};

    /// Card #505: a posted message does not wait, and the UI hears of its result by the published snapshot: the wake-up refreshes `snap`
    /// within a few ticks, and a lost wake-up is repaired by the next refresh (the snapshot is the truth, the wake-up a hint).
    #[gpui::test]
    fn a_posted_door_reaches_the_mirror_without_waiting(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = moe(cx);
        let id = add_session(&m, vcx, "p505-post", "chat", "/tmp/p505");
        let waits = moe_host::actor::blocking_calls();
        m.update(vcx, |m, _| m.hpost("test: post", move |h| h.sessions.iter_mut().find(|s| s.id == id).unwrap().title = "posted".into()));
        assert_eq!(moe_host::actor::blocking_calls(), waits, "the post did not wait for the mailbox");
        let seen = |m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext| m.update(vcx, |m, _| m.snap.session(id).is_some_and(|s| s.title == "posted"));
        for _ in 0..100 {
            if seen(&m, vcx) {
                break;
            }
            settle(&m, vcx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(seen(&m, vcx), "the wake-up refreshed the snapshot the shell reads");
    }

    #[gpui::test]
    fn a_lost_wake_up_is_repaired_by_the_next_refresh(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = moe(cx);
        let id = add_session(&m, vcx, "p505-lost", "chat", "/tmp/p505");
        m.update(vcx, |m, _| {
            m.host.set_notifier(|| {}); // every wake-up is lost
            m.hpost("test: post", move |h| h.sessions.iter_mut().find(|s| s.id == id).unwrap().title = "lost".into());
            m.host.read("test: barrier", |_| ()); // the actor has run the post (a read leaves `snap` alone)
        });
        let stale = m.update(vcx, |m, _| m.snap.session(id).is_some_and(|s| s.title == "lost"));
        assert!(!stale, "no wake-up came: the shell still holds the old copy");
        m.update(vcx, crate::app::Moe::refresh_snapshot);
        assert!(m.update(vcx, |m, _| m.snap.session(id).is_some_and(|s| s.title == "lost")), "one refresh converges");
        m.update(vcx, crate::app::Moe::refresh_snapshot); // a late duplicate changes nothing
        assert!(m.update(vcx, |m, _| m.snap.session(id).is_some_and(|s| s.title == "lost")));
    }

    #[gpui::test]
    fn an_async_door_answers_with_the_snapshot_fresh(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = moe(cx);
        let id = add_session(&m, vcx, "p505-async", "chat", "/tmp/p505");
        let (answer, title) = m.update(vcx, |m, _| {
            let fut = m.hcall_async("test: async", move |h| {
                h.sessions.iter_mut().find(|s| s.id == id).unwrap().title = "async".into();
                h.sessions.len()
            });
            let answer = futures::executor::block_on(fut);
            (answer, m.host.snapshot().session(id).map(|s| s.title.clone()))
        });
        assert_eq!(answer, Some(1));
        assert_eq!(title.as_deref(), Some("async"));
    }

    /// Card #505: a queue posted just before quitting is saved. The actor is held busy while the post waits behind it; the quit path
    /// (`save_all`, then the writer's flush) must not return before that post ran.
    #[gpui::test]
    fn the_quit_runs_every_pending_post_before_the_final_save(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = moe(cx);
        let id = add_session(&m, vcx, "p505-quit", "chat", "/tmp/p505");
        m.update(vcx, |m, _| {
            m.with_host(move |h| {
                let s = h.sessions.iter_mut().find(|s| s.id == id).unwrap();
                s.queued.push(moe_host::session::PendingMessage::new("last words".into(), vec![], None));
            });
            let (hold_tx, hold_rx) = std::sync::mpsc::channel::<()>();
            m.hpost("test: hold the actor", move |_| {
                hold_rx.recv().ok();
            });
            m.persist_pending(); // queued behind the held message
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(100));
                hold_tx.send(()).ok();
            });
            m.save_all(); // the quit: returns only after the post ran
            moe_host::store::flush();
        });
        let saved = moe_host::store::load_pending();
        assert_eq!(saved.queued["p505-quit"][0].text, "last words", "the queue posted before the quit was written before the writer closed");
        m.update(vcx, |m, _| {
            m.with_host(move |h| h.sessions.iter_mut().find(|s| s.id == id).unwrap().queued.clear());
            m.persist_pending();
        });
        crate::app::characterization::pending_on_disk(&m, vcx);
    }
}
