//! The one place the shell's session areas ask the Host for things that are not a session read or a `SessionEdit`
//! (card #503, ADR 0061). Every method is a named, typed call: the swap of the Host's owner (#502) replaces the body of
//! each with a Command on the mailbox, and no area file changes. The areas (connect, migrate, retry, load, read, write,
//! send, queue) never write `.host.`; the ratchet in `characterization/host_access.rs` keeps it so.

use moe_host::retry::TurnFailure;
use moe_host::retry_host::{RetryOutcome, RetrySend};

use super::Moe;

impl Moe {
    // ---- retry (card #458) ----
    pub(super) fn door_retry_turn_end(&mut self, sid: u64, failure: Option<&TurnFailure>, stopped: bool, now: i64) -> RetryOutcome {
        self.host.retry_turn_end(sid, failure, stopped, now)
    }

    /// Notes the tick; true when a booking is due now and no probe is running (the probe is then marked running).
    pub(super) fn door_retry_begin_probe(&mut self, now: i64) -> bool {
        self.host.retry_tick_seen(now);
        self.host.retry_next_due(now) == Some(0) && !std::mem::replace(&mut self.host.retry_probing, true)
    }

    pub(super) fn door_retry_pass(&mut self, now: i64, online: bool) -> Vec<RetrySend> {
        self.host.retry_probing = false;
        self.host.retry_pass(now, online)
    }
}

impl Moe {
    // ---- load ----
    /// Marks the transcripts of `keys` as loading, then reads them off-thread. `probe` (it never sees the Host) runs beside the read.
    pub(super) fn door_load_transcripts<P: Send + 'static>(&mut self, what: &'static str, keys: Vec<String>, probe: Option<impl FnOnce() -> P + Send + 'static>) {
        self.host.mark_loading(&keys);
        self.host.load_transcripts_bg(what, keys, probe);
    }

    /// Reads `keys` without marking them (`SessionEdit::BeginLoad` already did).
    pub(super) fn door_load_marked(&mut self, what: &'static str, keys: Vec<String>) {
        self.host.load_transcripts_bg::<()>(what, keys, None::<fn()>);
    }

    pub(super) fn door_apply_loaded(&mut self, loaded: Vec<moe_host::store::LoadedTranscript>) -> Vec<u64> {
        self.host.apply_loaded(loaded)
    }

    /// The launch probe's branches land on the sessions that had none.
    pub(super) fn door_fill_branches(&mut self, branches: std::collections::HashMap<String, String>) {
        for s in &mut self.host.sessions {
            if s.branch_name.is_none() {
                s.branch_name = branches.get(&s.key).cloned();
            }
        }
    }
}

impl Moe {
    // ---- queue (ADR 0038) ----
    pub(super) fn door_persist_pending(&mut self) {
        self.host.persist_pending();
    }

    pub(super) fn door_restore_pending(&mut self) {
        self.host.restore_pending();
    }

    /// The coordinators that have notices waiting.
    pub(super) fn door_coord_queue_ids(&self) -> Vec<u64> {
        self.host.coord_queue.keys().copied().collect()
    }
}

impl Moe {
    // ---- read ----
    pub(super) fn door_read_command(&self, cmd: &moe_proto::Command, caller: Option<u64>) -> Result<moe_proto::Reply, moe_proto::ProtoError> {
        self.host.read_command(cmd, caller, self.hub.board_version())
    }

    /// The session a read waits on while its transcript is not in memory.
    pub(super) fn door_unloaded_target(&self, cmd: &moe_proto::Command) -> Option<u64> {
        self.host.unloaded_target(cmd)
    }

    /// The protocol's view of session `sid`.
    pub(super) fn door_session_info(&self, sid: u64, cut: Option<usize>) -> Option<moe_proto::SessionInfo> {
        self.host.session(sid).map(|s| self.host.session_info(s, cut))
    }

    pub(super) fn door_card_view(&self, card: &moe_db::Card, shown: &moe_host::orchestra::Shown) -> moe_proto::CardView {
        self.host.card_view(card, shown)
    }
}

