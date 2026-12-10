//! Agent migration across models and engines (ADR 0017, card #76).

use std::path::Path;

use gpui::Context;
use moe_acp::AgentKind;
use moe_core::migrate::{BatchScope, CardContext, ContinuationContext, SessionCandidate, select_batch, should_continue_after_migration};
use moe_plugins::wit_ui::{Button, Color, Notification, Progress};

use super::Moe;
use moe_host::store;
use crate::toast::APP;

use moe_host::migrate::{CrossMigration, engine_label, git_state_summary};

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
        let target_models = self.models_for(target_agent);
        let Some(moe_host::migrate::Before { agent: old_agent, profile: old_profile, model: old_model, models: old_models, running: was_running, connecting: was_connecting, sleep_cut: was_sleep_cut, failed: last_failed, has_parent, cwd, card_id, role }) = self.host.migration_before(sid) else { return };
        let was_active = was_running || was_connecting;

        let same_engine = old_agent == target_agent;
        let same_profile = old_profile == target_profile;
        let same_model = target_model.as_deref().is_none_or(|m| old_model.as_deref() == Some(m));
        if same_engine && same_profile && same_model {
            return;
        }

        let old_prof_lbl = self.profile_label(old_agent, old_profile.as_deref());
        let new_prof_lbl = self.profile_label(target_agent, target_profile.as_deref());
        let from_label = engine_label(old_agent, old_prof_lbl.as_deref(), old_model.as_deref(), &old_models);
        let to_label = engine_label(target_agent, new_prof_lbl.as_deref(), target_model.as_deref(), &target_models);

        // If this is a project's orchestrator, keep its saved preference in sync.
        if role == "coordinator" {
            moe_host::orchestra::set_project_pick(&cwd, "orch_agent", Some(target_agent.code()));
            moe_host::orchestra::set_project_pick(&cwd, "orch_model", target_model.as_deref());
        }

        // Same engine AND same profile, and engine supports live model switch: update model immediately.
        if same_engine && same_profile && matches!(old_agent, AgentKind::Claude | AgentKind::Codex) {
            self.host.switch_model_in_place(sid, target_model, &from_label, &to_label, was_running);
            if was_running {
                self.cancel_turn(sid, cx);
            }
            tracing::info!(sid, %from_label, %to_label, was_running, "session switched model in place");
            self.save(sid);
            self.board_changed(cx);
            cx.notify();
            return;
        }

        // Cross-engine or cross-account profile: cancel the outgoing turn and kill the old holder
        // immediately so the replacement engine starts right away without concurrent writers.
        if was_running
            && let Some(s) = self.host.sessions.iter().find(|s| s.id == sid)
            && let (Some(c), Some(a)) = (&s.client, &s.acp_id)
        {
            c.cancel(a);
        }
        let card = card_id.and_then(|cid| store::read("card", |db| db.card(cid)));
        let card_lane = card.as_ref().map(|c| c.lane.clone());
        let card_ctx = card.map(|c| CardContext { id: c.id, title: c.title, spec: c.spec, note: c.note, branch: c.branch });
        // `git status` runs in the background; the handoff is built and sent when it returns.
        let m = CrossMigration { sid, role, has_parent, was_active, was_sleep_cut, last_failed, from_label, to_label, target_agent, target_profile, target_models, target_model, card_lane, card_ctx, cwd: cwd.clone() };
        cx.spawn(async move |this, cx| {
            let git_summary = cx.background_executor().spawn(async move { git_state_summary(&cwd) }).await;
            this.update(cx, |this, cx| this.finish_migration(m, git_summary, cx)).ok();
        })
        .detach();
    }

    /// The second half of a cross-engine migration: swaps the engine and sends the handoff.
    fn finish_migration(&mut self, m: CrossMigration, git_summary: Option<String>, cx: &mut Context<Self>) {
        let (sid, role, cwd, was_sleep_cut, from_label, to_label) = (m.sid, m.role.clone(), m.cwd.clone(), m.was_sleep_cut, m.from_label.clone(), m.to_label.clone());
        let instructions = if role == "coordinator" {
            let board = moe_host::orchestra::cards_json(&Self::board_cards(&cwd), &self.host.sessions);
            Some(moe_host::orchestra::coordinator_prompt(&cwd, &board))
        } else {
            self.host.role_instructions_of(sid, &role)
        };

        if self.ask_autofocus == Some(sid) {
            self.ask_autofocus = None;
        }
        let expired = self.i18n.t("migrate-permission-expired");
        let Some(handoff) = self.host.swap_engine(m, instructions, git_summary.as_deref(), &expired) else { return };
        if was_sleep_cut {
            self.save_cuts();
        }
        tracing::info!(sid, %from_label, %to_label, "session migrated with handoff");
        self.save(sid);
        self.send_system(sid, handoff, "migrate", cx);
        self.board_changed(cx);
        cx.notify();
    }

    /// Migrates all sessions matching `scope` to `(target_agent, target_model)`.
    pub fn migrate_batch(&mut self, scope: BatchScope, target_agent: AgentKind, target_model: Option<String>, cx: &mut Context<Self>) {
        let candidates: Vec<SessionCandidate> = self
            .host.sessions
            .iter()
            .map(|s| {
                let card = s.card_id.and_then(|cid| store::read("card", |db| db.card(cid)));
                let parent_coord = s
                    .parent
                    .and_then(|pid| self.host.sessions.iter().find(|p| p.id == pid && p.role == "coordinator"));
                let project = card
                    .as_ref()
                    .map(|c| c.project.clone())
                    .or_else(|| parent_coord.map(|p| p.cwd.display().to_string()))
                    .unwrap_or_else(|| self.project_of(s.id).unwrap_or_else(|| s.cwd.clone()).display().to_string());
                let card_lane = card.as_ref().map(|c| c.lane.as_str());
                let is_worker_child = parent_coord.is_some();
                let active_work = should_continue_after_migration(
                    &s.t,
                    &ContinuationContext {
                        role: &s.role,
                        has_parent: is_worker_child,
                        card_lane,
                        was_running: s.turn_active(),
                        sleep_cut: s.sleep_cut,
                        last_failed: s.failed,
                        buffered: false,
                    },
                );
                // A worker whose card is still open (validating, needs_you, ready…) can be handed back to building.
                let active_work = active_work || moe_core::migrate::worker_card_open(&s.role, card_lane);
                SessionCandidate {
                    id: s.id,
                    project,
                    role: s.role.clone(),
                    agent: s.agent.code().to_string(),
                    model: s.model.clone(),
                    archived: s.archived,
                    running: s.turn_active(),
                    is_worker_child,
                    active_work,
                }
            })
            .collect();
        let ids = select_batch(&candidates, &scope, target_agent.code(), target_model.as_deref());
        tracing::info!(count = ids.len(), ?scope, target = target_agent.code(), "batch migrating sessions");
        // New workers (Autopilot) must follow the migration instead of the old engine.
        if let BatchScope::ActiveWorkers { project } | BatchScope::ProjectSessions { project } = &scope {
            Self::pick_workers(project, target_agent, target_model.as_deref());
        }
        for id in ids {
            self.migrate_session(id, target_agent, target_model.clone(), cx);
        }
    }

    fn pick_workers(project: &str, agent: AgentKind, model: Option<&str>) {
        let p = Path::new(project);
        moe_host::orchestra::set_project_pick(p, "worker_agent", Some(agent.code()));
        moe_host::orchestra::set_project_pick(p, "worker_model", model);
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
        if self.host.limit_mode != moe_core::sleep::LimitMode::Migrate {
            return;
        }
        let count = self
            .host.sessions
            .iter()
            .filter(|s| !s.archived && s.role != "side" && s.agent == from_agent && s.profile_id.as_deref() == from_profile)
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
            for prof in &self.host.agent_profiles {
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
                    .host.sessions
                    .iter()
                    .filter(|s| !s.archived && s.role != "side" && s.agent == agent && s.profile_id == from_p)
                    .map(|s| (s.id, s.model.clone()))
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
