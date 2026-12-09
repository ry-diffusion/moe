//! Agent migration across models and engines (ADR 0017, card #76).

use std::path::Path;

use gpui::Context;
use moe_acp::AgentKind;
use moe_core::Item;
use moe_core::migrate::{BatchScope, CardContext, ContinuationContext, SessionCandidate, build_handoff, select_batch, should_continue_after_migration};
use moe_plugins::wit_ui::{Button, Color, Notification, Progress};

use super::Moe;
use crate::{session::{PendingMessage, Session}, store};
use crate::toast::APP;

/// Formats an engine + optional profile + optional model id for dividers and handoff headers.
fn engine_label(agent: AgentKind, profile_label: Option<&str>, model: Option<&str>, models: &[crate::session::ModelOpt]) -> String {
    let base = match profile_label {
        Some(pl) if !pl.is_empty() => format!("{} ({pl})", agent.name()),
        _ => agent.name().to_string(),
    };
    match model {
        Some(id) if !id.is_empty() && id != "default" => {
            let name = models.iter().find(|m| m.id == id).map_or(id, |m| m.name.as_str());
            format!("{base} · {name}")
        }
        _ => base,
    }
}

/// What a cross-engine migration carries from the moment it starts to the moment its `git status` is back.
struct CrossMigration {
    sid: u64,
    role: String,
    has_parent: bool,
    was_active: bool,
    was_sleep_cut: bool,
    last_failed: bool,
    from_label: String,
    to_label: String,
    target_agent: AgentKind,
    target_profile: Option<String>,
    target_models: Vec<crate::session::ModelOpt>,
    target_model: Option<String>,
    card_lane: Option<String>,
    card_ctx: Option<CardContext>,
    cwd: std::path::PathBuf,
}

