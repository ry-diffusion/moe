//! The one place the shell's session areas ask the Host for things that are not a session read or a `SessionEdit`
//! (card #503, ADR 0061). Every method is a named, typed call: the swap of the Host's owner (#502) replaces the body of
//! each with a Command on the mailbox, and no area file changes. The areas (connect, migrate, retry, load, read, write,
//! send, queue) never write `.host.`; the ratchet in `characterization/host_access.rs` keeps it so.

use moe_host::retry::TurnFailure;
use moe_host::retry_host::{RetryOutcome, RetrySend};

use super::Moe;

impl Moe {
    // ---- retry (card #458) ----
    pub(crate) fn door_retry_turn_end(&mut self, sid: u64, failure: Option<&TurnFailure>, stopped: bool, now: i64) -> RetryOutcome {
        self.host.retry_turn_end(sid, failure, stopped, now)
    }

    /// Notes the tick; true when a booking is due now and no probe is running (the probe is then marked running).
    pub(crate) fn door_retry_begin_probe(&mut self, now: i64) -> bool {
        self.host.retry_tick_seen(now);
        self.host.retry_next_due(now) == Some(0) && !std::mem::replace(&mut self.host.retry_probing, true)
    }

    pub(crate) fn door_retry_pass(&mut self, now: i64, online: bool) -> Vec<RetrySend> {
        self.host.retry_probing = false;
        self.host.retry_pass(now, online)
    }
}

impl Moe {
    // ---- load ----
    /// Marks the transcripts of `keys` as loading, then reads them off-thread. `probe` (it never sees the Host) runs beside the read.
    pub(crate) fn door_load_transcripts<P: Send + 'static>(&mut self, what: &'static str, keys: Vec<String>, probe: Option<impl FnOnce() -> P + Send + 'static>) {
        self.host.mark_loading(&keys);
        self.host.load_transcripts_bg(what, keys, probe);
    }

    /// Reads `keys` without marking them (`SessionEdit::BeginLoad` already did).
    pub(crate) fn door_load_marked(&mut self, what: &'static str, keys: Vec<String>) {
        self.host.load_transcripts_bg::<()>(what, keys, None::<fn()>);
    }

    pub(crate) fn door_apply_loaded(&mut self, loaded: Vec<moe_host::store::LoadedTranscript>) -> Vec<u64> {
        self.host.apply_loaded(loaded)
    }

    /// The launch probe's branches land on the sessions that had none.
    pub(crate) fn door_fill_branches(&mut self, branches: std::collections::HashMap<String, String>) {
        for s in &mut self.host.sessions {
            if s.branch_name.is_none() {
                s.branch_name = branches.get(&s.key).cloned();
            }
        }
    }
}

impl Moe {
    // ---- queue (ADR 0038) ----
    pub(crate) fn door_persist_pending(&mut self) {
        self.host.persist_pending();
    }

    pub(crate) fn door_restore_pending(&mut self) {
        self.host.restore_pending();
    }

    /// The coordinators that have notices waiting.
    pub(crate) fn door_coord_queue_ids(&self) -> Vec<u64> {
        self.host.coord_queue.keys().copied().collect()
    }
}

impl Moe {
    // ---- read ----
    pub(crate) fn door_read_command(&self, cmd: &moe_proto::Command, caller: Option<u64>) -> Result<moe_proto::Reply, moe_proto::ProtoError> {
        self.host.read_command(cmd, caller, self.hub.board_version())
    }

    /// The session a read waits on while its transcript is not in memory.
    pub(crate) fn door_unloaded_target(&self, cmd: &moe_proto::Command) -> Option<u64> {
        self.host.unloaded_target(cmd)
    }

    /// The protocol's view of session `sid`.
    pub(crate) fn door_session_info(&self, sid: u64, cut: Option<usize>) -> Option<moe_proto::SessionInfo> {
        self.host.session(sid).map(|s| self.host.session_info(s, cut))
    }

    pub(crate) fn door_card_view(&self, card: &moe_db::Card, shown: &moe_host::orchestra::Shown) -> moe_proto::CardView {
        self.host.card_view(card, shown)
    }
}

impl Moe {
    // ---- write ----
    pub(crate) fn door_delivery_how(&self, user: bool, id: u64, priority: &str) -> Result<moe_host::mcp_rules::Delivery, String> {
        self.host.delivery_how(user, id, priority)
    }

    pub(crate) fn door_sender_label(&self, from: Option<u64>) -> String {
        self.host.sender_label(from)
    }

    pub(crate) fn door_start_target(&self, from: Option<u64>, agent: Option<&str>, cwd: Option<std::path::PathBuf>, default_agent: moe_acp::AgentKind, default_cwd: &std::path::Path) -> (moe_acp::AgentKind, std::path::PathBuf) {
        self.host.start_target(from, agent, cwd, default_agent, default_cwd)
    }

    pub(crate) fn door_name_new_session(&mut self, id: u64, title: Option<&str>, prompt: Option<&str>) {
        self.host.name_new_session(id, title, prompt);
    }

    pub(crate) fn door_stop_target(&self, from: Option<u64>, id: u64) -> Result<moe_host::write::StopTarget, String> {
        self.host.stop_target(from, id)
    }

    pub(crate) fn door_stash_image(&mut self, img: moe_core::Img) -> moe_proto::ImageRef {
        self.host.stash_image(img)
    }

    pub(crate) fn door_take_stashed(&mut self, r: &moe_proto::ImageRef) -> Result<moe_core::Img, moe_proto::ProtoError> {
        self.host.take_stashed(r)
    }

    pub(crate) fn door_apply_new_session_choices(&mut self, key: &str, model: Option<String>, effort: Option<String>, perm_mode: Option<String>) {
        self.host.apply_new_session_choices(key, &model, &effort, &perm_mode);
    }

    pub(crate) fn door_answer_plan(&self, sid: u64, index: usize, option_id: Option<&str>, answers: bool, remember: Option<moe_proto::Remember>) -> Result<moe_host::write::AnswerPlan, moe_proto::ProtoError> {
        self.host.answer_plan(sid, index, option_id, answers, remember)
    }
}

impl Moe {
    // ---- migrate (ADR 0017/0018) ----
    pub(crate) fn door_migration_before(&self, sid: u64) -> Option<moe_host::migrate::Before> {
        self.host.migration_before(sid)
    }

    pub(crate) fn door_switch_model_in_place(&mut self, sid: u64, target_model: Option<String>, from_label: &str, to_label: &str, was_running: bool) {
        self.host.switch_model_in_place(sid, target_model, from_label, to_label, was_running);
    }

    /// Cancels the turn the agent is running now, without the bookkeeping of a user stop.
    pub(crate) fn door_cancel_agent_turn(&self, sid: u64) {
        if let Some(s) = self.host.session(sid)
            && let (Some(c), Some(a)) = (&s.client, &s.acp_id)
        {
            c.cancel(a);
        }
    }

    /// The coordinator's prompt for a migration: the board of `cwd` with the sessions on it.
    pub(crate) fn door_coordinator_prompt(&self, cwd: &std::path::Path, cards: &[moe_db::Card]) -> String {
        let board = moe_host::orchestra::cards_json(cards, &self.host.sessions);
        moe_host::orchestra::coordinator_prompt(cwd, &board)
    }

    pub(crate) fn door_role_instructions_of(&self, sid: u64, role: &str) -> Option<String> {
        self.host.role_instructions_of(sid, role)
    }