impl Moe {
    // ---- write ----
    pub(super) fn door_delivery_how(&self, user: bool, id: u64, priority: &str) -> Result<moe_host::mcp_rules::Delivery, String> {
        self.host.delivery_how(user, id, priority)
    }

    pub(super) fn door_sender_label(&self, from: Option<u64>) -> String {
        self.host.sender_label(from)
    }

    pub(super) fn door_start_target(&self, from: Option<u64>, agent: Option<&str>, cwd: Option<std::path::PathBuf>, default_agent: moe_acp::AgentKind, default_cwd: &std::path::Path) -> (moe_acp::AgentKind, std::path::PathBuf) {
        self.host.start_target(from, agent, cwd, default_agent, default_cwd)
    }

    pub(super) fn door_name_new_session(&mut self, id: u64, title: Option<&str>, prompt: Option<&str>) {
        self.host.name_new_session(id, title, prompt);
    }

    pub(super) fn door_stop_target(&self, from: Option<u64>, id: u64) -> Result<moe_host::write::StopTarget, String> {
        self.host.stop_target(from, id)
    }

    pub(super) fn door_stash_image(&mut self, img: moe_core::Img) -> moe_proto::ImageRef {
        self.host.stash_image(img)
    }

    pub(super) fn door_take_stashed(&mut self, r: &moe_proto::ImageRef) -> Result<moe_core::Img, moe_proto::ProtoError> {
        self.host.take_stashed(r)
    }

    pub(super) fn door_apply_new_session_choices(&mut self, key: &str, model: Option<String>, effort: Option<String>, perm_mode: Option<String>) {
        self.host.apply_new_session_choices(key, &model, &effort, &perm_mode);
    }

    pub(super) fn door_answer_plan(&self, sid: u64, index: usize, option_id: Option<&str>, answers: bool, remember: Option<moe_proto::Remember>) -> Result<moe_host::write::AnswerPlan, moe_proto::ProtoError> {
        self.host.answer_plan(sid, index, option_id, answers, remember)
    }
}

impl Moe {
    // ---- migrate (ADR 0017/0018) ----
    pub(super) fn door_migration_before(&self, sid: u64) -> Option<moe_host::migrate::Before> {
        self.host.migration_before(sid)
    }

    pub(super) fn door_switch_model_in_place(&mut self, sid: u64, target_model: Option<String>, from_label: &str, to_label: &str, was_running: bool) {
        self.host.switch_model_in_place(sid, target_model, from_label, to_label, was_running);
    }

    /// Cancels the turn the agent is running now, without the bookkeeping of a user stop.
    pub(super) fn door_cancel_agent_turn(&self, sid: u64) {
        if let Some(s) = self.host.session(sid)
            && let (Some(c), Some(a)) = (&s.client, &s.acp_id)
        {
            c.cancel(a);
        }
    }

    /// The coordinator's prompt for a migration: the board of `cwd` with the sessions on it.
    pub(super) fn door_coordinator_prompt(&self, cwd: &std::path::Path, cards: &[moe_db::Card]) -> String {
        let board = moe_host::orchestra::cards_json(cards, &self.host.sessions);
        moe_host::orchestra::coordinator_prompt(cwd, &board)
    }

    pub(super) fn door_role_instructions_of(&self, sid: u64, role: &str) -> Option<String> {
        self.host.role_instructions_of(sid, role)
    }

    pub(super) fn door_swap_engine(&mut self, m: moe_host::migrate::CrossMigration, instructions: Option<String>, git_summary: Option<&str>, expired: &str) -> Option<String> {
        self.host.swap_engine(m, instructions, git_summary, expired)
    }

    pub(super) fn door_limit_mode(&self) -> moe_core::sleep::LimitMode {
        self.host.limit_mode
    }

    pub(super) fn door_agent_profiles(&self) -> Vec<moe_host::accounts::AgentProfile> {
        self.host.agent_profiles.clone()
    }
}