/// Short `git status --short --branch` snapshot for handoff context.
fn git_state_summary(dir: &Path) -> Option<String> {
    let out = std::process::Command::new("git").args(["status", "--short", "--branch"]).current_dir(dir).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Role instructions are separate from the short conversation handoff and must survive engine changes.
fn role_instructions(role: &str, transcript: &moe_core::Transcript) -> Option<String> {
    let kind = match role {
        "coordinator" => "orchestrator",
        "worker" | "reviewer" => "worker",
        "side" => "side",
        _ => return None,
    };
    transcript.items.iter().rev().find_map(|item| match item {
        Item::User { text, system: Some(k), .. } if k == kind => Some(text.clone()),
        _ => None,
    })
}

/// Retire the outgoing connection before its queued callbacks can reach the new agent.
fn reset_agent_for_migration(s: &mut Session, expired: &str) {
    s.connection.advance();
    s.halt_agent();
    s.applying_model = false;
    s.last_seq = 0;
    s.idle_compacting = false;
    s.t.agent_exited();
    s.t.above_prompt = None;
    for item in &mut s.t.items {
        if let Item::Permission(p) = item
            && p.answer.is_none()
        {
            p.answer = Some(expired.to_string());
        }
    }
    s.t.resume = None;
    for message in &mut s.queued {
        message.steering = false;
        message.changing = false;
    }
}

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
        let Some((old_agent, old_profile, old_model, old_models, was_running, was_connecting, was_sleep_cut, last_failed, has_parent, cwd, card_id, role)) = self
            .host.sessions
            .iter()
            .find(|s| s.id == sid)
            .map(|s| {
                (
                    s.agent,
                    s.profile_id.clone(),
                    s.model.clone(),
                    s.models.clone(),
                    s.running,
                    s.connecting,
                    s.sleep_cut,
                    s.failed,
                    s.parent.is_some(),
                    s.cwd.clone(),
                    s.card_id,
                    s.role.clone(),
                )
            })
        else {
            return;
        };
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
            crate::orchestra::set_project_pick(&cwd, "orch_agent", Some(target_agent.code()));
            crate::orchestra::set_project_pick(&cwd, "orch_model", target_model.as_deref());
        }

        // Same engine AND same profile, and engine supports live model switch: update model immediately.
        if same_engine && same_profile && matches!(old_agent, AgentKind::Claude | AgentKind::Codex) {
            if let Some(s) = self.session_mut(sid) {
                let keep = s.display_title().to_string();
                if !keep.is_empty() {
                    s.title = keep;
                }
                s.t.title = None;
                s.title_locked = true;
                s.model = target_model;
                s.choice_dirty = true;
                s.t.items.push(Item::Migrated { from: from_label.clone(), to: to_label.clone() });
                if was_running && s.queued.first().is_none_or(|m| m.system.as_deref() != Some("migrate")) {
                    let msg = format!(
                        "[moe] Model switched from {from_label} to {to_label} mid-turn. Resume immediately and continue seamlessly without redoing completed work."
                    );
                    s.queued.insert(0, PendingMessage::new(msg, vec![], Some("migrate")));
                }
            }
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
        let CrossMigration { sid, role, has_parent, was_active, was_sleep_cut, last_failed, from_label, to_label, target_agent, target_profile, target_models, target_model, card_lane, card_ctx, cwd } = m;
        let instructions = if role == "coordinator" {
            let board = crate::orchestra::cards_json(&Self::board_cards(&cwd), &self.host.sessions);
            Some(crate::orchestra::coordinator_prompt(&cwd, &board))
        } else {
            self.host.sessions.iter().find(|s| s.id == sid).and_then(|s| role_instructions(&role, &s.t))
        };

        if self.ask_autofocus == Some(sid) {
            self.ask_autofocus = None;
        }
        let expired = self.i18n.t("migrate-permission-expired");
        let handoff = {
            let Some(s) = self.session_mut(sid) else { return };
            let buffered = !s.queue.is_empty();
            let keep = s.display_title().to_string();
            if !keep.is_empty() {
                s.title = keep;
            }
            s.t.title = None;
            s.title_locked = true;
            s.sleep_cut = false;
            reset_agent_for_migration(s, &expired);
            s.preamble = instructions;
            s.inject_memory = true;
            let should_continue = should_continue_after_migration(
                &s.t,
                &ContinuationContext {
                    role: &role,
                    has_parent,
                    card_lane: card_lane.as_deref(),
                    was_running: was_active,
                    sleep_cut: was_sleep_cut,
                    last_failed,
                    buffered,
                },
            );
            let mut h = build_handoff(&s.t, &from_label, &to_label, git_summary.as_deref(), card_ctx.as_ref(), should_continue);
            if buffered {
                h.push_str("\n\nMoe will send the buffered prompts and attachments in later turns. Wait for them before acting on their requests.");
            }
            s.agent = target_agent;
            s.profile_id = target_profile;
            s.models = target_models;
            s.model = target_model;
            s.effort = None;
            s.choice_dirty = false;
            // Clear the previous engine's context window stats until the new engine reports its own.
            s.t.context = None;
            s.t.usage.ctx_used = 0;
            s.t.usage.ctx_size = 0;
            s.t.items.push(Item::Migrated { from: from_label.clone(), to: to_label.clone() });
            h
        };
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
        crate::orchestra::set_project_pick(p, "worker_agent", Some(agent.code()));
        crate::orchestra::set_project_pick(p, "worker_model", model);
    }

    /// Preset: orchestrator on `(agent, orch_model)`, active workers (and future ones) on `(agent, worker_model)`.
    pub fn migrate_preset(&mut self, project: String, agent: AgentKind, orch_model: Option<String>, worker_model: Option<String>, cx: &mut Context<Self>) {
        // The batch only saves the orchestrator pick when it migrates one; an off or already-moved orchestrator must follow too.
        let p = Path::new(&project);
        crate::orchestra::set_project_pick(p, "orch_agent", Some(agent.code()));
        crate::orchestra::set_project_pick(p, "orch_model", orch_model.as_deref());
        self.migrate_batch(BatchScope::OrchestratorOnly { project: project.clone() }, agent, orch_model, cx);
        // Reviewers follow the same engine and model as workers.
        crate::orchestra::set_project_pick(p, "reviewer_agent", Some(agent.code()));
        crate::orchestra::set_project_pick(p, "reviewer_model", worker_model.as_deref());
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
            && crate::accounts::agent_account_in(from_agent, None).is_some()
            && self.limits_for(from_agent, None).is_none_or(|l| !l.near_limit())
        {
            alt_same_engine = Some((None, format!("{} ({})", from_agent.name(), self.i18n.t("set-account-default"))));
        }
        if alt_same_engine.is_none() {
            for prof in &self.host.agent_profiles {
                if prof.agent_kind() != Some(from_agent) || from_profile == Some(prof.id.as_str()) {
                    continue;
                }
                if crate::accounts::agent_account_in(from_agent, Some(&prof.config_dir)).is_some()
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

#[cfg(test)]
mod tests {
    /// The migration copy of the stop: the halt plus its own resets (ADR 0017), the generation advanced first (ADR 0031).
    #[test]
    fn migration_reset_halts_then_applies_its_own_extras() {
        let mut s = super::Session::new(1, moe_acp::AgentKind::Claude, ".".into(), moe_core::Level::Off);
        s.acp_id = Some("acp".into());
        s.running = true;
        s.connecting = true;
        s.applying_model = true;
        s.last_seq = 9;
        s.idle_compacting = true;
        s.queued.push(crate::session::PendingMessage::new("q".into(), vec![], None));
        s.queued[0].steering = true;
        let before = s.connection.generation();
        super::reset_agent_for_migration(&mut s, "expired");
        assert!(s.client.is_none() && s.acp_id.is_none() && !s.running && !s.connecting && s.turn_started.is_none());
        assert!(!s.applying_model && s.last_seq == 0 && !s.idle_compacting);
        assert!(!s.queued[0].steering, "queued messages stay, no longer steering");
        assert!(s.connection.generation() > before);
        assert!(!s.archived);
    }

    use super::*;

    #[test]
    fn migration_clears_an_in_flight_reattach() {
        let mut s = Session::new(1, moe_acp::AgentKind::Claude, ".".into(), moe_core::Level::Off);
        s.reattaching = true;
        let before = s.connection.generation();
        reset_agent_for_migration(&mut s, "x");
        assert!(!s.reattaching);
        assert_ne!(s.connection.generation(), before);
    }

    #[test]
    fn migration_retires_old_callbacks_before_starting_the_handoff() {
        use crate::app::connect::is_current_connection;
        use crate::session::PendingMessage;

        let mut s = Session::new(4, AgentKind::Claude, std::env::temp_dir(), moe_core::Level::Off);
        s.running = true;
        s.turn_started = Some(std::time::Instant::now());
        s.last_seq = 11_355;
        s.t.resume = Some("claude-thread".into());
        s.t.above_prompt = Some(serde_json::json!({"type": "Text", "props": {"text": "Ponytail stats"}}));
        s.t.push_user("Original message".into(), vec![]);
        s.t.push_permission(serde_json::json!(1), &serde_json::json!({"toolCall": {"title": "Old permission"}}));
        s.t.push_permission(serde_json::json!(2), &serde_json::json!({"toolCall": {"title": "Answered permission"}}));
        if let Item::Permission(permission) = &mut s.t.items[2] {
            permission.answer = Some("Allow once".into());
        }
        let mut pending = PendingMessage::new("Queued message".into(), vec![], None);
        pending.steering = true;
        s.queued.push(pending);
        let sid = s.id;
        let old = s.connection.advance();
        assert!(is_current_connection(std::slice::from_ref(&s), sid, old));

        reset_agent_for_migration(&mut s, "Expired on migration");
        assert!(!is_current_connection(std::slice::from_ref(&s), sid, old));
        assert_eq!(s.last_seq, 0);
        assert!(s.t.above_prompt.is_none());
        assert!(s.t.resume.is_none() && s.turn_started.is_none());
        assert_eq!(s.t.items.len(), 3);
        assert!(matches!(&s.t.items[1], Item::Permission(p) if p.answer.as_deref() == Some("Expired on migration")));
        assert!(matches!(&s.t.items[2], Item::Permission(p) if p.answer.as_deref() == Some("Allow once")));
        assert_eq!(s.queued.len(), 1);
        assert!(!s.queued[0].steering);

        s.agent = AgentKind::Codex;
        s.connecting = true;
        let new = s.connection.advance();
        let sessions = [s];
        assert!(!is_current_connection(&sessions, sid, old));
        assert!(is_current_connection(&sessions, sid, new));
    }

    #[test]
    fn retired_lifecycle_operations_cannot_touch_replacement_holder() {
        let s = Session::new(4, AgentKind::Claude, std::env::temp_dir(), moe_core::Level::Off);
        let old_start = s.connection.advance();
        let retired = s.connection.clone();
        let old_stop = s.connection.advance();
        let replacement = s.connection.advance();
        let holder = std::sync::Mutex::new(None);

        s.connection.with_holder(replacement, || *holder.lock().unwrap() = Some(AgentKind::Codex)).unwrap();
        assert_eq!(retired.with_holder(old_start, || *holder.lock().unwrap() = Some(AgentKind::Claude)), None);
        assert_eq!(retired.with_holder(old_stop, || *holder.lock().unwrap() = None), None);
        assert_eq!(*holder.lock().unwrap(), Some(AgentKind::Codex));
    }

    #[test]
    fn handoff_precedes_a_buffered_prompt_and_its_attachments() {
        use serde_json::json;

        let mut s = Session::new(4, AgentKind::Claude, std::env::temp_dir(), moe_core::Level::Off);
        let original = vec![
            json!({"type": "text", "text": "Describe this"}),
            json!({"type": "image", "mimeType": "image/png", "data": "example"}),
        ];
        let handoff = vec![json!({"type": "text", "text": "Migration handoff"})];
        s.buffer_prompt(original.clone(), false);
        reset_agent_for_migration(&mut s, "Expired on migration");
        s.buffer_prompt(handoff.clone(), true);

        assert_eq!(s.queue.pop_front(), Some(handoff));
        assert_eq!(s.queue.pop_front(), Some(original));
        assert!(s.queue.is_empty());
    }

    #[test]
    fn migration_restores_role_instructions_separately_from_recent_chat() {
        let mut t = moe_core::Transcript::default();
        t.items.push(Item::User { text: "orchestrator rules".into(), images: vec![], at: 0, system: Some("orchestrator".into()) });
        t.items.push(Item::User { text: "worker contract".into(), images: vec![], at: 0, system: Some("worker".into()) });
        t.items.push(Item::User { text: "recent handoff".into(), images: vec![], at: 0, system: Some("migrate".into()) });
        assert_eq!(role_instructions("coordinator", &t).as_deref(), Some("orchestrator rules"));
        assert_eq!(role_instructions("worker", &t).as_deref(), Some("worker contract"));
        assert_eq!(role_instructions("reviewer", &t).as_deref(), Some("worker contract"));
        assert!(role_instructions("chat", &t).is_none());
    }
}