    pub(crate) fn door_swap_engine(&mut self, m: moe_host::migrate::CrossMigration, instructions: Option<String>, git_summary: Option<&str>, expired: &str) -> Option<String> {
        self.host.swap_engine(m, instructions, git_summary, expired)
    }

    pub(crate) fn door_limit_mode(&self) -> moe_core::sleep::LimitMode {
        self.host.limit_mode
    }

    pub(crate) fn door_agent_profiles(&self) -> Vec<moe_host::accounts::AgentProfile> {
        self.host.agent_profiles.clone()
    }
}

impl Moe {
    // ---- connect and the turn's end ----
    /// The MCP servers the plugins add to every agent.
    pub(crate) fn door_plugin_mcp_servers(&self) -> Vec<serde_json::Value> {
        self.host.plugins.mcp_servers()
    }

    pub(crate) fn door_connect_allowed(&self, sid: u64) -> bool {
        self.host.connect_allowed(sid)
    }

    pub(crate) fn door_is_current_connection(&self, sid: u64, generation: u64) -> bool {
        moe_host::connect::is_current_connection(&self.host.sessions, sid, generation)
    }

    pub(crate) fn door_begin_reattach(&mut self, sid: u64) -> Option<moe_host::connect::ReattachPlan> {
        self.host.begin_reattach(sid)
    }

    pub(crate) fn door_reattach_superseded(&mut self, sid: u64, generation: u64) {
        self.host.reattach_superseded(sid, generation);
    }

    /// The holder answered: true while the connection is still the current one.
    pub(crate) fn door_reattached(&mut self, sid: u64, generation: u64, client: std::sync::Arc<moe_acp::Client>) -> bool {
        self.host.reattached(sid, generation, client)
    }

    pub(crate) fn door_reattach_failed(&mut self, sid: u64, generation: u64) {
        self.host.reattach_failed(sid, generation);
    }

    pub(crate) fn door_apply_opened(&mut self, sid: u64, opened: Result<(std::sync::Arc<moe_acp::Client>, String, serde_json::Value), moe_acp::AcpError>, hint: &str) -> moe_host::connect::Opened {
        self.host.apply_opened(sid, opened, hint)
    }

    /// Plugins (e.g. Backboard) hear that session `sid` started; they never block the chat.
    pub(crate) fn door_emit_session_start(&mut self, sid: u64) {
        if let Some(s) = self.host.session(sid) {
            self.host.plugins.emit(moe_plugins::wit::Event::SessionStart(moe_host::plugin_glue::wit_session(s)));
        }
    }

    pub(crate) fn door_observe_agent_event(&mut self, sid: u64, ev: &moe_acp::Event) -> Vec<moe_host::agent_event::UiEffect> {
        self.host.observe_agent_event(sid, ev)
    }

    pub(crate) fn door_take_agent_event(&mut self, sid: u64, ev: moe_acp::Event, lang: moe_i18n::Lang) -> moe_host::connect::Applied {
        self.host.take_agent_event(sid, ev, lang)
    }

    pub(crate) fn door_turn_already_closed(&self, sid: u64) -> bool {
        self.host.turn_already_closed(sid)
    }

    pub(crate) fn door_take_user_stopped(&mut self, sid: u64) -> bool {
        self.host.take_user_stopped(sid)
    }

    pub(crate) fn door_is_idle_compacting(&self, sid: u64) -> bool {
        self.host.is_idle_compacting(sid)
    }

    pub(crate) fn door_end_turn_state(&mut self, sid: u64, cancelled: bool, failed: bool, was_idle_compact: bool) -> Option<u64> {
        self.host.end_turn_state(sid, cancelled, failed, was_idle_compact)
    }

    pub(crate) fn door_settle_idle_compaction(&mut self, sid: u64, error: Option<&str>) {
        self.host.settle_idle_compaction(sid, error);
    }

    pub(crate) fn door_push_turn_error(&mut self, sid: u64, msg: &str) {
        self.host.push_turn_error(sid, msg);
    }

    pub(crate) fn door_record_turn_end(&mut self, sid: u64, resp: &serde_json::Value, secs: u64) -> Option<(Option<String>, String, std::path::PathBuf)> {
        self.host.record_turn_end(sid, resp, secs)
    }

    pub(crate) fn door_after_turn(&mut self, sid: u64, stop: &str, asleep: bool) -> moe_host::send::AfterTurn {
        self.host.after_turn(sid, stop, asleep)
    }

    /// Some agent is asleep on a plan limit.
    pub(crate) fn door_any_asleep(&self) -> bool {
        !self.host.sleeps.is_empty()
    }
}

impl Moe {
    // ---- sessions: the read-model and the edit door, and what the session screens ask ----
    /// The read model of the sessions (card #460). #502 replaces what is behind it with the session mirror.
    pub(crate) fn door_sessions(&self) -> &dyn moe_proto::SessionsRead {
        &self.host
    }

    pub(crate) fn door_current_id(&self) -> Option<u64> {
        self.host.current
    }

    pub(crate) fn door_set_current(&mut self, id: Option<u64>) {
        self.host.current = id;
    }

    /// The session on screen as the Host's own type. Kept for the callers that still read `Session` fields; they move to
    /// `current()` (a read model) as they are touched.
    pub(crate) fn door_cur(&self) -> Option<&moe_host::session::Session> {
        self.host.current.and_then(|id| self.host.session(id))
    }

    pub(crate) fn door_edit(&mut self, sid: u64, edit: super::SessionEdit) -> Option<super::Edited> {
        self.host.edit(sid, edit)
    }

    pub(crate) fn door_save_all(&self) -> moe_host::store::QuitStats {
        self.host.save_all()
    }

    pub(crate) fn door_save(&self, sid: u64) {
        self.host.save(sid);
    }

    pub(crate) fn door_rename_session(&mut self, id: u64, title: &str) {
        self.host.rename_session(id, title);
    }

    pub(crate) fn door_fork_seed(&self, sid: u64, upto: Option<usize>) -> Option<moe_host::sessions::ForkSeed> {
        self.host.fork_seed(sid, upto)
    }

    pub(crate) fn door_plant_fork(&mut self, id: u64, seed: moe_host::sessions::ForkSeed) {
        self.host.plant_fork(id, seed);
    }

    pub(crate) fn door_rewind_session(&mut self, sid: u64, idx: usize) {
        self.host.rewind_session(sid, idx);
    }

    pub(crate) fn door_halt_session(&mut self, sid: u64) {
        self.host.halt_session(sid);
    }

    pub(crate) fn door_stop_all_agents(&self) {
        self.host.sessions.iter().for_each(moe_host::session::stop_agent);
    }

    /// What a side chat forks from: the main session's agent, folder, title and a markdown of its conversation.
    pub(crate) fn door_side_fork_source(&self, main: u64) -> Option<(moe_acp::AgentKind, std::path::PathBuf, String, String)> {
        let m = self.host.session(main)?;
        Some((m.agent, m.cwd.clone(), m.display_title().to_string(), moe_host::sessions::transcript_markdown(m)))
    }

    pub(crate) fn door_archive_sessions(&mut self, ids: &[u64]) {
        self.host.archive_sessions(ids);
    }

    pub(crate) fn door_delete_sessions(&mut self, ids: Vec<u64>) -> moe_host::sessions::Deleted {
        self.host.delete_sessions(ids)
    }

    pub(crate) fn door_move_session(&mut self, moved: u64, before: u64) -> bool {
        self.host.move_session(moved, before)
    }

    pub(crate) fn door_in_worktree(&self, cwd: &std::path::Path) -> bool {
        self.host.in_worktree(cwd)
    }