impl Moe {
    // ---- connect and the turn's end ----
    /// The MCP servers the plugins add to every agent.
    pub(super) fn door_plugin_mcp_servers(&self) -> Vec<serde_json::Value> {
        self.host.plugins.mcp_servers()
    }

    pub(super) fn door_connect_allowed(&self, sid: u64) -> bool {
        self.host.connect_allowed(sid)
    }

    pub(super) fn door_is_current_connection(&self, sid: u64, generation: u64) -> bool {
        moe_host::connect::is_current_connection(&self.host.sessions, sid, generation)
    }

    pub(super) fn door_begin_reattach(&mut self, sid: u64) -> Option<moe_host::connect::ReattachPlan> {
        self.host.begin_reattach(sid)
    }

    pub(super) fn door_reattach_superseded(&mut self, sid: u64, generation: u64) {
        self.host.reattach_superseded(sid, generation);
    }

    /// The holder answered: true while the connection is still the current one.
    pub(super) fn door_reattached(&mut self, sid: u64, generation: u64, client: std::sync::Arc<moe_acp::Client>) -> bool {
        self.host.reattached(sid, generation, client)
    }

    pub(super) fn door_reattach_failed(&mut self, sid: u64, generation: u64) {
        self.host.reattach_failed(sid, generation);
    }

    pub(super) fn door_apply_opened(&mut self, sid: u64, opened: Result<(std::sync::Arc<moe_acp::Client>, String, serde_json::Value), moe_acp::AcpError>, hint: &str) -> moe_host::connect::Opened {
        self.host.apply_opened(sid, opened, hint)
    }

    /// Plugins (e.g. Backboard) hear that session `sid` started; they never block the chat.
    pub(super) fn door_emit_session_start(&mut self, sid: u64) {
        if let Some(s) = self.host.session(sid) {
            self.host.plugins.emit(moe_plugins::wit::Event::SessionStart(moe_host::plugin_glue::wit_session(s)));
        }
    }

    pub(super) fn door_observe_agent_event(&mut self, sid: u64, ev: &moe_acp::Event) -> Vec<moe_host::agent_event::UiEffect> {
        self.host.observe_agent_event(sid, ev)
    }

    pub(super) fn door_take_agent_event(&mut self, sid: u64, ev: moe_acp::Event, lang: moe_i18n::Lang) -> moe_host::connect::Applied {
        self.host.take_agent_event(sid, ev, lang)
    }

    pub(super) fn door_turn_already_closed(&self, sid: u64) -> bool {
        self.host.turn_already_closed(sid)
    }

    pub(super) fn door_take_user_stopped(&mut self, sid: u64) -> bool {
        self.host.take_user_stopped(sid)
    }

    pub(super) fn door_is_idle_compacting(&self, sid: u64) -> bool {
        self.host.is_idle_compacting(sid)
    }

    pub(super) fn door_end_turn_state(&mut self, sid: u64, cancelled: bool, failed: bool, was_idle_compact: bool) -> Option<u64> {
        self.host.end_turn_state(sid, cancelled, failed, was_idle_compact)
    }

    pub(super) fn door_settle_idle_compaction(&mut self, sid: u64, error: Option<&str>) {
        self.host.settle_idle_compaction(sid, error);
    }

    pub(super) fn door_push_turn_error(&mut self, sid: u64, msg: &str) {
        self.host.push_turn_error(sid, msg);
    }

    pub(super) fn door_record_turn_end(&mut self, sid: u64, resp: &serde_json::Value, secs: u64) -> Option<(Option<String>, String, std::path::PathBuf)> {
        self.host.record_turn_end(sid, resp, secs)
    }

    pub(super) fn door_after_turn(&mut self, sid: u64, stop: &str, asleep: bool) -> moe_host::send::AfterTurn {
        self.host.after_turn(sid, stop, asleep)
    }

    /// Some agent is asleep on a plan limit.
    pub(super) fn door_any_asleep(&self) -> bool {
        !self.host.sleeps.is_empty()
    }
}

