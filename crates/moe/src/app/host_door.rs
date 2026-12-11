//! The one place the shell's session areas ask the Host for things that are not a session read or a `SessionEdit`
//! (card #503, ADR 0061). Every method is a named, typed call: the swap of the Host's owner (#502) replaces the body of
//! each with a Command on the mailbox, and no area file changes. The areas (connect, migrate, retry, load, read, write,
//! send, queue) never write `.host.`; the ratchet in `characterization/host_access.rs` keeps it so.

use moe_host::retry::TurnFailure;
use moe_host::retry_host::{RetryOutcome, RetrySend};

use std::sync::Arc;

use super::Moe;

impl Moe {
    /// A message that changes the Host: waits for the actor (a handler, never a render), then takes the sessions it published.
    pub(crate) fn hcall<R: Send>(&mut self, name: &'static str, f: impl FnOnce(&mut moe_host::host::Host) -> R + Send) -> R {
        let r = self.host.call(name, f).unwrap_or_else(|| panic!("the host actor is unavailable ({name})"));
        self.snap = self.host.snapshot();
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
        self.host.read("barrier", |_| ()).is_some()
    }

    /// Re-reads the snapshot the actor published and draws it. The wake-up is a hint, the snapshot is the truth: calling this twice,
    /// late or out of order, shows the last state and nothing older.
    pub(crate) fn refresh_snapshot(&mut self, cx: &mut gpui::Context<Self>) {
        let fresh = self.host.snapshot();
        if !Arc::ptr_eq(&fresh, &self.snap) {
            self.snap = fresh;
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

/// What the Host decided for a message the user sent (card #507): the one actor message holds it back, unarchives, and builds the prompt,
/// so two sends for one session decide in the order they were posted.
pub(crate) enum SendPrep {
    /// The transcript is still loading: the message waits in the queue (saved) and the load was started.
    Loading,
    /// The agent sleeps on a plan limit: the message waits in the queue (saved).
    Held,
    /// The prompt was built and written in the transcript; `None` when the session is gone.
    Built { unarchived: bool, built: Option<moe_host::send::BuiltPrompt> },
}

/// Starts the transcript load of `sid` when it is not loaded (the actor's side of `ensure_loaded`).
fn begin_load(host: &mut moe_host::host::Host, sid: u64) {
    if let Some(super::Edited::Key(Some(key))) = host.edit(sid, super::SessionEdit::BeginLoad) {
        host.load_transcripts_bg::<()>("load transcript", vec![key], None::<fn()>);
    }
}

impl Moe {
    /// `SessionEdit`, answered later (card #507): posted now, in order, and awaited inside a `cx.spawn`; the UI thread never waits.
    pub(crate) fn door_edit_async(&self, sid: u64, edit: super::SessionEdit) -> impl std::future::Future<Output = Option<super::Edited>> + Send + 'static + use<> {
        let reply = self.hcall_async("door_edit_async", move |host| host.edit(sid, edit));
        async move { reply.await.flatten() }
    }

    /// Marks `sid`'s transcript loading and reads it off-thread; nothing to wait for.
    pub(crate) fn door_ensure_loaded(&self, sid: u64) {
        self.hpost("door_ensure_loaded", move |host| begin_load(host, sid));
    }

    /// The decision of `send_user`: hold while loading or asleep, otherwise unarchive and build the prompt. Posted now, answered later.
    pub(crate) fn door_prepare_send(&self, sid: u64, text: String, images: Vec<moe_core::Img>, files: Vec<moe_core::FileRef>, system: Option<String>) -> impl std::future::Future<Output = Option<SendPrep>> + Send + 'static + use<> {
        self.hcall_async("door_prepare_send", move |host| {
            if host.must_wait_for_load(sid) {
                host.hold_message(sid, text, images, files, system.as_deref());
                host.persist_pending();
                begin_load(host, sid);
                return SendPrep::Loading;
            }
            let unarchived = host.auto_unarchive(sid);
            if host.session(sid).is_some_and(|s| host.sleep_until_of(s).is_some()) {
                host.hold_message(sid, text, images, files, system.as_deref());
                host.persist_pending();
                return SendPrep::Held;
            }
            let designs_text = crate::design_ref::prompt_text_with_designs(&text, &images);
            SendPrep::Built { unarchived, built: host.build_prompt(sid, text, images, files, system.as_deref(), designs_text) }
        })
    }
}

impl Moe {
    /// The next queued message of `sid`, decided on the Host (it also reads whether the agent sleeps): posted now, answered later.
    pub(crate) fn door_next_queued(&self, sid: u64) -> impl std::future::Future<Output = Option<super::Edited>> + Send + 'static + use<> {
        let reply = self.hcall_async("door_next_queued", move |host| {
            let asleep = host.session(sid).is_some_and(|s| host.sleep_until_of(s).is_some());
            host.edit(sid, super::SessionEdit::NextQueued { asleep })
        });
        async move { reply.await.flatten() }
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
    pub(crate) fn door_retry_turn_end(&mut self, sid: u64, failure: Option<&TurnFailure>, stopped: bool, now: i64) -> RetryOutcome {
        self.hcall("door_retry_turn_end", move |host| {
        host.retry_turn_end(sid, failure, stopped, now)
        })
    }

    /// Notes the tick; true when a booking is due now and no probe is running (the probe is then marked running).
    pub(crate) fn door_retry_begin_probe(&mut self, now: i64) -> bool {
        self.hcall("door_retry_begin_probe", move |host| {
        host.retry_tick_seen(now);
        host.retry_next_due(now) == Some(0) && !std::mem::replace(&mut host.retry_probing, true)
        })
    }

    pub(crate) fn door_retry_pass(&mut self, now: i64, online: bool) -> Vec<RetrySend> {
        self.hcall("door_retry_pass", move |host| {
        host.retry_probing = false;
        host.retry_pass(now, online)
        })
    }
}

impl Moe {
    // ---- load ----
    /// Marks the transcripts of `keys` as loading, then reads them off-thread. `probe` (it never sees the Host) runs beside the read.
    pub(crate) fn door_load_transcripts<P: Send + 'static>(&mut self, what: &'static str, keys: Vec<String>, probe: Option<impl FnOnce() -> P + Send + 'static>) {
        self.hcall("door_load_transcripts", move |host| {
            host.mark_loading(&keys);
            host.load_transcripts_bg(what, keys, probe);
        });
    }