    pub(crate) fn door_insert_session(&mut self, agent: moe_acp::AgentKind, cwd: std::path::PathBuf, parent: Option<u64>, branch: Option<String>, level: moe_core::Level, mode: &str) -> u64 {
        self.host.insert_session(agent, cwd, parent, branch, level, mode)
    }

    /// Plugins hear that session `sid` took the focus.
    pub(crate) fn door_emit_focus(&mut self, sid: u64) {
        if let Some(s) = self.host.session(sid) {
            self.host.plugins.emit(moe_plugins::wit::Event::Focus(moe_host::plugin_glue::wit_session(s)));
        }
    }

    /// The notices held for coordinator `id` go with its /clear.
    pub(crate) fn door_forget_coord_notices(&mut self, id: u64) {
        self.host.coord_queue.remove(&id);
        self.host.coord_later.remove(&id);
    }
}

impl Moe {
    // ---- sleep (card #151) ----
    /// When the agent account of session `sid` wakes up, if it sleeps.
    pub(crate) fn door_sleep_until(&self, sid: u64) -> Option<i64> {
        self.host.session(sid).and_then(|s| self.host.sleep_until_of(s))
    }

    pub(crate) fn door_sleep_until_key(&self, key: &str) -> Option<i64> {
        self.host.sleeps.until(key)
    }

    pub(crate) fn door_sleeps_json(&self) -> String {
        self.host.sleeps.to_json()
    }

    pub(crate) fn door_restore_cuts(&mut self, keys: &[String]) {
        self.host.restore_cuts(keys);
    }

    /// The start of `key`'s sleep as this run first saw it (recorded now when it had none).
    pub(crate) fn door_sleep_first_seen(&mut self, key: &str, now: i64) -> i64 {
        *self.host.sleep_started.entry(key.to_string()).or_insert(now)
    }

    pub(crate) fn door_sleep_forget_start(&mut self, key: &str) {
        self.host.sleep_started.remove(key);
    }

    /// Sets `key`'s wake time; `start` also records the sleep's start when it had none.
    pub(crate) fn door_sleep_set(&mut self, key: &str, until: i64, start: bool) -> moe_core::sleep::SleepChange {
        let change = self.host.sleeps.set(key, until);
        if start {
            self.host.sleep_started.entry(key.to_string()).or_insert_with(super::sleep::now_secs);
        }
        change
    }

    pub(crate) fn door_sleep_clear(&mut self, key: &str) -> bool {
        self.host.sleeps.clear(key)
    }

    pub(crate) fn door_cut_sessions_asleep(&mut self, agent: moe_acp::AgentKind, profile: Option<&str>) -> (usize, std::collections::BTreeSet<std::path::PathBuf>) {
        self.host.cut_sessions_asleep(agent, profile)
    }

    /// What waking `key` does to each of its sessions, in order.
    pub(crate) fn door_wake_plan(&self, key: &str) -> Vec<(u64, moe_core::sleep::Wake)> {
        let roster: Vec<moe_core::sleep::Sleeper> = self
            .host
            .sessions
            .iter()
            .map(|s| moe_core::sleep::Sleeper { id: s.id, key: moe_core::sleep::key(s.agent.code(), s.profile_id.as_deref()), role: s.role.as_str(), queued: s.queued.len() + s.queue.len(), cut: s.sleep_cut && !s.running && !s.connecting, archived: s.archived })
            .collect();
        moe_core::sleep::wake_plan(&roster, key)
    }

    pub(crate) fn door_sleeps_due(&self, now: i64) -> Vec<String> {
        self.host.sleeps.due(now)
    }

    /// Marks a probe of `key` as running; false when one already is.
    pub(crate) fn door_sleep_probe_begin(&mut self, key: &str) -> bool {
        self.host.sleep_probing.insert(key.to_string())
    }

    pub(crate) fn door_sleep_probe_end(&mut self, key: &str) {
        self.host.sleep_probing.remove(key);
    }

    /// Checks the limits of `(agent, profile)` off the UI thread; the answer comes back as `SleepProbed`.
    pub(crate) fn door_probe_sleep(&mut self, key: String, expected_reset: i64, agent: moe_acp::AgentKind, profile: Option<String>) {
        let dir = profile.as_deref().and_then(|p| self.host.agent_profiles.iter().find(|x| x.id == p)).map(|p| p.config_dir.clone());
        self.host.probe_sleep(key, expected_reset, move || match (agent, dir) {
            (moe_acp::AgentKind::Claude, None) => moe_host::limits::fetch_claude_limits(),
            (moe_acp::AgentKind::Claude, Some(d)) => moe_host::limits::fetch_claude_limits_in(Some(&d)),
            (moe_acp::AgentKind::Codex, None) => moe_host::limits::fetch_codex_limits(),
            (moe_acp::AgentKind::Codex, Some(d)) => moe_host::limits::fetch_codex_limits_in(Some(&d)),
            (moe_acp::AgentKind::Agy, _) => moe_host::limits::fetch_agy_limits(),
        });
    }

    /// A probe answered: keeps its limits unless live ones are held, and says when the window blocking `(agent, profile)` resets.
    pub(crate) fn door_apply_probed_limits(&mut self, agent: moe_acp::AgentKind, profile: Option<String>, limits: Option<moe_host::limits::PlanLimits>, now: i64) -> Option<i64> {
        let own = (agent, profile);
        let live = self.host.profile_limits.get(&own).filter(|l| l.live_codex);
        let still = live.or(limits.as_ref()).and_then(|l| if agent == moe_acp::AgentKind::Codex { l.codex_blocking_reset(now) } else { l.blocking_reset(now) });
        if live.is_none() && let Some(l) = limits {
            self.host.profile_limits.insert(own, l);
        }
        still
    }
}

impl Moe {
    // ---- the screens' reads of cards, personas and plugins ----
    pub(crate) fn door_cards_by_id(&self) -> std::sync::Arc<std::collections::HashMap<i64, moe_db::Card>> {
        self.host.cards_by_id.clone()
    }

    pub(crate) fn door_card(&self, id: i64) -> Option<moe_db::Card> {
        self.host.cards_by_id.get(&id).cloned()
    }

    pub(crate) fn door_persona(&self, card: i64) -> Option<moe_host::orchestra::personas::PersonaView> {
        self.host.personas_by_card.get(&card).cloned()
    }

    /// The plugin that is loading now, for the splash.
    pub(crate) fn door_plugins_loading(&self) -> Option<String> {
        self.host.plugins.shared.lock().unwrap().loading.clone()
    }
}

// ---- orchestration (card #463, ADR 0061): integrate, consequences, council, leases, board ----
// Each call is one Command for the mailbox in #502: owned arguments, owned results, nothing borrowed from the Host.
impl Moe {
    // integrate (ADR 0041, 0043)
    pub(crate) fn door_integrated(&mut self, id: i64, project: &std::path::Path, r: Result<String, String>) -> moe_host::orchestra::integrate::IntegrateOutcome {
        self.host.integrated(id, project, r)
    }

    pub(crate) fn door_take_adr_commits(&mut self) -> Vec<(std::path::PathBuf, Option<i64>, moe_host::orchestra::AdrCommit)> {
        self.host.take_adr_commits()
    }

    pub(crate) fn door_integrated_cleanup(&mut self, id: i64, project: &std::path::Path) -> Option<moe_host::orchestra::integrate::Sweep> {
        self.host.integrated_cleanup(id, project)
    }

    /// Whether an integrate is running (the target sweep leaves integrate targets alone meanwhile, card #495).
    pub(crate) fn door_integrating(&self) -> bool {
        self.host.integrating.is_some()
    }

