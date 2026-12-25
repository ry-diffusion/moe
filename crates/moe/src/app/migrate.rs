//! Agent migration across models and engines (ADR 0017, card #76).

use std::path::Path;

use gpui::Context;
use moe_acp::AgentKind;
use moe_core::migrate::BatchScope;

use super::Moe;
use crate::toast::APP;


impl Moe {
    /// Migrates a single session to `(target_agent, target_model)` on the default profile.
    pub fn migrate_session(&mut self, sid: u64, target_agent: AgentKind, target_model: Option<String>, cx: &mut Context<Self>) {
        self.migrate_session_to_profile(sid, target_agent, None, target_model, cx);
    }

    /// Migrates a single session to `(target_agent, target_profile, target_model)` in place,
    /// preserving its transcript, worktree, branch, card lease, plan, and queued messages.
    pub fn migrate_session_to_profile(
        &mut self,
        sid: u64,
        target_agent: AgentKind,
        target_profile: Option<String>,
        target_model: Option<String>,
        cx: &mut Context<Self>,
    ) {
        // Posted (card #514): the Host decides and swaps; the shell hears by `Done` and sends the handoff.
        self.door_migrate(sid, target_agent, target_profile, target_model);
        cx.notify();
    }

    /// Migrates all sessions matching `scope` to `(target_agent, target_model)`. Posted: the Host picks the sessions and the choice for new
    /// workers (card #1125).
    pub fn migrate_batch(&mut self, scope: BatchScope, target_agent: AgentKind, target_model: Option<String>, cx: &mut Context<Self>) {
        self.door_migrate_batch(scope, target_agent, target_model);
        cx.notify();
    }

    /// Preset: orchestrator on `(agent, orch_model)`, active workers (and future ones) on `(agent, worker_model)`.
    pub fn migrate_preset(&mut self, project: String, agent: AgentKind, orch_model: Option<String>, worker_model: Option<String>, cx: &mut Context<Self>) {
        // The batch only saves the orchestrator pick when it migrates one; an off or already-moved orchestrator must follow too.
        let p = Path::new(&project);
        moe_host::orchestra::set_project_pick(p, "orch_agent", Some(agent.code()));
        moe_host::orchestra::set_project_pick(p, "orch_model", orch_model.as_deref());
        self.migrate_batch(BatchScope::OrchestratorOnly { project: project.clone() }, agent, orch_model, cx);
        // Reviewers follow the same engine and model as workers.
        moe_host::orchestra::set_project_pick(p, "reviewer_agent", Some(agent.code()));
        moe_host::orchestra::set_project_pick(p, "reviewer_model", worker_model.as_deref());
        self.migrate_batch(BatchScope::ActiveWorkers { project }, agent, worker_model, cx);
    }

    /// Suggests migrating non-archived sessions of `(from_agent, from_profile)` when a quota
    /// limit is hit. Prefers another signed-in profile of the same engine with available quota
    /// before falling back to an alternate installed engine (ADR 0018).
    pub fn suggest_quota_migration_from(&mut self, from_agent: AgentKind, from_profile: Option<&str>, cx: &mut Context<Self>) {
        if let Some((id, n)) = moe_app::notices::quota(&self.snap, &self.i18n, from_agent, from_profile) {
            self.notify(&id, n);
            cx.notify();
        }
    }

    /// Handles clicks on buttons inside Moe's own app toasts (`plugin == APP`).
    pub(crate) fn app_toast_action(&mut self, toast_id: &str, action: &str, cx: &mut Context<Self>) {
        self.toasts.dismiss(APP, toast_id);
        moe_app::notices::act(&self.host_handle(), &self.snap, action);
        cx.notify();
    }
}