    pub(crate) fn door_apply_loaded(&mut self, loaded: Vec<moe_host::store::LoadedTranscript>) -> Vec<u64> {
        self.hcall("door_apply_loaded", move |host| {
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
    // ---- queue (ADR 0038) ----
    pub(crate) fn door_persist_pending(&self) {
        self.hpost("door_persist_pending", move |host| {
        host.persist_pending();
        });
    }

    pub(crate) fn door_restore_pending(&mut self) {
        self.hcall("door_restore_pending", move |host| {
        host.restore_pending();
        });
    }

    /// The coordinators that have notices waiting.
    pub(crate) fn door_coord_queue_ids(&self) -> Vec<u64> {
        self.hread("door_coord_queue_ids", move |host| {
        host.coord_queue.keys().copied().collect()
        })
    }
}

impl Moe {
    // ---- read ----
    pub(crate) fn door_read_command(&self, cmd: &moe_proto::Command, caller: Option<u64>) -> Result<moe_proto::Reply, moe_proto::ProtoError> {
        let version = self.hub.board_version();
        self.hread("door_read_command", move |host| host.read_command(cmd, caller, version))
    }

    pub(crate) fn door_card_view(&self, card: &moe_db::Card, shown: &moe_host::orchestra::Shown) -> moe_proto::CardView {
        self.hread("door_card_view", move |host| {
        host.card_view(card, shown)
        })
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

    pub(crate) fn door_answer_plan(&self, sid: u64, index: usize, option_id: Option<&str>, answers: bool, remember: Option<moe_proto::Remember>) -> Result<moe_host::write::AnswerPlan, moe_proto::ProtoError> {
        self.hread("door_answer_plan", move |host| {
        host.answer_plan(sid, index, option_id, answers, remember)
        })
    }
}

impl Moe {
    // ---- migrate (ADR 0017/0018) ----
    pub(crate) fn door_migration_before(&self, sid: u64) -> Option<moe_host::migrate::Before> {
        self.hread("door_migration_before", move |host| {
        host.migration_before(sid)
        })
    }

    pub(crate) fn door_switch_model_in_place(&mut self, sid: u64, target_model: Option<String>, from_label: &str, to_label: &str, was_running: bool) {
        let from_label = from_label.to_owned();
        let to_label = to_label.to_owned();
        self.hcall("door_switch_model_in_place", move |host| {
            let from_label = from_label.as_str();
            let to_label = to_label.as_str();
        host.switch_model_in_place(sid, target_model, from_label, to_label, was_running);
        });
    }

    /// Cancels the turn the agent is running now, without the bookkeeping of a user stop.
    pub(crate) fn door_cancel_agent_turn(&self, sid: u64) {
        self.hpost("door_cancel_agent_turn", move |host| {
        if let Some(s) = host.session(sid)
            && let (Some(c), Some(a)) = (&s.client, &s.acp_id)
        {
            c.cancel(a);
        }
        });
    }

    /// The coordinator's prompt for a migration: the board of `cwd` with the sessions on it.
    pub(crate) fn door_coordinator_prompt(&self, cwd: &std::path::Path, cards: &[moe_db::Card]) -> String {
        self.hread("door_coordinator_prompt", move |host| {
        let board = moe_host::orchestra::cards_json(cards, &host.sessions);
        moe_host::orchestra::coordinator_prompt(cwd, &board)
        })
    }

    pub(crate) fn door_role_instructions_of(&self, sid: u64, role: &str) -> Option<String> {
        self.hread("door_role_instructions_of", move |host| {
        host.role_instructions_of(sid, role)
        })
    }

    pub(crate) fn door_swap_engine(&mut self, m: moe_host::migrate::CrossMigration, instructions: Option<String>, git_summary: Option<&str>, expired: &str) -> Option<String> {
        self.hcall("door_swap_engine", move |host| {
        host.swap_engine(m, instructions, git_summary, expired)
        })
    }

    pub(crate) fn door_limit_mode(&self) -> moe_core::sleep::LimitMode {
        self.hread("door_limit_mode", move |host| {
        host.limit_mode
        })
    }

    pub(crate) fn door_agent_profiles(&self) -> Vec<moe_host::accounts::AgentProfile> {
        self.hread("door_agent_profiles", move |host| {
        host.agent_profiles.clone()
        })
    }
}

impl Moe {
    // ---- connect and the turn's end ----
    /// The MCP servers the plugins add to every agent.
    pub(crate) fn door_plugin_mcp_servers(&self) -> Vec<serde_json::Value> {
        self.plugin_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).mcp_servers()
    }

    pub(crate) fn door_connect_allowed(&self, sid: u64) -> bool {
        self.hread("door_connect_allowed", move |host| {
        host.connect_allowed(sid)
        })
    }

    pub(crate) fn door_is_current_connection(&self, sid: u64, generation: u64) -> bool {
        self.hread("door_is_current_connection", move |host| {
        moe_host::connect::is_current_connection(&host.sessions, sid, generation)
        })
    }

    pub(crate) fn door_begin_reattach(&mut self, sid: u64) -> Option<moe_host::connect::ReattachPlan> {
        self.hcall("door_begin_reattach", move |host| {
        host.begin_reattach(sid)
        })
    }

    pub(crate) fn door_reattach_superseded(&self, sid: u64, generation: u64) {
        self.hpost("door_reattach_superseded", move |host| {
        host.reattach_superseded(sid, generation);
        });
    }

    /// The holder answered: true while the connection is still the current one.
    pub(crate) fn door_reattached(&mut self, sid: u64, generation: u64, client: std::sync::Arc<moe_acp::Client>) -> bool {
        self.hcall("door_reattached", move |host| {
        host.reattached(sid, generation, client)
        })
    }

    pub(crate) fn door_reattach_failed(&self, sid: u64, generation: u64) {
        self.hpost("door_reattach_failed", move |host| {
        host.reattach_failed(sid, generation);
        });
    }

    pub(crate) fn door_apply_opened(&mut self, sid: u64, opened: Result<(std::sync::Arc<moe_acp::Client>, String, serde_json::Value), moe_acp::AcpError>, hint: &str) -> moe_host::connect::Opened {
        self.hcall("door_apply_opened", move |host| {
        host.apply_opened(sid, opened, hint)
        })
    }

    /// Plugins (e.g. Backboard) hear that session `sid` started; they never block the chat.
    pub(crate) fn door_emit_session_start(&self, sid: u64) {
        self.hpost("door_emit_session_start", move |host| {
        if let Some(s) = host.session(sid) {
            host.plugins.emit(moe_plugins::wit::Event::SessionStart(moe_host::plugin_glue::wit_session(s)));
        }
        });
    }

    pub(crate) fn door_observe_agent_event(&mut self, sid: u64, ev: &moe_acp::Event) -> Vec<moe_host::agent_event::UiEffect> {
        self.hcall("door_observe_agent_event", move |host| {
        host.observe_agent_event(sid, ev)
        })
    }

    pub(crate) fn door_take_agent_event(&mut self, sid: u64, ev: moe_acp::Event, lang: moe_i18n::Lang) -> moe_host::connect::Applied {
        self.hcall("door_take_agent_event", move |host| {
        host.take_agent_event(sid, ev, lang)
        })
    }

    pub(crate) fn door_turn_already_closed(&self, sid: u64) -> bool {
        self.hread("door_turn_already_closed", move |host| {
        host.turn_already_closed(sid)
        })
    }

    pub(crate) fn door_take_user_stopped(&mut self, sid: u64) -> bool {
        self.hcall("door_take_user_stopped", move |host| {
        host.take_user_stopped(sid)
        })
    }

    pub(crate) fn door_is_idle_compacting(&self, sid: u64) -> bool {
        self.hread("door_is_idle_compacting", move |host| {
        host.is_idle_compacting(sid)
        })
    }

    pub(crate) fn door_end_turn_state(&mut self, sid: u64, cancelled: bool, failed: bool, was_idle_compact: bool) -> Option<u64> {
        self.hcall("door_end_turn_state", move |host| {
        host.end_turn_state(sid, cancelled, failed, was_idle_compact)
        })
    }

    pub(crate) fn door_settle_idle_compaction(&self, sid: u64, error: Option<&str>) {
        let error = error.map(str::to_owned);
        self.hpost("door_settle_idle_compaction", move |host| {
            let error = error.as_deref();
        host.settle_idle_compaction(sid, error);
        });
    }

    pub(crate) fn door_push_turn_error(&self, sid: u64, msg: &str) {
        let msg = msg.to_owned();
        self.hpost("door_push_turn_error", move |host| {
            let msg = msg.as_str();
        host.push_turn_error(sid, msg);
        });
    }

    pub(crate) fn door_record_turn_end(&mut self, sid: u64, resp: &serde_json::Value, secs: u64) -> Option<(Option<String>, String, std::path::PathBuf)> {
        self.hcall("door_record_turn_end", move |host| {
        host.record_turn_end(sid, resp, secs)
        })
    }

    pub(crate) fn door_after_turn(&mut self, sid: u64, stop: &str, asleep: bool) -> moe_host::send::AfterTurn {
        self.hcall("door_after_turn", move |host| {
        host.after_turn(sid, stop, asleep)
        })
    }

    /// Some agent is asleep on a plan limit.
    pub(crate) fn door_any_asleep(&self) -> bool {
        self.hread("door_any_asleep", move |host| {
        !host.sleeps.is_empty()
        })
    }
}

impl Moe {
    // ---- sessions: the read-model and the edit door, and what the session screens ask ----
    /// The read model of the sessions (card #460). #502 replaces what is behind it with the session mirror.
    pub(crate) fn door_sessions(&self) -> &dyn moe_proto::SessionsRead {
        &*self.snap
    }

    pub(crate) fn door_current_id(&self) -> Option<u64> {
        self.snap.current
    }

    pub(crate) fn door_set_current(&mut self, id: Option<u64>) {
        self.hcall("door_set_current", move |host| {
        host.current = id;
        });
    }

    /// The session on screen as the Host's own type. Kept for the callers that still read `Session` fields; they move to
    /// `current()` (a read model) as they are touched.
    pub(crate) fn door_cur(&self) -> Option<&moe_host::session::Session> {
        self.snap.current.and_then(|id| self.snap.session(id))
    }

    pub(crate) fn door_edit(&mut self, sid: u64, edit: super::SessionEdit) -> Option<super::Edited> {
        self.hcall("door_edit", move |host| {
        host.edit(sid, edit)
        })
    }

    pub(crate) fn door_save_all(&self) -> moe_host::store::QuitStats {
        // Every post made before the quit (a queue to persist, a save) runs first: the mailbox is FIFO, the barrier makes it explicit.
        self.barrier();
        self.hread("door_save_all", move |host| {
        host.save_all()
        })
    }

    pub(crate) fn door_save(&self, sid: u64) {
        self.hpost("door_save", move |host| {
        host.save(sid);
        });
    }

    pub(crate) fn door_rename_session(&mut self, id: u64, title: &str) {
        let title = title.to_owned();
        self.hcall("door_rename_session", move |host| {
            let title = title.as_str();
        host.rename_session(id, title);
        });
    }

    pub(crate) fn door_fork_seed(&self, sid: u64, upto: Option<usize>) -> Option<moe_host::sessions::ForkSeed> {
        self.hread("door_fork_seed", move |host| {
        host.fork_seed(sid, upto)
        })
    }

    pub(crate) fn door_plant_fork(&mut self, id: u64, seed: moe_host::sessions::ForkSeed) {
        self.hcall("door_plant_fork", move |host| {
        host.plant_fork(id, seed);
        });
    }

    pub(crate) fn door_rewind_session(&mut self, sid: u64, idx: usize) {
        self.hcall("door_rewind_session", move |host| {
        host.rewind_session(sid, idx);
        });
    }

    pub(crate) fn door_halt_session(&mut self, sid: u64) {
        self.hcall("door_halt_session", move |host| {
        host.halt_session(sid);
        });
    }

    pub(crate) fn door_stop_all_agents(&self) {
        self.hpost("door_stop_all_agents", move |host| {
        host.sessions.iter().for_each(moe_host::session::stop_agent);
        });
    }

    /// What a side chat forks from: the main session's agent, folder, title and a markdown of its conversation.
    pub(crate) fn door_side_fork_source(&self, main: u64) -> Option<(moe_acp::AgentKind, std::path::PathBuf, String, String)> {
        self.hread("door_side_fork_source", move |host| {
        let m = host.session(main)?;
        Some((m.agent, m.cwd.clone(), m.display_title().to_string(), moe_host::sessions::transcript_markdown(m)))
        })
    }

    /// Waits: the reply of `Command::Archive` reports the state the archive left (kept for #507, which gives it an async answer).
    pub(crate) fn door_archive_sessions(&mut self, ids: &[u64]) {
        let ids = ids.to_vec();
        self.hcall("door_archive_sessions", move |host| {
            host.archive_sessions(&ids);
        });
    }

    pub(crate) fn door_delete_sessions(&mut self, ids: Vec<u64>) -> moe_host::sessions::Deleted {
        self.hcall("door_delete_sessions", move |host| {
        host.delete_sessions(ids)
        })
    }

    pub(crate) fn door_move_session(&mut self, moved: u64, before: u64) -> bool {
        self.hcall("door_move_session", move |host| {
        host.move_session(moved, before)
        })
    }

    pub(crate) fn door_in_worktree(&self, cwd: &std::path::Path) -> bool {
        self.hread("door_in_worktree", move |host| {
        host.in_worktree(cwd)
        })
    }

    pub(crate) fn door_insert_session(&mut self, agent: moe_acp::AgentKind, cwd: std::path::PathBuf, parent: Option<u64>, branch: Option<String>, level: moe_core::Level, mode: &str) -> u64 {
        self.hcall("door_insert_session", move |host| {
        host.insert_session(agent, cwd, parent, branch, level, mode)
        })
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

    pub(crate) fn door_sleep_until_key(&self, key: &str) -> Option<i64> {
        self.hread("door_sleep_until_key", move |host| {
        host.sleeps.until(key)
        })
    }

    pub(crate) fn door_sleeps_json(&self) -> String {
        self.hread("door_sleeps_json", move |host| {
        host.sleeps.to_json()
        })
    }

    pub(crate) fn door_restore_cuts(&mut self, keys: &[String]) {
        let keys = keys.to_vec();
        self.hcall("door_restore_cuts", move |host| {
            let keys = keys.as_slice();
        host.restore_cuts(keys);
        });
    }

    /// The start of `key`'s sleep as this run first saw it (recorded now when it had none).
    pub(crate) fn door_sleep_first_seen(&mut self, key: &str, now: i64) -> i64 {
        self.hcall("door_sleep_first_seen", move |host| {
        *host.sleep_started.entry(key.to_string()).or_insert(now)
        })
    }

    pub(crate) fn door_sleep_forget_start(&self, key: &str) {
        let key = key.to_owned();
        self.hpost("door_sleep_forget_start", move |host| {
            let key = key.as_str();
        host.sleep_started.remove(key);
        });
    }

    /// Sets `key`'s wake time; `start` also records the sleep's start when it had none.
    pub(crate) fn door_sleep_set(&mut self, key: &str, until: i64, start: bool) -> moe_core::sleep::SleepChange {
        self.hcall("door_sleep_set", move |host| {
        let change = host.sleeps.set(key, until);
        if start {
            host.sleep_started.entry(key.to_string()).or_insert_with(super::sleep::now_secs);
        }
        change
        })
    }

    pub(crate) fn door_sleep_clear(&mut self, key: &str) -> bool {
        self.hcall("door_sleep_clear", move |host| {
        host.sleeps.clear(key)
        })
    }

    pub(crate) fn door_cut_sessions_asleep(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>) -> (usize, std::collections::BTreeSet<std::path::PathBuf>) {
        self.hcall("door_cut_sessions_asleep", move |host| {
        host.cut_sessions_asleep(agent, profile)
        })
    }

    /// What waking `key` does to each of its sessions, in order.
    pub(crate) fn door_wake_plan(&self, key: &str) -> Vec<(u64, moe_core::sleep::Wake)> {
        self.hread("door_wake_plan", move |host| {
        let roster: Vec<moe_core::sleep::Sleeper> = host
            .sessions
            .iter()
            .map(|s| moe_core::sleep::Sleeper { id: s.id, key: moe_core::sleep::key(s.agent.code(), s.profile_id.as_deref()), role: s.role.as_str(), queued: s.queued.len() + s.queue.len(), cut: s.sleep_cut && !s.running && !s.connecting, archived: s.archived })
            .collect();
        moe_core::sleep::wake_plan(&roster, key)
        })
    }

    pub(crate) fn door_sleeps_due(&self, now: i64) -> Vec<String> {
        self.hread("door_sleeps_due", move |host| {
        host.sleeps.due(now)
        })
    }

    /// Marks a probe of `key` as running; false when one already is.
    pub(crate) fn door_sleep_probe_begin(&mut self, key: &str) -> bool {
        self.hcall("door_sleep_probe_begin", move |host| {
        host.sleep_probing.insert(key.to_string())
        })
    }

    pub(crate) fn door_sleep_probe_end(&self, key: &str) {
        let key = key.to_owned();
        self.hpost("door_sleep_probe_end", move |host| {
            let key = key.as_str();
        host.sleep_probing.remove(key);
        });
    }

    /// Checks the limits of `(agent, profile)` off the UI thread; the answer comes back as `SleepProbed`.
    pub(crate) fn door_probe_sleep(&self, key: String, expected_reset: i64, agent: moe_acp::AgentKind, profile: Option<String>) {
        self.hpost("door_probe_sleep", move |host| {
        let dir = profile.as_deref().and_then(|p| host.agent_profiles.iter().find(|x| x.id == p)).map(|p| p.config_dir.clone());
        host.probe_sleep(key, expected_reset, move || match (agent, dir) {
            (moe_acp::AgentKind::Claude, None) => moe_host::limits::fetch_claude_limits(),
            (moe_acp::AgentKind::Claude, Some(d)) => moe_host::limits::fetch_claude_limits_in(Some(&d)),
            (moe_acp::AgentKind::Codex, None) => moe_host::limits::fetch_codex_limits(),
            (moe_acp::AgentKind::Codex, Some(d)) => moe_host::limits::fetch_codex_limits_in(Some(&d)),
            (moe_acp::AgentKind::Agy, _) => moe_host::limits::fetch_agy_limits(),
        });
        });
    }

    /// A probe answered: keeps its limits unless live ones are held, and says when the window blocking `(agent, profile)` resets.
    pub(crate) fn door_apply_probed_limits(&mut self, agent: moe_acp::AgentKind, profile: Option<String>, limits: Option<moe_host::limits::PlanLimits>, now: i64) -> Option<i64> {
        self.hcall("door_apply_probed_limits", move |host| {
        let own = (agent, profile);
        let live = host.profile_limits.get(&own).filter(|l| l.live_codex);
        let still = live.or(limits.as_ref()).and_then(|l| if agent == moe_acp::AgentKind::Codex { l.codex_blocking_reset(now) } else { l.blocking_reset(now) });
        if live.is_none() && let Some(l) = limits {
            host.profile_limits.insert(own, l);
        }
        still
        })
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
        self.plugin_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).loading.clone()
    }
}

// ---- orchestration (card #463, ADR 0061): integrate, consequences, council, leases, board ----
// Each call is one Command for the mailbox in #502: owned arguments, owned results, nothing borrowed from the Host.
impl Moe {
    // integrate (ADR 0041, 0043)
    pub(crate) fn door_integrated(&mut self, id: i64, project: &std::path::Path, r: Result<String, String>) -> moe_host::orchestra::integrate::IntegrateOutcome {
        self.hcall("door_integrated", move |host| {
        host.integrated(id, project, r)
        })
    }

    pub(crate) fn door_take_adr_commits(&mut self) -> Vec<(std::path::PathBuf, Option<i64>, moe_host::orchestra::AdrCommit)> {
        self.hcall("door_take_adr_commits", move |host| {
        host.take_adr_commits()
        })
    }

    pub(crate) fn door_integrated_cleanup(&mut self, id: i64, project: &std::path::Path) -> Option<moe_host::orchestra::integrate::Sweep> {
        self.hcall("door_integrated_cleanup", move |host| {
        host.integrated_cleanup(id, project)
        })
    }

    /// Whether an integrate is running (the target sweep leaves integrate targets alone meanwhile, card #495).
    pub(crate) fn door_integrating(&self) -> bool {
        self.hread("door_integrating", move |host| {
        host.integrating.is_some()
        })
    }

    // who is who
    pub(crate) fn door_coordinator(&self, project: &std::path::Path) -> Option<u64> {
        self.snap.coordinator(project)
    }

    pub(crate) fn door_project_of(&self, sid: u64) -> Option<std::path::PathBuf> {
        self.snap.project_of(sid)
    }

    // consequences (ADR 0030, 0052)
    pub(crate) fn door_consequences_begin(&mut self, card: &moe_db::Card, want_diff: bool, retry: bool, force: bool, revs: Option<&moe_host::orchestra::consequences::Revs>) -> Option<moe_host::orchestra::consequences::CheckStart> {
        self.hcall("door_consequences_begin", move |host| {
        host.consequences_begin(card, want_diff, retry, force, revs)
        })
    }

    pub(crate) fn door_consequences_checked(&mut self, start: &moe_host::orchestra::consequences::CheckStart, want_diff: bool, resolved: Option<moe_host::orchestra::consequences::DiffRevision>, check: moe_host::orchestra::consequences::Check) -> moe_host::orchestra::consequences::CheckNext {
        self.hcall("door_consequences_checked", move |host| {
        host.consequences_checked(start, want_diff, resolved, check)
        })
    }

    pub(crate) fn door_consequences_computed(&mut self, id: i64, spec_at_start: &str, outcome: moe_host::orchestra::consequences::Outcome) -> Option<(moe_db::Card, &'static str, String)> {
        self.hcall("door_consequences_computed", move |host| {
        host.consequences_computed(id, spec_at_start, outcome)
        })
    }

    pub(crate) fn door_unreported_notice(&mut self, card: &moe_db::Card, kind: &'static str, why: &str) -> Option<String> {
        self.hcall("door_unreported_notice", move |host| {
        host.unreported_notice(card, kind, why)
        })
    }

    pub(crate) fn door_consequences_gate_step(&mut self, card: &moe_db::Card, acknowledged: bool) -> moe_host::orchestra::consequences::GateStep {
        self.hcall("door_consequences_gate_step", move |host| {
        host.consequences_gate_step(card, acknowledged)
        })
    }

    // council (ADR 0029, 0043 budget)
    pub(crate) fn door_council_admit(&mut self, project: &std::path::Path, card: Option<moe_db::Card>, subject: moe_host::orchestra::council::Subject, question: String) -> moe_host::orchestra::council::Admit {
        self.hcall("door_council_admit", move |host| {
        host.council_admit(project, card, subject, question)
        })
    }

    pub(crate) fn door_council_finished(&mut self, job: moe_host::orchestra::council::Job, r: Result<moe_host::orchestra::council::Outcome, String>) -> moe_host::orchestra::council::Action {
        self.hcall("door_council_finished", move |host| {
        host.council_finished(job, r)
        })
    }

    pub(crate) fn door_resume_plan(&self, card: &moe_db::Card) -> moe_host::orchestra::council::ResumePlan {
        self.hread("door_resume_plan", move |host| {
        host.resume_plan(card)
        })
    }

    pub(crate) fn door_overturn_check(&self, id: i64) -> Result<(moe_db::CouncilDecision, String), moe_host::orchestra::council::OverturnRefusal> {
        self.hread("door_overturn_check", move |host| {
        host.overturn_check(id)
        })
    }

    pub(crate) fn door_overturned(&mut self, d: &moe_db::CouncilDecision, id: i64) -> moe_host::orchestra::council::OverturnPlan {
        self.hcall("door_overturned", move |host| {
        host.overturned(d, id)
        })
    }

    /// The question the council would be asked for a worker's tool-permission prompt (`idx` of its transcript) and the
    /// worker's card; `None` when the prompt is not the council's to answer (not a worker, answered, a question, or a tool
    /// the guardrails keep for the user).
    pub(crate) fn door_permission_question(&self, sid: u64, idx: usize) -> Option<(String, Option<i64>)> {
        self.hread("door_permission_question", move |host| {
        let s = host.sessions.iter().find(|s| s.id == sid).filter(|s| s.role == "worker")?;
        let Some(moe_core::Item::Permission(p)) = s.t.items.get(idx).filter(|it| matches!(it, moe_core::Item::Permission(p) if p.answer.is_none() && p.questions.is_empty())) else { return None };
        // Default-deny: Bash, network and MCP tools can publish or delete; the user answers those.
        if !p.tool.as_deref().is_some_and(moe_core::council::permission_eligible) {
            return None;
        }
        let question = format!("{} to run the tool {} on: {}", moe_host::orchestra::council::PERMISSION_QUESTION, p.tool.as_deref().unwrap_or(&p.title), p.command.as_deref().or(p.target.as_deref()).unwrap_or(&p.title));
        Some((question, s.card_id))
        })
    }

    // leases (#314: the check-and-set stays in moe-host's lease_tick_job)
    pub(crate) fn door_auto_unarchive(&mut self, sid: u64) -> bool {
        self.hcall("door_auto_unarchive", move |host| {
        host.auto_unarchive(sid)
        })
    }

    pub(crate) fn door_idle_compactions_due(&self, idle_on: bool, now: std::time::SystemTime) -> moe_host::orchestra::leases::IdleDue {
        self.hread("door_idle_compactions_due", move |host| {
        host.idle_compactions_due(idle_on, now)
        })
    }

    pub(crate) fn door_halt_idle_agents(&self, idle_on: bool, now: std::time::SystemTime) {
        self.hpost("door_halt_idle_agents", move |host| {
        host.halt_idle_agents(idle_on, now);
        });
    }

    pub(crate) fn door_lease_beats(&self, now: std::time::SystemTime) -> Vec<(i64, i64)> {
        self.hread("door_lease_beats", move |host| {
        host.lease_beats(now)
        })
    }

    pub(crate) fn door_lease_tick_begin(&mut self) -> bool {
        self.hcall("door_lease_tick_begin", move |host| {
        host.lease_tick_begin()
        })
    }

    pub(crate) fn door_lease_tick_end(&self) {
        self.hpost("door_lease_tick_end", move |host| {
        host.lease_tick_end();
        });
    }

    pub(crate) fn door_expired_leases(&self, expired: Vec<i64>) -> Vec<moe_host::orchestra::leases::Expired> {
        self.hread("door_expired_leases", move |host| {
        host.expired_leases(expired)
        })
    }

    pub(crate) fn door_stop_finished_agents(&mut self, card_id: Option<i64>, auto: bool) -> bool {
        self.hcall("door_stop_finished_agents", move |host| {
        host.stop_finished_agents(card_id, auto)
        })
    }

    pub(crate) fn door_worker_resumed(&mut self, sid: u64) -> Option<i64> {
        self.hcall("door_worker_resumed", move |host| {
        host.worker_resumed(sid)
        })
    }
}

/// What a worker's turn end needs from its session, owned (card #463).
pub(crate) struct WorkerTurn {
    pub key: String,
    pub tokens: u64,
    pub last: String,
    pub sleep_cut: bool,
    pub card_id: Option<i64>,
}

impl Moe {
    // ---- coordinator notices and the board refresh (ADR 0038, 0052) ----
    pub(crate) fn door_cards_json(&self, cards: &[moe_db::Card]) -> serde_json::Value {
        self.hread("door_cards_json", move |host| {
        moe_host::orchestra::cards_json(cards, &host.sessions)
        })
    }

    /// The folder of the chat session `id`, when it is a chat (the one a promotion makes the orchestrator).
    pub(crate) fn door_chat_cwd(&self, id: u64) -> Option<std::path::PathBuf> {
        self.hread("door_chat_cwd", move |host| {
        host.sessions.iter().find(|s| s.id == id && s.role == "chat").map(|s| s.cwd.clone())
        })
    }

    pub(crate) fn door_forget_coordinator(&self, cid: u64) {
        self.hpost("door_forget_coordinator", move |host| {
        host.forget_coordinator(cid);
        });
    }

    pub(crate) fn door_queue_notice(&self, cid: u64, text: String, urgent: bool) {
        self.hpost("door_queue_notice", move |host| {
        host.queue_notice(cid, text, urgent);
        });
    }

    pub(crate) fn door_hold_routine(&mut self, cid: u64, key: String, line: String) -> bool {
        self.hcall("door_hold_routine", move |host| {
        host.hold_routine(cid, key, line)
        })
    }

    pub(crate) fn door_routine_due(&mut self, cid: u64, delay: std::time::Duration) -> bool {
        self.hcall("door_routine_due", move |host| {
        host.routine_due(cid, delay)
        })
    }

    pub(crate) fn door_take_notices(&mut self, cid: u64) -> Option<String> {
        self.hcall("door_take_notices", move |host| {
        host.take_notices(cid)
        })
    }

    /// Asks for a board read: true when the caller starts one, false when one is in flight (it will run once more).
    pub(crate) fn door_board_refresh_request(&mut self) -> bool {
        self.hcall("door_board_refresh_request", move |host| {
        if host.board_inflight {
            host.board_again = true;
            return false;
        }
        host.board_inflight = true;
        true
        })
    }

    /// The count of in-place edits of the cards cache: a snapshot read before one is stale.
    pub(crate) fn door_card_edits(&self) -> u64 {
        self.hread("door_card_edits", move |host| {
        host.card_edits
        })
    }

    /// A snapshot read at `edits` landed: whether it still is current, and whether another read was asked meanwhile.
    pub(crate) fn door_board_snapshot_landed(&mut self, edits: u64) -> (bool, bool) {
        self.hcall("door_board_snapshot_landed", move |host| {
        (edits == host.card_edits, std::mem::take(&mut host.board_again))
        })
    }

    pub(crate) fn door_board_refresh_end(&self) {
        self.hpost("door_board_refresh_end", move |host| {
        host.board_inflight = false;
        });
    }

    /// The role and card of session `sid`.
    pub(crate) fn door_role_and_card(&self, sid: u64) -> Option<(String, Option<i64>)> {
        self.hread("door_role_and_card", move |host| {
        host.sessions.iter().find(|s| s.id == sid).map(|s| (s.role.clone(), s.card_id))
        })
    }

    pub(crate) fn door_worker_turn(&self, sid: u64) -> Option<WorkerTurn> {
        self.hread("door_worker_turn", move |host| {
        let s = host.sessions.iter().find(|s| s.id == sid)?;
        Some(WorkerTurn { key: s.key.clone(), tokens: s.t.usage.tokens, last: s.t.last_agent_text().unwrap_or_default().to_string(), sleep_cut: s.sleep_cut, card_id: s.card_id })
        })
    }
}

impl Moe {
    // ---- autopilot (ADR 0052) ----
    pub(crate) fn door_autopilot_landed(&self, id: i64, project: &std::path::Path) {
        let project = project.to_path_buf();
        self.hpost("door_autopilot_landed", move |host| {
            let project = project.as_path();
        host.autopilot_landed(id, project);
        });
    }

    /// A deferred tick is wanted: true when the caller schedules it, false when one is queued already.
    pub(crate) fn door_autopilot_soon_begin(&mut self) -> bool {
        self.hcall("door_autopilot_soon_begin", move |host| {
        !std::mem::replace(&mut host.autopilot.queued, true)
        })
    }

    pub(crate) fn door_autopilot_soon_end(&self) {
        self.hpost("door_autopilot_soon_end", move |host| {
        host.autopilot.queued = false;
        });
    }

    /// A tick starts: false when one runs already (it will run once more).
    pub(crate) fn door_autopilot_tick_begin(&mut self) -> bool {
        self.hcall("door_autopilot_tick_begin", move |host| {
        if std::mem::replace(&mut host.autopilot.ticking, true) {
            host.autopilot.rerun = true;
            return false;
        }
        true
        })
    }

    /// The tick ended: whether it must run again.
    pub(crate) fn door_autopilot_tick_end(&mut self) -> bool {
        self.hcall("door_autopilot_tick_end", move |host| {
        host.autopilot.ticking = false;
        std::mem::take(&mut host.autopilot.rerun)
        })
    }

    pub(crate) fn door_probe_requests(&self, reads: &moe_host::orchestra::autopilot::TickReads) -> Vec<moe_host::orchestra::autopilot::ProbeRequest> {
        self.hread("door_probe_requests", move |host| {
        host.probe_requests(reads)
        })
    }

    pub(crate) fn door_autopilot_probed(&mut self, snapshot: moe_host::orchestra::autopilot::Snapshot) -> (Vec<std::path::PathBuf>, Option<u64>) {
        self.hcall("door_autopilot_probed", move |host| {
        host.autopilot_probed(snapshot)
        })
    }

    pub(crate) fn door_autopilot_on(&self, project: &std::path::Path) -> bool {
        self.hread("door_autopilot_on", move |host| {
        host.autopilot_on(project)
        })
    }

    /// Whether the last snapshot probed `project` (the Host keeps the probe; the decisions below read it there).
    pub(crate) fn door_autopilot_probed_project(&self, project: &std::path::Path) -> bool {
        self.hread("door_autopilot_probed_project", move |host| {
        host.autopilot.probes.contains_key(project)
        })
    }

    pub(crate) fn door_autopilot_integrate_step(&mut self, project: &std::path::Path, cards: &[moe_db::Card], reads: &moe_host::orchestra::autopilot::TickReads) -> Option<i64> {
        self.hcall("door_autopilot_integrate_step", move |host| {
        let probe = host.autopilot.probes.get(project).cloned()?;
        host.autopilot_integrate_step(project, &probe, cards, reads)
        })
    }

    pub(crate) fn door_autopilot_skip(&self, project: &std::path::Path, why: &str) {
        let project = project.to_path_buf();
        let why = why.to_owned();
        self.hpost("door_autopilot_skip", move |host| {
            let project = project.as_path();
            let why = why.as_str();
        host.autopilot_skip(project, why);
        });
    }

    pub(crate) fn door_autopilot_spawn_gate(&mut self, project: &std::path::Path, cards: &[moe_db::Card], data_free: Option<u64>) -> moe_host::orchestra::autopilot::SpawnGate {
        self.hcall("door_autopilot_spawn_gate", move |host| {
        match host.autopilot.probes.get(project).cloned() {
            Some(probe) => host.autopilot_spawn_gate(project, &probe, cards, data_free),
            None => moe_host::orchestra::autopilot::SpawnGate::Stop,
        }
        })
    }

    pub(crate) fn door_autopilot_spawn_pass(&mut self, cards: &[moe_db::Card], reads: &moe_host::orchestra::autopilot::TickReads) -> moe_host::orchestra::autopilot::SpawnPass {
        self.hcall("door_autopilot_spawn_pass", move |host| {
        host.autopilot_spawn_pass(cards, reads)
        })
    }

    pub(crate) fn door_project_cards(&self, project: &std::path::Path) -> Vec<moe_db::Card> {
        self.hread("door_project_cards", move |host| {
        host.project_cards(project)
        })
    }

    pub(crate) fn door_take_batch_toast(&mut self) -> Option<Vec<(i64, String, bool)>> {
        self.hcall("door_take_batch_toast", move |host| {
        host.take_batch_toast()
        })
    }

    /// What the Host knows about being quiet (the window adds what it knows).
    pub(crate) fn door_quiet_base(&self, fresh_board: bool) -> moe_host::orchestra::autopilot::Quiet {
        self.hread("door_quiet_base", move |host| {
        host.quiet_base(fresh_board)
        })
    }

    pub(crate) fn door_restart_step(&mut self, quiet: moe_host::orchestra::autopilot::Quiet) -> moe_host::orchestra::autopilot::RestartStep {
        self.hcall("door_restart_step", move |host| {
        host.restart_step(|| quiet)
        })
    }

    pub(crate) fn door_bundle_finished(&mut self, n: usize, r: Result<(), String>) -> moe_host::orchestra::autopilot::BundleNext {
        self.hcall("door_bundle_finished", move |host| {
        host.bundle_finished(n, r)
        })
    }

    pub(crate) fn door_autopilot_postpone(&self) {
        self.hpost("door_autopilot_postpone", move |host| {
        host.autopilot_postpone();
        });
    }

    /// Whether a restart is scheduled (it may have been postponed or handled meanwhile).
    pub(crate) fn door_restart_pending(&self) -> bool {
        self.hread("door_restart_pending", move |host| {
        host.autopilot.restart_at.is_some()
        })
    }

    pub(crate) fn door_restart_now(&mut self, quiet: moe_host::orchestra::autopilot::Quiet) -> moe_host::orchestra::autopilot::RestartNow {
        self.hcall("door_restart_now", move |host| {
        host.restart_now(|| quiet)
        })
    }
}

impl Moe {
    // ---- cards, spawn and the board tools (ADR 0051) ----
    pub(crate) fn door_move_card_unfenced(&mut self, id: i64, lane: &str, note: Option<&str>) -> Result<(moe_db::Card, moe_db::Card), String> {
        self.hcall("door_move_card_unfenced", move |host| {
        host.move_card_unfenced(id, lane, note)
        })
    }

    pub(crate) fn door_put_card_in_cache(&mut self, card: &moe_db::Card) {
        let card = card.clone();
        self.hcall("door_put_card_in_cache", move |host| {
            let card = &card;
        host.put_card_in_cache(card);
        });
    }

    /// A card from the cache; the database only when the cache has not seen it yet.
    pub(crate) fn door_cached_card(&self, id: i64) -> Option<moe_db::Card> {
        self.hread("door_cached_card", move |host| {
        host.cached_card(id)
        })
    }

    pub(crate) fn door_plan_card_move(&mut self, before: &moe_db::Card, card: &moe_db::Card, note: Option<&str>) -> moe_host::orchestra::cards::MovePlan {
        self.hcall("door_plan_card_move", move |host| {
        host.plan_card_move(before, card, note)
        })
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
        self.hread("door_reviewer_live", move |host| {
        host.sessions.iter().any(|s| s.role == "reviewer" && s.card_id == Some(card) && !s.archived && s.client.is_some())
        })
    }

    /// The idle workers whose card is still in building and may have lost its last `board_move` (restart resume).
    pub(crate) fn door_workers_to_nudge(&self) -> Vec<u64> {
        self.hread("door_workers_to_nudge", move |host| {
        let cards = &host.cards_by_id;
        host
            .sessions
            .iter()
            .filter(|s| s.role == "worker")
            .filter_map(|s| {
                let cid = s.card_id?;
                let card = cards.get(&cid)?;
                let owns = card.session_key.as_deref() == Some(s.key.as_str());
                moe_host::orchestra::resume::should_nudge_worker(&card.lane, owns, s.running, !s.queued.is_empty(), !moe_host::orchestra::cards::needs_brief(s.archived, &s.t.items), s.archived).then_some(s.id)
            })
            .collect()
        })
    }

    /// The workers that never got their first turn (no holder, no ACP session, no agent output), with their card.
    pub(crate) fn door_unbriefed_workers(&self) -> Vec<(u64, i64)> {
        self.hread("door_unbriefed_workers", move |host| {
        host.sessions.iter().filter(|s| s.role == "worker" && s.acp_id.is_none() && s.queued.is_empty() && moe_host::orchestra::cards::needs_brief(s.archived, &s.t.items) && !moe_acp::hold::alive(&s.key)).filter_map(|s| Some((s.id, s.card_id?))).collect()
        })
    }

    /// The session's role (`None` when there is no such session).
    pub(crate) fn door_session_role(&self, sid: u64) -> Option<String> {
        self.hread("door_session_role", move |host| {
        host.sessions.iter().find(|s| s.id == sid).map(|s| s.role.clone())
        })
    }

    pub(crate) fn door_session_card(&self, sid: u64) -> Option<i64> {
        self.hread("door_session_card", move |host| {
        host.sessions.iter().find(|s| s.id == sid).and_then(|s| s.card_id)
        })
    }

    pub(crate) fn door_session_agent(&self, sid: u64) -> Option<moe_acp::AgentKind> {
        self.hread("door_session_agent", move |host| {
        host.sessions.iter().find(|s| s.id == sid).map(|s| s.agent)
        })
    }

    pub(crate) fn door_session_key(&self, sid: u64) -> Option<String> {
        self.hread("door_session_key", move |host| {
        host.sessions.iter().find(|s| s.id == sid).map(|s| s.key.clone())
        })
    }

    /// A worker whose worktree could not be made: Autopilot must not retry the card, and the session goes (store row too).
    pub(crate) fn door_undo_worker_spawn(&self, sid: u64, card: i64) {
        self.hpost("door_undo_worker_spawn", move |host| {
        host.autopilot.spawn_failed.insert(card);
        if let Some(s) = host.sessions.iter().find(|s| s.id == sid) {
            moe_host::store::delete(&s.key);
        }
        host.sessions.retain(|s| s.id != sid);
        });
    }

    pub(crate) fn door_request_integrate(&mut self, id: i64, project: &std::path::Path) -> Result<moe_host::orchestra::integrate::IntegrateJob, moe_host::orchestra::integrate::IntegrateRefusal> {
        self.hcall("door_request_integrate", move |host| {
        host.request_integrate(id, project)
        })
    }

    pub(crate) fn door_projects(&self) -> Vec<std::path::PathBuf> {
        self.hread("door_projects", move |host| {
        host.projects.clone()
        })
    }

    pub(crate) fn door_cards_view(&self, cards: &[moe_db::Card], query: &moe_host::orchestra::BoardQuery) -> serde_json::Value {
        self.hread("door_cards_view", move |host| {
        moe_host::orchestra::cards_view(cards, &host.sessions, query)
        })
    }

    pub(crate) fn door_recent_head(&self, project: &std::path::Path) -> Option<String> {
        self.hread("door_recent_head", move |host| {
        host.autopilot.recent_head(project)
        })
    }

    pub(crate) fn door_recent_data_free(&self) -> Option<u64> {
        self.hread("door_recent_data_free", move |host| {
        host.autopilot.recent_data_free()
        })
    }

    /// The card an integrate is merging now, if any.
    pub(crate) fn door_integrating_card(&self) -> Option<i64> {
        self.hread("door_integrating_card", move |host| {
        host.integrating
        })
    }

    /// An ADR written while an integrate holds the checkout: committed right after it (ADR 0041).
    pub(crate) fn door_defer_adr_commit(&self, project: std::path::PathBuf, card: Option<i64>, commit: moe_host::orchestra::AdrCommit) {
        self.hpost("door_defer_adr_commit", move |host| {
        host.adr_deferred.push((project, card, commit));
        });
    }

    pub(crate) fn door_spawn_refusal(&self, project: &std::path::Path, card: &moe_db::Card, free: Option<u64>) -> Result<(), String> {
        self.hread("door_spawn_refusal", move |host| {
        host.spawn_refusal(project, card, free)
        })
    }
}

impl Moe {
    // ---- GitHub check monitors (card #464) ----
    pub(crate) fn door_watch_session_key(&self, sid: u64) -> Result<String, String> {
        self.hread("door_watch_session_key", move |host| {
        host.watch_session_key(sid)
        })
    }

    pub(crate) fn door_watches_of(&self, session: &str) -> Vec<moe_host::checks::Watch> {
        self.hread("door_watches_of", move |host| {
        host.watches_of(session)
        })
    }

    pub(crate) fn door_watch_stop(&mut self, session: &str, id: &str) -> Result<(), String> {
        self.hcall("door_watch_stop", move |host| {
        host.watch_stop(session, id)
        })
    }

    pub(crate) fn door_watch_start(&mut self, session: &str, repo: &str, pr: u64, on_finish: &str) -> Result<moe_host::check_watches::WatchStart, String> {
        self.hcall("door_watch_start", move |host| {
        host.watch_start(session, repo, pr, on_finish)
        })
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

    pub(crate) fn door_apply_check_results(&mut self, results: Vec<(String, Result<Option<String>, String>)>) -> Result<(), String> {
        self.hcall("door_apply_check_results", move |host| {
        host.apply_check_results(results)
        })
    }

    pub(crate) fn door_watches_all(&self) -> Vec<moe_host::checks::Watch> {
        self.hread("door_watches_all", move |host| {
        host.watches_all()
        })
    }

    pub(crate) fn door_watch_session(&self, key: &str, marker: &str) -> Option<moe_host::check_watches::WatchSession> {
        self.hread("door_watch_session", move |host| {
        host.watch_session(key, marker)
        })
    }

    pub(crate) fn door_watches_save(&self) -> Result<(), String> {
        self.hread("door_watches_save", move |host| {
        host.watches_save()
        })
    }

    pub(crate) fn door_watches_remove(&mut self, ids: &[String]) -> Result<(), String> {
        self.hcall("door_watches_remove", move |host| {
        host.watches_remove(ids)
        })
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

    /// The 1 s tick: a wake whose closing result never came and has been silent for 10 minutes ends. True while any session still works.
    pub(crate) fn door_tick_sessions(&mut self) -> bool {
        self.hcall("door_tick_sessions", move |host| {
        let mut more = false;
        for s in &mut host.sessions {
            if s.t.awake.is_some() && s.last_activity.elapsed().is_ok_and(|d| d > std::time::Duration::from_secs(600)) {
                tracing::warn!(sid = s.id, "agent awake with no output for 10 min; treating its work as ended");
                s.t.awake = None;
            }
            more |= s.working();
        }
        more
        })
    }

    /// Starts a settings refresh unless one is in flight; true when the read was started.
    pub(crate) fn door_refresh_settings(&mut self) -> bool {
        self.hcall("door_refresh_settings", move |host| {
        if host.settings_inflight {
            return false;
        }
        host.settings_inflight = true;
        host.settings_refreshed = std::time::Instant::now();
        host.load_settings_bg(moe_host::store::settings_generation());
        true
        })
    }

    /// The settings cache is older than its TTL.
    pub(crate) fn door_settings_stale(&self) -> bool {
        self.hread("door_settings_stale", move |host| {
        host.settings_refreshed.elapsed() >= moe_host::store::SETTING_TTL
        })
    }

    pub(crate) fn door_cards_sorted(&self) -> std::sync::Arc<Vec<moe_db::Card>> {
        self.snap.cards_sorted.clone()
    }
}

impl Moe {
    // ---- plugins, limits and the board snapshot (ADR 0014/0015, card #464) ----
    /// The plugin host's shared UI state (bands, panels, views, load state): an owned handle, locked by the caller.
    pub(crate) fn door_plugin_shared(&self) -> std::sync::Arc<std::sync::Mutex<moe_plugins::Shared>> {
        self.plugin_shared.clone()
    }

    pub(crate) fn door_busy_plugins(&self) -> std::collections::HashSet<String> {
        self.plugin_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).busy.clone()
    }

    pub(crate) fn door_plugin_is_busy(&self, plugin: &str) -> bool {
        self.plugin_shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).busy.contains(plugin)
    }

    pub(crate) fn door_take_plugin_notes(&self) -> Vec<moe_plugins::NoteOp> {
        self.hread("door_take_plugin_notes", move |host| {
        host.plugins.take_notes()
        })
    }

    pub(crate) fn door_plugin_tick(&mut self) -> moe_host::plugin_glue::PluginTick {
        self.hcall("door_plugin_tick", move |host| {
        host.plugin_tick()
        })
    }

    pub(crate) fn door_plugin_send_ok(&self, session: u64) -> bool {
        self.hread("door_plugin_send_ok", move |host| {
        host.plugin_send_ok(session)
        })
    }

    pub(crate) fn door_limits_due(&self) -> bool {
        self.hread("door_limits_due", move |host| {
        host.limits_fetched.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(180))
        })
    }

    pub(crate) fn door_limits_begin(&mut self) -> Option<Vec<moe_host::accounts::AgentProfile>> {
        self.hcall("door_limits_begin", move |host| {
        host.limits_begin()
        })
    }

    pub(crate) fn door_apply_limits(&mut self, fetched: moe_host::board::LimitsFetch, now: i64) -> moe_host::board::LimitsApplied {
        self.hcall("door_apply_limits", move |host| {
        host.apply_limits(fetched, now)
        })
    }

    pub(crate) fn door_apply_board_snapshot(&mut self, snap: moe_host::board::BoardSnapshot, watched: bool) -> moe_host::board::Applied {
        self.hcall("door_apply_board_snapshot", move |host| {
        host.apply_board_snapshot(snap, watched)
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

    pub(crate) fn door_plugins_set_lang(&self, lang: &str) {
        let lang = lang.to_owned();
        self.hpost("door_plugins_set_lang", move |host| {
            let lang = lang.as_str();
        host.plugins.set_lang(lang);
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
        self.hread("door_auto_continue", move |host| {
        host.auto_continue
        })
    }
}

/// What the shell's mirror copies from the Host (card #464), owned.
pub(crate) struct MirrorFacts {
    pub projects: Vec<std::path::PathBuf>,
    pub perm_rules: Vec<moe_core::permrules::PermRule>,
    pub profiles: Vec<moe_host::accounts::AgentProfile>,
    pub keep_awake_mode: moe_host::keep_awake::KeepAwakeMode,
    pub limit_mode: moe_core::sleep::LimitMode,
}

impl Moe {
    // ---- projects and the mirror (card #464) ----
    /// `door_mirror_facts`, answered later (card #507): the handlers that change a mirrored fact ask for it without waiting.
    pub(crate) fn door_mirror_facts_async(&self) -> impl std::future::Future<Output = Option<MirrorFacts>> + Send + 'static + use<> {
        self.hcall_async("door_mirror_facts_async", move |host| MirrorFacts {
            projects: host.projects.clone(),
            perm_rules: host.perm_rules.clone(),
            profiles: host.agent_profiles.clone(),
            keep_awake_mode: host.keep_awake_mode,
            limit_mode: host.limit_mode,
        })
    }

    pub(crate) fn door_plugin_manifests_async(&self) -> impl std::future::Future<Output = Option<Vec<moe_plugins::Manifest>>> + Send + 'static + use<> {
        self.hcall_async("door_plugin_manifests_async", move |host| host.plugins.plugins())
    }

    pub(crate) fn door_mirror_facts(&self) -> MirrorFacts {
        self.hread("door_mirror_facts", move |host| {
        MirrorFacts {
            projects: host.projects.clone(),
            perm_rules: host.perm_rules.clone(),
            profiles: host.agent_profiles.clone(),
            keep_awake_mode: host.keep_awake_mode,
            limit_mode: host.limit_mode,
        }
        })
    }

    pub(crate) fn door_plugin_manifests(&self) -> Vec<moe_plugins::Manifest> {
        self.hread("door_plugin_manifests", move |host| {
        host.plugins.plugins()
        })
    }

    pub(crate) fn door_take_lid_warning(&mut self) -> bool {
        self.hcall("door_take_lid_warning", move |host| {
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
    pub(crate) fn door_apply_rule_answer(&mut self, sid: u64, idx: usize, verdict: moe_core::permrules::Verdict, project: &str, lang: moe_i18n::Lang) -> bool {
        self.hcall("door_apply_rule_answer", move |host| {
        host.apply_rule_answer(sid, idx, verdict, project, &moe_i18n::I18n::new(lang))
        })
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

    pub(crate) fn door_list_sessions_data(&self, caller: Option<u64>, a: moe_host::mcp_rules::ListArgs<'_>) -> Result<(Option<String>, Vec<moe_proto::SessionInfo>), String> {
        self.hread("door_list_sessions_data", move |host| {
        host.list_sessions_data(caller, &a)
        })
    }

    pub(crate) fn door_session_data(&self, id: u64) -> Result<moe_proto::SessionInfo, String> {
        self.hread("door_session_data", move |host| {
        host.session_data(id)
        })
    }

    pub(crate) fn door_authenticate_call(&self, tool: &str, from: Option<&str>, token: Option<&str>) -> moe_host::mcp_rules::Caller {
        self.hread("door_authenticate_call", move |host| {
        host.authenticate_call(tool, from, token)
        })
    }

    pub(crate) fn door_may_dismiss(&self, from: Option<u64>, id: u64) -> Result<(), String> {
        self.hread("door_may_dismiss", move |host| {
        host.may_dismiss(from, id)
        })
    }

    pub(crate) fn door_publish_artifact(&mut self, from: Option<u64>, a: serde_json::Value) -> Result<String, String> {
        self.hcall("door_publish_artifact", move |host| {
        host.publish_artifact(from, &a)
        })
    }

    pub(crate) fn door_transcript_tool(&mut self, tool: &str, from: Option<u64>, a: serde_json::Value) -> Result<String, String> {
        self.hcall("door_transcript_tool", move |host| {
        host.transcript_tool(tool, from, &a)
        })
    }

    pub(crate) fn door_subscribe_changes(&self) -> futures::channel::mpsc::UnboundedReceiver<moe_host::host::Change> {
        self.hread("door_subscribe_changes", move |host| {
        host.changes.subscribe()
        })
    }

    pub(crate) fn door_take_done(&mut self) -> moe_host::work::Done {
        self.hcall("door_take_done", move |host| {
        host.take_done()
        })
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
    pub(crate) fn door_keep_awake_bridge(&self) -> bool {
        self.hread("door_keep_awake_bridge", move |host| {
        host.keep_awake_bridge()
        })
    }
}

impl Moe {
    // ---- startup, accounts, search snapshots and models (card #464) ----
    /// Loads the sessions of earlier launches (newest first, in the user's drag order) into the Host.
    pub(crate) fn door_restore_saved_sessions(&mut self) {
        self.hcall("door_restore_saved_sessions", move |host| {
        let mut n = host.next_id;
        let saved = moe_host::store::load_rows(|| {
            n += 1;
            n - 1
        });
        host.next_id = n;
        host.sessions = saved;
        });
    }

    /// Notes a keystroke for the autopilot's quiet window.
    pub(crate) fn door_note_input(&self) {
        self.hpost("door_note_input", move |host| {
        host.autopilot.last_input = Some(std::time::Instant::now());
        });
    }

    /// Sessions still on the placeholder model list get the discovered one.
    pub(crate) fn door_fill_placeholder_models(&mut self, agent: moe_acp::AgentKind, models: Vec<moe_host::session::ModelOpt>) {
        self.hcall("door_fill_placeholder_models", move |host| {
        for s in &mut host.sessions {
            if s.agent == agent && moe_host::session::is_placeholder_models(&s.models) {
                s.models.clone_from(&models);
            }
        }
        });
    }

    /// The model list of the first session of `agent` that has a real one.
    pub(crate) fn door_session_models(&self, agent: moe_acp::AgentKind) -> Option<Vec<moe_host::session::ModelOpt>> {
        self.snap.session_models(agent)
    }

    pub(crate) fn door_council_decisions(&self, project: &str) -> Vec<moe_db::CouncilDecision> {
        self.hread("door_council_decisions", move |host| {
        host.council_cache.get(project).cloned().unwrap_or_default()
        })
    }

    pub(crate) fn door_profile_env(&self, agent: moe_acp::AgentKind, profile_id: &str) -> Vec<(String, String)> {
        self.hread("door_profile_env", move |host| {
        host.agent_profiles.iter().find(|p| p.id == profile_id && p.agent_kind() == Some(agent)).and_then(moe_host::accounts::AgentProfile::env_pair).into_iter().collect()
        })
    }

    pub(crate) fn door_profile_label(&self, agent: moe_acp::AgentKind, profile_id: &str) -> Option<String> {
        self.hread("door_profile_label", move |host| {
        host.agent_profiles.iter().find(|p| p.id == profile_id && p.agent_kind() == Some(agent)).map(|p| p.label.clone())
        })
    }

    pub(crate) fn door_limits_for(&self, agent: moe_acp::AgentKind, profile_id: Option<&str>) -> Option<moe_host::limits::PlanLimits> {
        self.snap.limits_for(agent, profile_id).cloned()
    }

    /// Makes a new account profile and launches its CLI login; None when none can be made.
    pub(crate) fn door_add_agent_profile(&mut self, agent: moe_acp::AgentKind) -> bool {
        self.hcall("door_add_agent_profile", move |host| {
        let Some(profile) = moe_host::accounts::create_profile(agent, &host.agent_profiles, None) else { return false };
        if let Err(e) = moe_host::accounts::launch_profile_login(&profile) {
            tracing::warn!(profile = %profile.id, error = %e, "could not launch profile login");
        }
        host.agent_profiles.push(profile);
        moe_host::accounts::save_profiles(&host.agent_profiles);
        host.limits_fetched = None;
        true
        })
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
        self.hread("door_refresh_search_snapshots", move |host| {
        crate::search::refresh_snapshots(&mut snaps, host.sessions.iter().filter(|s| !archived_only || s.archived));
        snaps
        })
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