    // who is who
    pub(crate) fn door_coordinator(&self, project: &std::path::Path) -> Option<u64> {
        self.host.coordinator(project)
    }

    pub(crate) fn door_project_of(&self, sid: u64) -> Option<std::path::PathBuf> {
        self.host.project_of(sid)
    }

    // consequences (ADR 0030, 0052)
    pub(crate) fn door_consequences_begin(&mut self, card: &moe_db::Card, want_diff: bool, retry: bool, force: bool, revs: Option<&moe_host::orchestra::consequences::Revs>) -> Option<moe_host::orchestra::consequences::CheckStart> {
        self.host.consequences_begin(card, want_diff, retry, force, revs)
    }

    pub(crate) fn door_consequences_checked(&mut self, start: &moe_host::orchestra::consequences::CheckStart, want_diff: bool, resolved: Option<moe_host::orchestra::consequences::DiffRevision>, check: moe_host::orchestra::consequences::Check) -> moe_host::orchestra::consequences::CheckNext {
        self.host.consequences_checked(start, want_diff, resolved, check)
    }

    pub(crate) fn door_consequences_computed(&mut self, id: i64, spec_at_start: &str, outcome: moe_host::orchestra::consequences::Outcome) -> Option<(moe_db::Card, &'static str, String)> {
        self.host.consequences_computed(id, spec_at_start, outcome)
    }

    pub(crate) fn door_unreported_notice(&mut self, card: &moe_db::Card, kind: &'static str, why: &str) -> Option<String> {
        self.host.unreported_notice(card, kind, why)
    }

    pub(crate) fn door_consequences_gate_step(&mut self, card: &moe_db::Card, acknowledged: bool) -> moe_host::orchestra::consequences::GateStep {
        self.host.consequences_gate_step(card, acknowledged)
    }

    // council (ADR 0029, 0043 budget)
    pub(crate) fn door_council_admit(&mut self, project: &std::path::Path, card: Option<moe_db::Card>, subject: moe_host::orchestra::council::Subject, question: String) -> moe_host::orchestra::council::Admit {
        self.host.council_admit(project, card, subject, question)
    }

    pub(crate) fn door_council_finished(&mut self, job: moe_host::orchestra::council::Job, r: Result<moe_host::orchestra::council::Outcome, String>) -> moe_host::orchestra::council::Action {
        self.host.council_finished(job, r)
    }

    pub(crate) fn door_resume_plan(&self, card: &moe_db::Card) -> moe_host::orchestra::council::ResumePlan {
        self.host.resume_plan(card)
    }

    pub(crate) fn door_overturn_check(&self, id: i64) -> Result<(moe_db::CouncilDecision, String), moe_host::orchestra::council::OverturnRefusal> {
        self.host.overturn_check(id)
    }

    pub(crate) fn door_overturned(&mut self, d: &moe_db::CouncilDecision, id: i64) -> moe_host::orchestra::council::OverturnPlan {
        self.host.overturned(d, id)
    }

    /// The question the council would be asked for a worker's tool-permission prompt (`idx` of its transcript) and the
    /// worker's card; `None` when the prompt is not the council's to answer (not a worker, answered, a question, or a tool
    /// the guardrails keep for the user).
    pub(crate) fn door_permission_question(&self, sid: u64, idx: usize) -> Option<(String, Option<i64>)> {
        let s = self.host.sessions.iter().find(|s| s.id == sid).filter(|s| s.role == "worker")?;
        let Some(moe_core::Item::Permission(p)) = s.t.items.get(idx).filter(|it| matches!(it, moe_core::Item::Permission(p) if p.answer.is_none() && p.questions.is_empty())) else { return None };
        // Default-deny: Bash, network and MCP tools can publish or delete; the user answers those.
        if !p.tool.as_deref().is_some_and(moe_core::council::permission_eligible) {
            return None;
        }
        let question = format!("{} to run the tool {} on: {}", moe_host::orchestra::council::PERMISSION_QUESTION, p.tool.as_deref().unwrap_or(&p.title), p.command.as_deref().or(p.target.as_deref()).unwrap_or(&p.title));
        Some((question, s.card_id))
    }

    // leases (#314: the check-and-set stays in moe-host's lease_tick_job)
    pub(crate) fn door_auto_unarchive(&mut self, sid: u64) -> bool {
        self.host.auto_unarchive(sid)
    }

    pub(crate) fn door_idle_compactions_due(&self, idle_on: bool, now: std::time::SystemTime) -> moe_host::orchestra::leases::IdleDue {
        self.host.idle_compactions_due(idle_on, now)
    }

    pub(crate) fn door_halt_idle_agents(&mut self, idle_on: bool, now: std::time::SystemTime) {
        self.host.halt_idle_agents(idle_on, now);
    }

    pub(crate) fn door_lease_beats(&self, now: std::time::SystemTime) -> Vec<(i64, i64)> {
        self.host.lease_beats(now)
    }

    pub(crate) fn door_lease_tick_begin(&mut self) -> bool {
        self.host.lease_tick_begin()
    }

    pub(crate) fn door_lease_tick_end(&mut self) {
        self.host.lease_tick_end();
    }

    pub(crate) fn door_expired_leases(&self, expired: Vec<i64>) -> Vec<moe_host::orchestra::leases::Expired> {
        self.host.expired_leases(expired)
    }

    pub(crate) fn door_stop_finished_agents(&mut self, card_id: Option<i64>, auto: bool) -> bool {
        self.host.stop_finished_agents(card_id, auto)
    }

    pub(crate) fn door_worker_resumed(&mut self, sid: u64) -> Option<i64> {
        self.host.worker_resumed(sid)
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
        moe_host::orchestra::cards_json(cards, &self.host.sessions)
    }

    /// The folder of the chat session `id`, when it is a chat (the one a promotion makes the orchestrator).
    pub(crate) fn door_chat_cwd(&self, id: u64) -> Option<std::path::PathBuf> {
        self.host.sessions.iter().find(|s| s.id == id && s.role == "chat").map(|s| s.cwd.clone())
    }

    pub(crate) fn door_forget_coordinator(&mut self, cid: u64) {
        self.host.forget_coordinator(cid);
    }

    pub(crate) fn door_queue_notice(&mut self, cid: u64, text: String, urgent: bool) {
        self.host.queue_notice(cid, text, urgent);
    }

    pub(crate) fn door_hold_routine(&mut self, cid: u64, key: String, line: String) -> bool {
        self.host.hold_routine(cid, key, line)
    }

    pub(crate) fn door_routine_due(&mut self, cid: u64, delay: std::time::Duration) -> bool {
        self.host.routine_due(cid, delay)
    }

    pub(crate) fn door_take_notices(&mut self, cid: u64) -> Option<String> {
        self.host.take_notices(cid)
    }

    /// Asks for a board read: true when the caller starts one, false when one is in flight (it will run once more).
    pub(crate) fn door_board_refresh_request(&mut self) -> bool {
        if self.host.board_inflight {
            self.host.board_again = true;
            return false;
        }
        self.host.board_inflight = true;
        true
    }

    /// The count of in-place edits of the cards cache: a snapshot read before one is stale.
    pub(crate) fn door_card_edits(&self) -> u64 {
        self.host.card_edits
    }

    /// A snapshot read at `edits` landed: whether it still is current, and whether another read was asked meanwhile.
    pub(crate) fn door_board_snapshot_landed(&mut self, edits: u64) -> (bool, bool) {
        (edits == self.host.card_edits, std::mem::take(&mut self.host.board_again))
    }

