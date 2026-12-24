//! Agent migration across models and engines (ADR 0017, card #76).

use std::path::Path;

use gpui::Context;
use moe_acp::AgentKind;
use moe_core::migrate::BatchScope;
use moe_core::notice::{Button, Color, Notification, Progress};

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
        // In "Sleep and resume" mode a limit puts the agent to sleep instead of raising this toast.
        if self.door_limit_mode() != moe_core::sleep::LimitMode::Migrate {
            return;
        }
        let count = self
            .sessions()
            .all()
            .filter(|s| !s.archived() && !moe_core::is_side(s.role()) && Self::agent_of(*s) == from_agent && s.profile_id() == from_profile)
            .count();
        if count == 0 {
            return;
        }

        // 1. Prefer another signed-in profile of the same engine that is not near its limit.
        let mut alt_same_engine: Option<(Option<String>, String)> = None;
        if from_profile.is_some()
            && moe_host::accounts::agent_account_in(from_agent, None).is_some()
            && self.limits_for(from_agent, None).is_none_or(|l| !l.near_limit())
        {
            alt_same_engine = Some((None, format!("{} ({})", from_agent.name(), self.i18n.t("set-account-default"))));
        }
        if alt_same_engine.is_none() {
            for prof in &self.door_agent_profiles() {
                if prof.agent_kind() != Some(from_agent) || from_profile == Some(prof.id.as_str()) {
                    continue;
                }
                if moe_host::accounts::agent_account_in(from_agent, Some(&prof.config_dir)).is_some()
                    && self.limits_for(from_agent, Some(&prof.id)).is_none_or(|l| !l.near_limit())
                {
                    alt_same_engine = Some((Some(prof.id.clone()), format!("{} · {}", from_agent.name(), prof.label)));
                    break;
                }
            }
        }

        if let Some((to_profile, to_name)) = alt_same_engine {
            let from_name = match self.profile_label(from_agent, from_profile) {
                Some(lbl) => format!("{} · {lbl}", from_agent.name()),
                None => from_agent.name().to_string(),
            };
            let title = self.i18n.ta("migrate-quota-title", &[("agent", from_name.into())]);
            let body = self.i18n.ta("migrate-quota-body", &[("n", (count as i64).into()), ("to", to_name.clone().into())]);
            let btn = self.i18n.ta("migrate-quota-btn", &[("to", to_name.into())]);
            let fp = from_profile.unwrap_or("_");
            let tp = to_profile.as_deref().unwrap_or("_");
            let action = format!("migrate-profile:{}:{fp}:{tp}", from_agent.code());
            self.notify(
                &format!("quota-{}-{fp}", from_agent.code()),
                Notification {
                    title,
                    body: Some(body),
                    color: Color::Amber,
                    progress: Progress::None,
                    sticky: true,
                    buttons: vec![Button { label: btn, action }],
                },
            );
            cx.notify();
            return;
        }

        // 2. Fallback: pick the first installed alternate engine (Codex preferred when leaving Claude).
        let target = match from_agent {
            AgentKind::Claude => [AgentKind::Codex, AgentKind::Agy],
            AgentKind::Codex => [AgentKind::Claude, AgentKind::Agy],
            AgentKind::Agy => [AgentKind::Codex, AgentKind::Claude],
        }
        .into_iter()
        .find(|a| {
            let bin = match a {
                AgentKind::Claude => "claude",
                AgentKind::Codex => "codex",
                AgentKind::Agy => "agy",
            };
            moe_acp::which(bin).is_some()
        });
        let Some(target) = target else { return };

        let title = self.i18n.ta("migrate-quota-title", &[("agent", from_agent.name().into())]);
        let body = self.i18n.ta("migrate-quota-body", &[("n", (count as i64).into()), ("to", target.name().into())]);
        let btn = self.i18n.ta("migrate-quota-btn", &[("to", target.name().into())]);
        let action = format!("migrate:{}:{}", from_agent.code(), target.code());
        self.notify(
            &format!("quota-{}", from_agent.code()),
            Notification {
                title,
                body: Some(body),
                color: Color::Amber,
                progress: Progress::None,
                sticky: true,
                buttons: vec![Button { label: btn, action }],
            },
        );
        cx.notify();
    }

    /// Handles clicks on buttons inside Moe's own app toasts (`plugin == APP`).
    pub(crate) fn app_toast_action(&mut self, toast_id: &str, action: &str, cx: &mut Context<Self>) {
        self.toasts.dismiss(APP, toast_id);
        if action == "autopilot-postpone" {
            self.autopilot_postpone(cx);
        } else if let Some(rest) = action.strip_prefix("migrate-profile:") {
            let parts: Vec<&str> = rest.split(':').collect();
            if parts.len() == 3
                && let Some(agent) = AgentKind::from_code(parts[0])
            {
                let from_p = (parts[1] != "_").then(|| parts[1].to_string());
                let to_p = (parts[2] != "_").then(|| parts[2].to_string());
                let ids: Vec<(u64, Option<String>)> = self
                    .sessions()
                    .all()
                    .filter(|s| !s.archived() && !moe_core::is_side(s.role()) && Self::agent_of(*s) == agent && s.profile_id() == from_p.as_deref())
                    .map(|s| (s.id(), s.model().map(str::to_string)))
                    .collect();
                for (id, model) in ids {
                    self.migrate_session_to_profile(id, agent, to_p.clone(), model, cx);
                }
            }
        } else if let Some(rest) = action.strip_prefix("migrate:")
            && let Some((from_code, to_code)) = rest.split_once(':')
            && let Some(target) = AgentKind::from_code(to_code)
        {
            let target_model = self.models_for(target).into_iter().next().map(|m| m.id);
            self.migrate_batch(BatchScope::EngineSessions { from_agent: from_code.to_string() }, target, target_model, cx);
        }
        cx.notify();
    }
}