impl Moe {
    // ---- sessions: the read-model and the edit door, and what the session screens ask ----
    /// The read model of the sessions (card #460). #502 replaces what is behind it with the session mirror.
    pub(super) fn door_sessions(&self) -> &dyn moe_proto::SessionsRead {
        &self.host
    }

    pub(super) fn door_current_id(&self) -> Option<u64> {
        self.host.current
    }

    pub(super) fn door_set_current(&mut self, id: Option<u64>) {
        self.host.current = id;
    }

    /// The session on screen as the Host's own type. Kept for the callers that still read `Session` fields; they move to
    /// `current()` (a read model) as they are touched.
    pub(super) fn door_cur(&self) -> Option<&moe_host::session::Session> {
        self.host.current.and_then(|id| self.host.session(id))
    }

    pub(super) fn door_edit(&mut self, sid: u64, edit: super::SessionEdit) -> Option<super::Edited> {
        self.host.edit(sid, edit)
    }

    pub(super) fn door_save_all(&self) -> moe_host::store::QuitStats {
        self.host.save_all()
    }

    pub(super) fn door_save(&self, sid: u64) {
        self.host.save(sid);
    }

    pub(super) fn door_rename_session(&mut self, id: u64, title: &str) {
        self.host.rename_session(id, title);
    }

    pub(super) fn door_fork_seed(&self, sid: u64, upto: Option<usize>) -> Option<moe_host::sessions::ForkSeed> {
        self.host.fork_seed(sid, upto)
    }

    pub(super) fn door_plant_fork(&mut self, id: u64, seed: moe_host::sessions::ForkSeed) {
        self.host.plant_fork(id, seed);
    }

    pub(super) fn door_rewind_session(&mut self, sid: u64, idx: usize) {
        self.host.rewind_session(sid, idx);
    }

    pub(super) fn door_halt_session(&mut self, sid: u64) {
        self.host.halt_session(sid);
    }

    pub(super) fn door_stop_all_agents(&self) {
        self.host.sessions.iter().for_each(moe_host::session::stop_agent);
    }

    /// What a side chat forks from: the main session's agent, folder, title and a markdown of its conversation.
    pub(super) fn door_side_fork_source(&self, main: u64) -> Option<(moe_acp::AgentKind, std::path::PathBuf, String, String)> {
        let m = self.host.session(main)?;
        Some((m.agent, m.cwd.clone(), m.display_title().to_string(), moe_host::sessions::transcript_markdown(m)))
    }

    pub(super) fn door_archive_sessions(&mut self, ids: &[u64]) {
        self.host.archive_sessions(ids);
    }

    pub(super) fn door_delete_sessions(&mut self, ids: Vec<u64>) -> moe_host::sessions::Deleted {
        self.host.delete_sessions(ids)
    }

    pub(super) fn door_move_session(&mut self, moved: u64, before: u64) -> bool {
        self.host.move_session(moved, before)
    }

    pub(super) fn door_in_worktree(&self, cwd: &std::path::Path) -> bool {
        self.host.in_worktree(cwd)
    }

    pub(super) fn door_insert_session(&mut self, agent: moe_acp::AgentKind, cwd: std::path::PathBuf, parent: Option<u64>, branch: Option<String>, level: moe_core::Level, mode: &str) -> u64 {
        self.host.insert_session(agent, cwd, parent, branch, level, mode)
    }

    /// Plugins hear that session `sid` took the focus.
    pub(super) fn door_emit_focus(&mut self, sid: u64) {
        if let Some(s) = self.host.session(sid) {
            self.host.plugins.emit(moe_plugins::wit::Event::Focus(moe_host::plugin_glue::wit_session(s)));
        }
    }

    /// The notices held for coordinator `id` go with its /clear.
    pub(super) fn door_forget_coord_notices(&mut self, id: u64) {
        self.host.coord_queue.remove(&id);
        self.host.coord_later.remove(&id);
    }
}