    pub(crate) fn door_board_refresh_end(&mut self) {
        self.host.board_inflight = false;
    }

    /// The role and card of session `sid`.
    pub(crate) fn door_role_and_card(&self, sid: u64) -> Option<(String, Option<i64>)> {
        self.host.sessions.iter().find(|s| s.id == sid).map(|s| (s.role.clone(), s.card_id))
    }

    pub(crate) fn door_worker_turn(&self, sid: u64) -> Option<WorkerTurn> {
        let s = self.host.sessions.iter().find(|s| s.id == sid)?;
        Some(WorkerTurn { key: s.key.clone(), tokens: s.t.usage.tokens, last: s.t.last_agent_text().unwrap_or_default().to_string(), sleep_cut: s.sleep_cut, card_id: s.card_id })
    }
}

impl Moe {
    // ---- autopilot (ADR 0052) ----
    pub(crate) fn door_autopilot_landed(&mut self, id: i64, project: &std::path::Path) {
        self.host.autopilot_landed(id, project);
    }

    /// A deferred tick is wanted: true when the caller schedules it, false when one is queued already.
    pub(crate) fn door_autopilot_soon_begin(&mut self) -> bool {
        !std::mem::replace(&mut self.host.autopilot.queued, true)
    }

    pub(crate) fn door_autopilot_soon_end(&mut self) {
        self.host.autopilot.queued = false;
    }

    /// A tick starts: false when one runs already (it will run once more).
    pub(crate) fn door_autopilot_tick_begin(&mut self) -> bool {
        if std::mem::replace(&mut self.host.autopilot.ticking, true) {
            self.host.autopilot.rerun = true;
            return false;
        }
        true
    }

    /// The tick ended: whether it must run again.
    pub(crate) fn door_autopilot_tick_end(&mut self) -> bool {
        self.host.autopilot.ticking = false;
        std::mem::take(&mut self.host.autopilot.rerun)
    }

    pub(crate) fn door_probe_requests(&self, reads: &moe_host::orchestra::autopilot::TickReads) -> Vec<moe_host::orchestra::autopilot::ProbeRequest> {
        self.host.probe_requests(reads)
    }

    pub(crate) fn door_autopilot_probed(&mut self, snapshot: moe_host::orchestra::autopilot::Snapshot) -> (Vec<std::path::PathBuf>, Option<u64>) {
        self.host.autopilot_probed(snapshot)
    }

    pub(crate) fn door_autopilot_on(&self, project: &std::path::Path) -> bool {
        self.host.autopilot_on(project)
    }

    /// Whether the last snapshot probed `project` (the Host keeps the probe; the decisions below read it there).
    pub(crate) fn door_autopilot_probed_project(&self, project: &std::path::Path) -> bool {
        self.host.autopilot.probes.contains_key(project)
    }

    pub(crate) fn door_autopilot_integrate_step(&mut self, project: &std::path::Path, cards: &[moe_db::Card], reads: &moe_host::orchestra::autopilot::TickReads) -> Option<i64> {
        let probe = self.host.autopilot.probes.get(project).cloned()?;
        self.host.autopilot_integrate_step(project, &probe, cards, reads)
    }

    pub(crate) fn door_autopilot_skip(&mut self, project: &std::path::Path, why: &str) {
        self.host.autopilot_skip(project, why);
    }

    pub(crate) fn door_autopilot_spawn_gate(&mut self, project: &std::path::Path, cards: &[moe_db::Card], data_free: Option<u64>) -> moe_host::orchestra::autopilot::SpawnGate {
        match self.host.autopilot.probes.get(project).cloned() {
            Some(probe) => self.host.autopilot_spawn_gate(project, &probe, cards, data_free),
            None => moe_host::orchestra::autopilot::SpawnGate::Stop,
        }
    }

    pub(crate) fn door_autopilot_spawn_pass(&mut self, cards: &[moe_db::Card], reads: &moe_host::orchestra::autopilot::TickReads) -> moe_host::orchestra::autopilot::SpawnPass {
        self.host.autopilot_spawn_pass(cards, reads)
    }

    pub(crate) fn door_project_cards(&self, project: &std::path::Path) -> Vec<moe_db::Card> {
        self.host.project_cards(project)
    }

    pub(crate) fn door_take_batch_toast(&mut self) -> Option<Vec<(i64, String, bool)>> {
        self.host.take_batch_toast()
    }

    /// What the Host knows about being quiet (the window adds what it knows).
    pub(crate) fn door_quiet_base(&self, fresh_board: bool) -> moe_host::orchestra::autopilot::Quiet {
        self.host.quiet_base(fresh_board)
    }

    pub(crate) fn door_restart_step(&mut self, quiet: moe_host::orchestra::autopilot::Quiet) -> moe_host::orchestra::autopilot::RestartStep {
        self.host.restart_step(|| quiet)
    }

    pub(crate) fn door_bundle_finished(&mut self, n: usize, r: Result<(), String>) -> moe_host::orchestra::autopilot::BundleNext {
        self.host.bundle_finished(n, r)
    }

    pub(crate) fn door_autopilot_postpone(&mut self) {
        self.host.autopilot_postpone();
    }

    /// Whether a restart is scheduled (it may have been postponed or handled meanwhile).
    pub(crate) fn door_restart_pending(&self) -> bool {
        self.host.autopilot.restart_at.is_some()
    }

    pub(crate) fn door_restart_now(&mut self, quiet: moe_host::orchestra::autopilot::Quiet) -> moe_host::orchestra::autopilot::RestartNow {
        self.host.restart_now(|| quiet)
    }
}

impl Moe {
    // ---- cards, spawn and the board tools (ADR 0051) ----
    pub(crate) fn door_move_card_unfenced(&mut self, id: i64, lane: &str, note: Option<&str>) -> Result<(moe_db::Card, moe_db::Card), String> {
        self.host.move_card_unfenced(id, lane, note)
    }

    pub(crate) fn door_put_card_in_cache(&mut self, card: &moe_db::Card) {
        self.host.put_card_in_cache(card);
    }

    /// A card from the cache; the database only when the cache has not seen it yet.
    pub(crate) fn door_cached_card(&self, id: i64) -> Option<moe_db::Card> {
        self.host.cached_card(id)
    }

    pub(crate) fn door_plan_card_move(&mut self, before: &moe_db::Card, card: &moe_db::Card, note: Option<&str>) -> moe_host::orchestra::cards::MovePlan {
        self.host.plan_card_move(before, card, note)
    }

    pub(crate) fn door_halt_fenced_worker(&mut self, wid: u64) {
        self.host.halt_fenced_worker(wid);
    }

    /// Plugins with the "board" permission hear a move.
    pub(crate) fn door_plugins_card_moved(&self, card: &moe_db::Card, from: &str) {
        self.host.plugins.card_moved(card, from);
    }

    /// A live, unarchived reviewer session works on `card`.
    pub(crate) fn door_reviewer_live(&self, card: i64) -> bool {
        self.host.sessions.iter().any(|s| s.role == "reviewer" && s.card_id == Some(card) && !s.archived && s.client.is_some())
    }

    /// The idle workers whose card is still in building and may have lost its last `board_move` (restart resume).
    pub(crate) fn door_workers_to_nudge(&self) -> Vec<u64> {
        let cards = &self.host.cards_by_id;
        self.host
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
    }

    /// The workers that never got their first turn (no holder, no ACP session, no agent output), with their card.
    pub(crate) fn door_unbriefed_workers(&self) -> Vec<(u64, i64)> {
        self.host.sessions.iter().filter(|s| s.role == "worker" && s.acp_id.is_none() && s.queued.is_empty() && moe_host::orchestra::cards::needs_brief(s.archived, &s.t.items) && !moe_acp::hold::alive(&s.key)).filter_map(|s| Some((s.id, s.card_id?))).collect()
    }

    /// The session's role (`None` when there is no such session).
    pub(crate) fn door_session_role(&self, sid: u64) -> Option<String> {
        self.host.sessions.iter().find(|s| s.id == sid).map(|s| s.role.clone())
    }

    pub(crate) fn door_session_card(&self, sid: u64) -> Option<i64> {
        self.host.sessions.iter().find(|s| s.id == sid).and_then(|s| s.card_id)
    }

    pub(crate) fn door_session_agent(&self, sid: u64) -> Option<moe_acp::AgentKind> {
        self.host.sessions.iter().find(|s| s.id == sid).map(|s| s.agent)
    }

    pub(crate) fn door_session_key(&self, sid: u64) -> Option<String> {
        self.host.sessions.iter().find(|s| s.id == sid).map(|s| s.key.clone())
    }

    /// A worker whose worktree could not be made: Autopilot must not retry the card, and the session goes (store row too).
    pub(crate) fn door_undo_worker_spawn(&mut self, sid: u64, card: i64) {
        self.host.autopilot.spawn_failed.insert(card);
        if let Some(s) = self.host.sessions.iter().find(|s| s.id == sid) {
            moe_host::store::delete(&s.key);
        }
        self.host.sessions.retain(|s| s.id != sid);
    }

    pub(crate) fn door_request_integrate(&mut self, id: i64, project: &std::path::Path) -> Result<moe_host::orchestra::integrate::IntegrateJob, moe_host::orchestra::integrate::IntegrateRefusal> {
        self.host.request_integrate(id, project)
    }

    pub(crate) fn door_projects(&self) -> Vec<std::path::PathBuf> {
        self.host.projects.clone()
    }

    pub(crate) fn door_cards_view(&self, cards: &[moe_db::Card], query: &moe_host::orchestra::BoardQuery) -> serde_json::Value {
        moe_host::orchestra::cards_view(cards, &self.host.sessions, query)
    }

    pub(crate) fn door_recent_head(&self, project: &std::path::Path) -> Option<String> {
        self.host.autopilot.recent_head(project)
    }

    pub(crate) fn door_recent_data_free(&self) -> Option<u64> {
        self.host.autopilot.recent_data_free()
    }

    /// The card an integrate is merging now, if any.
    pub(crate) fn door_integrating_card(&self) -> Option<i64> {
        self.host.integrating
    }

    /// An ADR written while an integrate holds the checkout: committed right after it (ADR 0041).
    pub(crate) fn door_defer_adr_commit(&mut self, project: std::path::PathBuf, card: Option<i64>, commit: moe_host::orchestra::AdrCommit) {
        self.host.adr_deferred.push((project, card, commit));
    }

    pub(crate) fn door_spawn_refusal(&self, project: &std::path::Path, card: &moe_db::Card, free: Option<u64>) -> Result<(), String> {
        self.host.spawn_refusal(project, card, free)
    }
}

impl Moe {
    // ---- GitHub check monitors (card #464) ----
    pub(crate) fn door_watch_session_key(&self, sid: u64) -> Result<String, String> {
        self.host.watch_session_key(sid)
    }

    pub(crate) fn door_watches_of(&self, session: &str) -> Vec<moe_host::checks::Watch> {
        self.host.watches_of(session)
    }

    pub(crate) fn door_watch_stop(&mut self, session: &str, id: &str) -> Result<(), String> {
        self.host.watch_stop(session, id)
    }

    pub(crate) fn door_watch_start(&mut self, session: &str, repo: &str, pr: u64, on_finish: &str) -> Result<moe_host::check_watches::WatchStart, String> {
        self.host.watch_start(session, repo, pr, on_finish)
    }

    pub(crate) fn door_start_check_timer(&self) {
        self.host.start_check_timer();
    }

    /// Probes the watches still waiting, on the host runtime.
    pub(crate) fn door_probe_pending_checks(&self) {
        self.host.probe_checks(self.host.watches_pending());
    }

    pub(crate) fn door_apply_check_results(&mut self, results: Vec<(String, Result<Option<String>, String>)>) -> Result<(), String> {
        self.host.apply_check_results(results)
    }

    pub(crate) fn door_watches_all(&self) -> Vec<moe_host::checks::Watch> {
        self.host.watches_all()
    }

    pub(crate) fn door_watch_session(&self, key: &str, marker: &str) -> Option<moe_host::check_watches::WatchSession> {
        self.host.watch_session(key, marker)
    }

    pub(crate) fn door_watches_save(&self) -> Result<(), String> {
        self.host.watches_save()
    }

    pub(crate) fn door_watches_remove(&mut self, ids: &[String]) -> Result<(), String> {
        self.host.watches_remove(ids)
    }
}

impl Moe {
    // ---- what the sidebar and the task manager read of the cards cache (card #464) ----
    pub(crate) fn door_card_brief(&self, id: i64) -> Option<super::cache::CardBrief> {
        let c = self.host.cards_by_id.get(&id)?;
        Some(super::cache::CardBrief { project: std::path::PathBuf::from(&c.project), branch: c.branch.clone().unwrap_or_default(), done: c.lane == "done" })
    }

    pub(crate) fn door_card_title(&self, id: i64) -> Option<String> {
        self.host.cards_by_id.get(&id).map(|c| c.title.clone())
    }

    /// (lane, sent back, in review, being integrated)
    pub(crate) fn door_card_badge_state(&self, id: i64) -> Option<(String, bool, bool, bool)> {
        let c = self.host.cards_by_id.get(&id)?;
        let (back, reviewing) = self.host.card_flags.get(&id).copied().unwrap_or_default();
        Some((c.lane.clone(), back, reviewing, self.host.integrating == Some(id)))
    }

    pub(crate) fn door_persona_name(&self, card: i64) -> Option<String> {
        self.host.personas_by_card.get(&card).map(|p| p.name.clone())
    }

    pub(crate) fn door_worktrees_of(&self, project: &std::path::Path) -> Vec<moe_host::projects::Worktree> {
        self.host.worktrees.get(project).cloned().unwrap_or_default()
    }

    pub(crate) fn door_keep_awake_hold(&self) -> Option<usize> {
        self.host.keep_awake.is_some().then_some(self.host.keep_awake_count)
    }
}

impl Moe {
    // ---- caches, frames and the settings refresh (card #464) ----
    #[cfg(test)]
    pub(crate) fn door_set_projects(&mut self, projects: Vec<std::path::PathBuf>) {
        self.host.projects = projects;
    }

    /// One repaint after `d` (the 60 fps coalescing of streaming updates).
    pub(crate) fn door_frame_after(&mut self, d: std::time::Duration) {
        self.host.frame_after(d);
    }

    /// The 1 s tick: a wake whose closing result never came and has been silent for 10 minutes ends. True while any session still works.
    pub(crate) fn door_tick_sessions(&mut self) -> bool {
        let mut more = false;
        for s in &mut self.host.sessions {
            if s.t.awake.is_some() && s.last_activity.elapsed().is_ok_and(|d| d > std::time::Duration::from_secs(600)) {
                tracing::warn!(sid = s.id, "agent awake with no output for 10 min; treating its work as ended");
                s.t.awake = None;
            }
            more |= s.working();
        }
        more
    }

    /// The cached board prefs of `project`, while they are of this board `version` and younger than 3 s.
    pub(crate) fn door_board_prefs_cached(&self, project: &std::path::Path, version: u64) -> Option<moe_host::host::BoardPrefs> {
        let cache = self.host.board_prefs.borrow();
        let (v, t, p) = cache.get(project)?;
        (*v == version && t.elapsed() < std::time::Duration::from_secs(3)).then(|| p.clone())
    }

    pub(crate) fn door_board_prefs_store(&self, project: &std::path::Path, version: u64, p: moe_host::host::BoardPrefs) {
        self.host.board_prefs.borrow_mut().insert(project.to_path_buf(), (version, std::time::Instant::now(), p));
    }

    /// Starts a settings refresh unless one is in flight; true when the read was started.
    pub(crate) fn door_refresh_settings(&mut self) -> bool {
        if self.host.settings_inflight {
            return false;
        }
        self.host.settings_inflight = true;
        self.host.settings_refreshed = std::time::Instant::now();
        self.host.load_settings_bg(moe_host::store::settings_generation());
        true
    }

    /// The settings cache is older than its TTL.
    pub(crate) fn door_settings_stale(&self) -> bool {
        self.host.settings_refreshed.elapsed() >= moe_host::store::SETTING_TTL
    }

    pub(crate) fn door_cards_sorted(&self) -> std::sync::Arc<Vec<moe_db::Card>> {
        self.host.cards_sorted.clone()
    }
}

impl Moe {
    // ---- plugins, limits and the board snapshot (ADR 0014/0015, card #464) ----
    /// The plugin host's shared UI state (bands, panels, views, load state): an owned handle, locked by the caller.
    pub(crate) fn door_plugin_shared(&self) -> std::sync::Arc<std::sync::Mutex<moe_plugins::Shared>> {
        self.host.plugins.shared.clone()
    }

    pub(crate) fn door_busy_plugins(&self) -> std::collections::HashSet<String> {
        self.host.plugins.busy_plugins()
    }

    pub(crate) fn door_plugin_is_busy(&self, plugin: &str) -> bool {
        self.host.plugins.is_busy(plugin)
    }

    pub(crate) fn door_take_plugin_notes(&self) -> Vec<moe_plugins::NoteOp> {
        self.host.plugins.take_notes()
    }

    pub(crate) fn door_plugin_tick(&mut self) -> moe_host::plugin_glue::PluginTick {
        self.host.plugin_tick()
    }

    pub(crate) fn door_plugin_send_ok(&self, session: u64) -> bool {
        self.host.plugin_send_ok(session)
    }

    pub(crate) fn door_limits_due(&self) -> bool {
        self.host.limits_fetched.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(180))
    }

    pub(crate) fn door_limits_begin(&mut self) -> Option<Vec<moe_host::accounts::AgentProfile>> {
        self.host.limits_begin()
    }

    pub(crate) fn door_apply_limits(&mut self, fetched: moe_host::board::LimitsFetch, now: i64) -> moe_host::board::LimitsApplied {
        self.host.apply_limits(fetched, now)
    }

    pub(crate) fn door_apply_board_snapshot(&mut self, snap: moe_host::board::BoardSnapshot, watched: bool) -> moe_host::board::Applied {
        self.host.apply_board_snapshot(snap, watched)
    }

    pub(crate) fn door_card_target(&self, id: i64) -> moe_host::plugin_glue::CardTarget {
        self.host.card_target(id)
    }

    pub(crate) fn door_plugin_action(&self, plugin: &str, action: String) {
        self.host.plugin_action(plugin, action);
    }

    pub(crate) fn door_set_plugin_enabled(&mut self, name: &str, on: bool, lang: &str) {
        self.host.set_plugin_enabled(name, on, lang);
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
    pub(crate) fn door_host_settings(&self) -> HostSettings {
        HostSettings {
            projects: self.host.projects.clone(),
            plugins: self.host.plugin_overrides.clone(),
            plugin_approved: self.host.plugin_approved.clone(),
            names: self.host.project_names.clone(),
            icons: self.host.custom_icons.clone(),
            limit_mode: self.host.limit_mode,
            auto_continue: self.host.auto_continue,
            keep_awake: self.host.keep_awake_mode,
        }
    }

    pub(crate) fn door_set_keep_awake_mode(&mut self, mode: moe_host::keep_awake::KeepAwakeMode) {
        self.host.keep_awake_mode = mode;
    }

    pub(crate) fn door_keep_awake_tick(&mut self) {
        self.host.keep_awake_tick();
    }

    pub(crate) fn door_set_perm_mode(&mut self, mode: &str) {
        self.host.set_perm_mode(mode);
    }

    /// `Some(save)` when the pick went to the open session (`save` is the session to persist), `None` when it is for the next new one.
    #[allow(clippy::option_option)] // mirrors `Host::set_choice`: None = for the next new session, Some(None) = open session, nothing to save
    pub(crate) fn door_set_choice(&mut self, model: Option<String>, effort: Option<String>) -> Option<Option<u64>> {
        self.host.set_choice(&model, &effort)
    }

    pub(crate) fn door_plugins_set_lang(&self, lang: &str) {
        self.host.plugins.set_lang(lang);
    }

    pub(crate) fn door_set_level(&mut self, level: moe_core::Level) {
        self.host.set_level(level);
    }

    pub(crate) fn door_set_agent_unstarted(&mut self, agent: moe_acp::AgentKind, models: Vec<moe_host::session::ModelOpt>) -> Option<u64> {
        self.host.set_agent_unstarted(agent, models)
    }

    pub(crate) fn door_set_auto_continue(&mut self, on: bool) {
        self.host.auto_continue = on;
    }

    pub(crate) fn door_auto_continue(&self) -> bool {
        self.host.auto_continue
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
    pub(crate) fn door_mirror_facts(&self) -> MirrorFacts {
        MirrorFacts {
            projects: self.host.projects.clone(),
            perm_rules: self.host.perm_rules.clone(),
            profiles: self.host.agent_profiles.clone(),
            keep_awake_mode: self.host.keep_awake_mode,
            limit_mode: self.host.limit_mode,
        }
    }

    pub(crate) fn door_plugin_manifests(&self) -> Vec<moe_plugins::Manifest> {
        self.host.plugins.plugins()
    }

    pub(crate) fn door_take_lid_warning(&mut self) -> bool {
        self.host.take_lid_warning()
    }

    pub(crate) fn door_set_limit_mode(&mut self, mode: moe_core::sleep::LimitMode) {
        self.host.limit_mode = mode;
    }

    pub(crate) fn door_add_project(&mut self, p: std::path::PathBuf) -> bool {
        self.host.add_project(p)
    }

    pub(crate) fn door_icon_begin(&mut self, project: &std::path::Path) -> bool {
        self.host.icon_begin(project)
    }

    pub(crate) fn door_icon_found(&mut self, project: std::path::PathBuf, found: Option<std::path::PathBuf>) {
        self.host.icon_found(project, found);
    }

    pub(crate) fn door_worktrees_found(&mut self, project: std::path::PathBuf, found: Vec<moe_host::projects::Worktree>) {
        self.host.worktrees_found(project, found);
    }

    pub(crate) fn door_project_name(&self, project: &std::path::Path) -> String {
        self.host.project_name(project)
    }

    pub(crate) fn door_project_icon_file(&self, project: &std::path::Path) -> Option<std::path::PathBuf> {
        self.host.project_icon_file(project)
    }

    pub(crate) fn door_rename_project(&mut self, project: &std::path::Path, name: &str) {
        self.host.rename_project(project, name);
    }

    pub(crate) fn door_set_project_icon(&mut self, project: &std::path::Path, icon: Option<std::path::PathBuf>) {
        self.host.set_project_icon(project, icon);
    }

    pub(crate) fn door_remove_project(&mut self, project: &std::path::Path) {
        self.host.remove_project(project);
    }

    pub(crate) fn door_plan_new_project(&self, picked: std::path::PathBuf) -> (std::path::PathBuf, moe_host::projects::NewProjectAction) {
        self.host.plan_new_project(picked)
    }
}

impl Moe {
    // ---- permission rules, MCP and the host's change channel (card #464) ----
    pub(crate) fn door_apply_rule_answer(&mut self, sid: u64, idx: usize, verdict: moe_core::permrules::Verdict, project: &str, lang: moe_i18n::Lang) -> bool {
        self.host.apply_rule_answer(sid, idx, verdict, project, &moe_i18n::I18n::new(lang))
    }

    pub(crate) fn door_set_perm_rules(&mut self, rules: Vec<moe_core::permrules::PermRule>) {
        self.host.set_perm_rules(rules);
    }

    pub(crate) fn door_resolve_session(&self, v: &str, caller: Option<u64>) -> Result<u64, String> {
        self.host.resolve_session(v, caller)
    }

    pub(crate) fn door_list_sessions_data(&self, caller: Option<u64>, a: moe_host::mcp_rules::ListArgs<'_>) -> Result<(Option<String>, Vec<moe_proto::SessionInfo>), String> {
        self.host.list_sessions_data(caller, &a)
    }

    pub(crate) fn door_session_data(&self, id: u64) -> Result<moe_proto::SessionInfo, String> {
        self.host.session_data(id)
    }

    pub(crate) fn door_authenticate_call(&self, tool: &str, from: Option<&str>, token: Option<&str>) -> moe_host::mcp_rules::Caller {
        self.host.authenticate_call(tool, from, token)
    }

    pub(crate) fn door_may_dismiss(&self, from: Option<u64>, id: u64) -> Result<(), String> {
        self.host.may_dismiss(from, id)
    }

    pub(crate) fn door_publish_artifact(&mut self, from: Option<u64>, a: serde_json::Value) -> Result<String, String> {
        self.host.publish_artifact(from, &a)
    }

    pub(crate) fn door_transcript_tool(&mut self, tool: &str, from: Option<u64>, a: serde_json::Value) -> Result<String, String> {
        self.host.transcript_tool(tool, from, &a)
    }

    pub(crate) fn door_subscribe_changes(&self) -> futures::channel::mpsc::UnboundedReceiver<moe_host::host::Change> {
        self.host.changes.subscribe()
    }

    pub(crate) fn door_take_done(&mut self) -> moe_host::work::Done {
        self.host.take_done()
    }

    pub(crate) fn door_settings_landed(&mut self) {
        self.host.settings_inflight = false;
    }
}

impl Moe {
    // ---- the background-tasks panel and keep-awake across a restart (card #464) ----
    /// The children of `sid` (id, title, status, working) and its own background tasks.
    pub(crate) fn door_tasks_panel(&self, sid: u64) -> (Vec<(u64, String, &'static str, bool)>, Vec<moe_core::BgTask>) {
        let kids = self
            .host
            .sessions
            .iter()
            .filter(|s| s.parent == Some(sid) && !s.archived && s.role != "side")
            .map(|s| (s.id, s.display_title().to_string(), s.status(), s.working()))
            .collect();
        let tasks = self.host.sessions.iter().find(|s| s.id == sid).map_or_default(|s| s.t.tasks.clone());
        (kids, tasks)
    }

    /// Holds the keep-awake bridge across the gap of a restart (ADR 0054); true when one is held.
    pub(crate) fn door_keep_awake_bridge(&self) -> bool {
        self.host.keep_awake_bridge()
    }
}

impl Moe {
    // ---- startup, accounts, search snapshots and models (card #464) ----
    /// Loads the sessions of earlier launches (newest first, in the user's drag order) into the Host.
    pub(crate) fn door_restore_saved_sessions(&mut self) {
        let mut n = self.host.next_id;
        let saved = moe_host::store::load_rows(|| {
            n += 1;
            n - 1
        });
        self.host.next_id = n;
        self.host.sessions = saved;
    }

    /// Notes a keystroke for the autopilot's quiet window.
    pub(crate) fn door_note_input(&mut self) {
        self.host.autopilot.last_input = Some(std::time::Instant::now());
    }

    /// Sessions still on the placeholder model list get the discovered one.
    pub(crate) fn door_fill_placeholder_models(&mut self, agent: moe_acp::AgentKind, models: Vec<moe_host::session::ModelOpt>) {
        for s in &mut self.host.sessions {
            if s.agent == agent && moe_host::session::is_placeholder_models(&s.models) {
                s.models.clone_from(&models);
            }
        }
    }

    /// The model list of the first session of `agent` that has a real one.
    pub(crate) fn door_session_models(&self, agent: moe_acp::AgentKind) -> Option<Vec<moe_host::session::ModelOpt>> {
        self.host.sessions.iter().find(|s| s.agent == agent && !moe_host::session::is_placeholder_models(&s.models)).map(|s| s.models.clone())
    }

    pub(crate) fn door_council_decisions(&self, project: &str) -> Vec<moe_db::CouncilDecision> {
        self.host.council_cache.get(project).cloned().unwrap_or_default()
    }

    pub(crate) fn door_profile_env(&self, agent: moe_acp::AgentKind, profile_id: &str) -> Vec<(String, String)> {
        self.host.agent_profiles.iter().find(|p| p.id == profile_id && p.agent_kind() == Some(agent)).and_then(moe_host::accounts::AgentProfile::env_pair).into_iter().collect()
    }

    pub(crate) fn door_profile_label(&self, agent: moe_acp::AgentKind, profile_id: &str) -> Option<String> {
        self.host.agent_profiles.iter().find(|p| p.id == profile_id && p.agent_kind() == Some(agent)).map(|p| p.label.clone())
    }

    pub(crate) fn door_limits_for(&self, agent: moe_acp::AgentKind, profile_id: Option<&str>) -> Option<moe_host::limits::PlanLimits> {
        self.host.limits_for(agent, profile_id).cloned()
    }

    /// Makes a new account profile and launches its CLI login; None when none can be made.
    pub(crate) fn door_add_agent_profile(&mut self, agent: moe_acp::AgentKind) -> bool {
        let Some(profile) = moe_host::accounts::create_profile(agent, &self.host.agent_profiles, None) else { return false };
        if let Err(e) = moe_host::accounts::launch_profile_login(&profile) {
            tracing::warn!(profile = %profile.id, error = %e, "could not launch profile login");
        }
        self.host.agent_profiles.push(profile);
        moe_host::accounts::save_profiles(&self.host.agent_profiles);
        self.host.limits_fetched = None;
        true
    }

    pub(crate) fn door_remove_agent_profile(&mut self, id: &str) {
        self.host.agent_profiles.retain(|p| p.id != id);
        moe_host::accounts::save_profiles(&self.host.agent_profiles);
        self.host.profile_limits.retain(|(_, pid), _| pid.as_deref() != Some(id));
    }

    /// Brings the search snapshots up to date with the sessions (all, or only the archived ones); the vec goes in and comes back.
    pub(crate) fn door_refresh_search_snapshots(&self, mut snaps: Vec<crate::search::SnapSession>, archived_only: bool) -> Vec<crate::search::SnapSession> {
        crate::search::refresh_snapshots(&mut snaps, self.host.sessions.iter().filter(|s| !archived_only || s.archived));
        snaps
    }
}
