//! Agent migration across models and engines, the host's half (card #450; ADR 0017, 0031). What a migration reads from
//! a session, what it does to it (a model switch in place, or the engine swap with its handoff) and the pure helpers
//! (labels, role instructions, the reset that retires the old connection). The shell keeps the labels' profile names,
//! the `git status` job, the toasts and the batch selection.

use std::path::Path;

use moe_acp::AgentKind;
use moe_core::Item;
use moe_core::migrate::{
    CardContext, ContinuationContext, build_handoff, should_continue_after_migration,
};

use crate::host::Host;
use crate::session::{PendingMessage, Session};

/// Formats an engine + optional profile + optional model id for dividers and handoff headers.
pub fn engine_label(
    agent: AgentKind,
    profile_label: Option<&str>,
    model: Option<&str>,
    models: &[crate::session::ModelOpt],
) -> String {
    let base = match profile_label {
        Some(pl) if !pl.is_empty() => format!("{} ({pl})", agent.name()),
        _ => agent.name().to_string(),
    };
    match model {
        Some(id) if !id.is_empty() && id != "default" => {
            let name = models
                .iter()
                .find(|m| m.id == id)
                .map_or(id, |m| m.name.as_str());
            format!("{base} · {name}")
        }
        _ => base,
    }
}

/// What a cross-engine migration carries from the moment it starts to the moment its `git status` is back.
pub struct CrossMigration {
    pub sid: u64,
    pub role: String,
    pub has_parent: bool,
    pub was_active: bool,
    pub was_sleep_cut: bool,
    pub last_failed: bool,
    pub from_label: String,
    pub to_label: String,
    pub target_agent: AgentKind,
    pub target_profile: Option<String>,
    pub target_models: Vec<crate::session::ModelOpt>,
    pub target_model: Option<String>,
    pub card_lane: Option<String>,
    pub card_ctx: Option<CardContext>,
    pub cwd: std::path::PathBuf,
}

/// Short `git status --short --branch` snapshot for handoff context.
pub fn git_state_summary(dir: &Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["status", "--short", "--branch"])
        .current_dir(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Role instructions are separate from the short conversation handoff and must survive engine changes.
pub fn role_instructions(role: &str, transcript: &moe_core::Transcript) -> Option<String> {
    let kind = match role {
        "coordinator" => "orchestrator",
        "worker" | "reviewer" => "worker",
        "side" => "side",
        _ => return None,
    };
    transcript.items.iter().rev().find_map(|item| match item {
        Item::User {
            text,
            system: Some(k),
            ..
        } if k == kind => Some(text.clone()),
        _ => None,
    })
}

/// Retire the outgoing connection before its queued callbacks can reach the new agent.
pub fn reset_agent_for_migration(s: &mut Session, expired: &str) {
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

/// What the shell reads from a session before it migrates.
pub struct Before {
    pub agent: AgentKind,
    pub profile: Option<String>,
    pub model: Option<String>,
    pub models: Vec<crate::session::ModelOpt>,
    pub running: bool,
    pub connecting: bool,
    pub sleep_cut: bool,
    pub failed: bool,
    pub has_parent: bool,
    pub cwd: std::path::PathBuf,
    pub card_id: Option<i64>,
    pub role: String,
}

/// What the Host decided about a migration (card #512: it carries it out itself, nothing is parked for the shell).
#[derive(Debug, Default)]
pub struct Migrated {
    pub sid: u64,
    /// The handoff text to send as a system message of kind `migrate` (a cross-engine migration).
    pub handoff: Option<String>,
    /// The model switched in place while a turn ran: that turn is cancelled.
    pub cancel_turn: bool,
    /// A question card was waiting on the old engine: the window drops the keyboard focus it asked for.
    pub clear_ask_autofocus: bool,
}

impl Host {
    /// Best known model list for `agent` (the shell's old `models_for`, now on the Host).
    pub fn models_for(&self, agent: AgentKind) -> Vec<crate::session::ModelOpt> {
        if let Some(m) = self.discovered_models.get(&agent)
            && !crate::session::is_placeholder_models(m)
        {
            return m.clone();
        }
        self.sessions
            .iter()
            .find(|s| s.agent == agent && !crate::session::is_placeholder_models(&s.models))
            .map_or_else(
                || crate::session::default_models(agent),
                |s| s.models.clone(),
            )
    }

    fn profile_label(&self, agent: AgentKind, profile_id: Option<&str>) -> Option<String> {
        let pid = profile_id?;
        self.agent_profiles
            .iter()
            .find(|p| p.id == pid && p.agent_kind() == Some(agent))
            .map(|p| p.label.clone())
    }

    /// Migrates one session to `(target_agent, target_profile, target_model)` in place (card #514), whole on the actor: the decision,
    /// the engine swap, the handoff, the sleep cuts and the save. The `git status` runs off the actor and the swap lands back on it.
    /// What only the shell can do (send the handoff, cancel a running turn, refresh the board) is parked in `Done::migrated`.
    pub fn migrate_session(
        &mut self,
        sid: u64,
        target_agent: AgentKind,
        target_profile: Option<String>,
        target_model: Option<String>,
    ) {
        let target_models = self.models_for(target_agent);
        let Some(Before {
            agent: old_agent,
            profile: old_profile,
            model: old_model,
            models: old_models,
            running: was_running,
            connecting: was_connecting,
            sleep_cut: was_sleep_cut,
            failed: last_failed,
            has_parent,
            cwd,
            card_id,
            role,
        }) = self.migration_before(sid)
        else {
            return;
        };
        let was_active = was_running || was_connecting;
        let same_engine = old_agent == target_agent;
        let same_profile = old_profile == target_profile;
        let same_model = target_model
            .as_deref()
            .is_none_or(|m| old_model.as_deref() == Some(m));
        if same_engine && same_profile && same_model {
            return;
        }
        let old_prof_lbl = self.profile_label(old_agent, old_profile.as_deref());
        let new_prof_lbl = self.profile_label(target_agent, target_profile.as_deref());
        let from_label = engine_label(
            old_agent,
            old_prof_lbl.as_deref(),
            old_model.as_deref(),
            &old_models,
        );
        let to_label = engine_label(
            target_agent,
            new_prof_lbl.as_deref(),
            target_model.as_deref(),
            &target_models,
        );

        // If this is a project's orchestrator, keep its saved preference in sync.
        if role == "coordinator" {
            crate::orchestra::set_project_pick(&cwd, "orch_agent", Some(target_agent.code()));
            crate::orchestra::set_project_pick(&cwd, "orch_model", target_model.as_deref());
        }

        // Same engine AND same profile, and the engine supports a live model switch: the model changes now.
        if same_engine && same_profile && matches!(old_agent, AgentKind::Claude | AgentKind::Codex)
        {
            self.switch_model_in_place(sid, target_model, &from_label, &to_label, was_running);
            tracing::info!(sid, %from_label, %to_label, was_running, "session switched model in place");
            self.save(sid);
            self.park_migrated(Migrated {
                sid,
                cancel_turn: was_running,
                ..Migrated::default()
            });
            return;
        }

        // Cross-engine or cross-account profile: cancel the outgoing turn and kill the old holder immediately, so the replacement starts
        // right away without concurrent writers.
        if was_running
            && let Some(s) = self.session(sid)
            && let (Some(c), Some(a)) = (&s.client, &s.acp_id)
        {
            c.cancel(a);
        }
        let card = card_id.and_then(|cid| crate::store::read("card", |db| db.card(cid)));
        let card_lane = card.as_ref().map(|c| c.lane.clone());
        let card_ctx = card.map(|c| CardContext {
            id: c.id,
            title: c.title,
            spec: c.spec,
            note: c.note,
            branch: c.branch,
        });
        let m = CrossMigration {
            sid,
            role,
            has_parent,
            was_active,
            was_sleep_cut,
            last_failed,
            from_label,
            to_label,
            target_agent,
            target_profile,
            target_models,
            target_model,
            card_lane,
            card_ctx,
            cwd: cwd.clone(),
        };
        let Some(me) = self.mailbox.clone() else {
            self.finish_migration(m, None);
            return;
        };
        // `git status` runs off the actor; the handoff is built and parked when it returns.
        self.runtime
            .spawn(async move {
                let git_summary = smol::unblock(move || git_state_summary(&cwd)).await;
                me.post_named("finish_migration", move |h| {
                    h.finish_migration(m, git_summary)
                });
            })
            .detach();
    }

    /// The second half of a cross-engine migration: swaps the engine and parks the handoff.
    pub fn finish_migration(&mut self, m: CrossMigration, git_summary: Option<String>) {
        let (sid, role, cwd, was_sleep_cut, from_label, to_label) = (
            m.sid,
            m.role.clone(),
            m.cwd.clone(),
            m.was_sleep_cut,
            m.from_label.clone(),
            m.to_label.clone(),
        );
        let instructions = if role == "coordinator" {
            let board =
                crate::orchestra::cards_json(&crate::orchestra::board_cards(&cwd), &self.sessions);
            Some(crate::orchestra::coordinator_prompt(&cwd, &board))
        } else {
            self.role_instructions_of(sid, &role)
        };
        let expired = self.i18n.t("migrate-permission-expired");
        let Some(handoff) = self.swap_engine(m, instructions, git_summary.as_deref(), &expired)
        else {
            return;
        };
        if was_sleep_cut {
            self.save_cuts();
        }
        tracing::info!(sid, %from_label, %to_label, "session migrated with handoff");
        self.save(sid);
        self.park_migrated(Migrated {
            sid,
            handoff: Some(handoff),
            clear_ask_autofocus: true,
            ..Migrated::default()
        });
    }

    /// The sessions left cut by a sleep, saved for the next run.
    pub fn save_cuts(&self) {
        let keys: Vec<&str> = self
            .sessions
            .iter()
            .filter(|s| s.sleep_cut)
            .map(|s| s.key.as_str())
            .collect();
        let json = serde_json::json!(keys).to_string();
        crate::store::send("save sleep cuts", move |db| {
            db.set_setting("sleep_cut", &json)
        });
    }

    /// What follows a migration, on the actor (card #512): the old turn is cancelled, the handoff is sent as a `migrate` system message,
    /// the window is told to drop the focus of a question that waited on the old engine, and the board is re-read.
    fn park_migrated(&mut self, m: Migrated) {
        let Migrated {
            sid,
            handoff,
            cancel_turn,
            clear_ask_autofocus,
        } = m;
        if clear_ask_autofocus {
            self.park_ui_effect(crate::agent_event::UiEffect::ClearAskAutofocus(sid));
        }
        if cancel_turn {
            self.cancel_turn(sid);
        }
        if let Some(handoff) = handoff {
            self.send_system(sid, handoff, "migrate");
        }
        self.board_dirty();
    }

    pub fn migration_before(&self, sid: u64) -> Option<Before> {
        let s = self.session(sid)?;
        Some(Before {
            agent: s.agent,
            profile: s.profile_id.clone(),
            model: s.model.clone(),
            models: s.models.clone(),
            running: s.running,
            connecting: s.connecting,
            sleep_cut: s.sleep_cut,
            failed: s.failed,
            has_parent: s.parent.is_some(),
            cwd: s.cwd.clone(),
            card_id: s.card_id,
            role: s.role.clone(),
        })
    }

    /// Same engine and profile, on an engine that switches models live: the model changes in place and, mid-turn, a
    /// handoff note goes first in the queue (the caller cancels the turn).
    pub fn switch_model_in_place(
        &mut self,
        sid: u64,
        target_model: Option<String>,
        from_label: &str,
        to_label: &str,
        was_running: bool,
    ) {
        let Some(s) = self.session_mut(sid) else {
            return;
        };
        let keep = s.display_title().to_string();
        if !keep.is_empty() {
            s.title = keep;
        }
        s.t.title = None;
        s.title_locked = true;
        s.model = target_model;
        s.choice_dirty = true;
        s.t.items.push(Item::Migrated {
            from: from_label.to_string(),
            to: to_label.to_string(),
        });
        if was_running
            && s.queued
                .first()
                .is_none_or(|m| m.system.as_deref() != Some("migrate"))
        {
            let msg = format!(
                "[moe] Model switched from {from_label} to {to_label} mid-turn. Resume immediately and continue seamlessly without redoing completed work."
            );
            s.queued
                .insert(0, PendingMessage::new(msg, vec![], Some("migrate")));
        }
    }

    /// The role's own instructions in the transcript, when the session is not the coordinator (which gets fresh ones).
    pub fn role_instructions_of(&self, sid: u64, role: &str) -> Option<String> {
        self.session(sid)
            .and_then(|s| role_instructions(role, &s.t))
    }

    /// The engine swap: retires the old connection, swaps agent, profile and models, and returns the handoff text to
    /// send. `instructions` ride on the next message; `expired` answers permissions the old agent left open.
    pub fn swap_engine(
        &mut self,
        m: CrossMigration,
        instructions: Option<String>,
        git_summary: Option<&str>,
        expired: &str,
    ) -> Option<String> {
        let CrossMigration {
            sid,
            role,
            has_parent,
            was_active,
            was_sleep_cut,
            last_failed,
            from_label,
            to_label,
            target_agent,
            target_profile,
            target_models,
            target_model,
            card_lane,
            card_ctx,
            ..
        } = m;
        let s = self.session_mut(sid)?;
        let buffered = !s.queue.is_empty();
        let keep = s.display_title().to_string();
        if !keep.is_empty() {
            s.title = keep;
        }
        s.t.title = None;
        s.title_locked = true;
        s.sleep_cut = false;
        reset_agent_for_migration(s, expired);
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
        let mut h = build_handoff(
            &s.t,
            &from_label,
            &to_label,
            git_summary,
            card_ctx.as_ref(),
            should_continue,
        );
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
        s.t.items.push(Item::Migrated {
            from: from_label,
            to: to_label,
        });
        Some(h)
    }
}

#[cfg(test)]
mod tests {
    /// The migration copy of the stop: the halt plus its own resets (ADR 0017), the generation advanced first (ADR 0031).
    #[test]
    fn migration_reset_halts_then_applies_its_own_extras() {
        let mut s = crate::session::Session::new(
            1,
            moe_acp::AgentKind::Claude,
            ".".into(),
            moe_core::Level::Off,
        );
        s.acp_id = Some("acp".into());
        s.running = true;
        s.connecting = true;
        s.applying_model = true;
        s.last_seq = 9;
        s.idle_compacting = true;
        s.queued.push(crate::session::PendingMessage::new(
            "q".into(),
            vec![],
            None,
        ));
        s.queued[0].steering = true;
        let before = s.connection.generation();
        super::reset_agent_for_migration(&mut s, "expired");
        assert!(
            s.client.is_none()
                && s.acp_id.is_none()
                && !s.running
                && !s.connecting
                && s.turn_started.is_none()
        );
        assert!(!s.applying_model && s.last_seq == 0 && !s.idle_compacting);
        assert!(
            !s.queued[0].steering,
            "queued messages stay, no longer steering"
        );
        assert!(s.connection.generation() > before);
        assert!(!s.archived);
    }

    use super::*;
    use crate::session::Session;

    #[test]
    fn migration_clears_an_in_flight_reattach() {
        let mut s = Session::new(
            1,
            moe_acp::AgentKind::Claude,
            ".".into(),
            moe_core::Level::Off,
        );
        s.reattaching = true;
        let before = s.connection.generation();
        reset_agent_for_migration(&mut s, "x");
        assert!(!s.reattaching);
        assert_ne!(s.connection.generation(), before);
    }

    #[test]
    fn migration_retires_old_callbacks_before_starting_the_handoff() {
        use crate::connect::is_current_connection;
        use crate::session::PendingMessage;

        let mut s = Session::new(
            4,
            AgentKind::Claude,
            std::env::temp_dir(),
            moe_core::Level::Off,
        );
        s.running = true;
        s.turn_started = Some(std::time::Instant::now());
        s.last_seq = 11_355;
        s.t.resume = Some("claude-thread".into());
        s.t.above_prompt = Some(std::sync::Arc::new(
            serde_json::json!({"type": "Text", "props": {"text": "Ponytail stats"}}),
        ));
        s.t.push_user("Original message".into(), vec![]);
        s.t.push_permission(
            serde_json::json!(1),
            &serde_json::json!({"toolCall": {"title": "Old permission"}}),
        );
        s.t.push_permission(
            serde_json::json!(2),
            &serde_json::json!({"toolCall": {"title": "Answered permission"}}),
        );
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
        assert!(
            matches!(&s.t.items[1], Item::Permission(p) if p.answer.as_deref() == Some("Expired on migration"))
        );
        assert!(
            matches!(&s.t.items[2], Item::Permission(p) if p.answer.as_deref() == Some("Allow once"))
        );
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
        let s = Session::new(
            4,
            AgentKind::Claude,
            std::env::temp_dir(),
            moe_core::Level::Off,
        );
        let old_start = s.connection.advance();
        let retired = s.connection.clone();
        let old_stop = s.connection.advance();
        let replacement = s.connection.advance();
        let holder = std::sync::Mutex::new(None);

        s.connection
            .with_holder(replacement, || {
                *holder.lock().unwrap() = Some(AgentKind::Codex)
            })
            .unwrap();
        assert_eq!(
            retired.with_holder(old_start, || *holder.lock().unwrap() =
                Some(AgentKind::Claude)),
            None
        );
        assert_eq!(
            retired.with_holder(old_stop, || *holder.lock().unwrap() = None),
            None
        );
        assert_eq!(*holder.lock().unwrap(), Some(AgentKind::Codex));
    }

    #[test]
    fn handoff_precedes_a_buffered_prompt_and_its_attachments() {
        use serde_json::json;

        let mut s = Session::new(
            4,
            AgentKind::Claude,
            std::env::temp_dir(),
            moe_core::Level::Off,
        );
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
        t.items.push(Item::User {
            text: "orchestrator rules".into(),
            images: vec![],
            files: vec![],
            at: 0,
            system: Some("orchestrator".into()),
        });
        t.items.push(Item::User {
            text: "worker contract".into(),
            images: vec![],
            files: vec![],
            at: 0,
            system: Some("worker".into()),
        });
        t.items.push(Item::User {
            text: "recent handoff".into(),
            images: vec![],
            files: vec![],
            at: 0,
            system: Some("migrate".into()),
        });
        assert_eq!(
            role_instructions("coordinator", &t).as_deref(),
            Some("orchestrator rules")
        );
        assert_eq!(
            role_instructions("worker", &t).as_deref(),
            Some("worker contract")
        );
        assert_eq!(
            role_instructions("reviewer", &t).as_deref(),
            Some("worker contract")
        );
        assert!(role_instructions("chat", &t).is_none());
    }

    fn host_with_session() -> Host {
        let mut h = Host::new();
        let mut s = Session::new(
            1,
            AgentKind::Claude,
            std::env::temp_dir(),
            moe_core::Level::Off,
        );
        s.key = "m450".into();
        s.t.push_user("hello".into(), vec![]);
        h.sessions.push(s);
        h
    }

    #[test]
    fn a_live_model_switch_keeps_the_session_and_queues_one_handoff_mid_turn() {
        let mut h = host_with_session();
        h.sessions[0].running = true;
        h.switch_model_in_place(1, Some("opus".into()), "Claude", "Claude · Opus", true);
        h.switch_model_in_place(1, Some("opus".into()), "Claude", "Claude · Opus", true);
        let s = &h.sessions[0];
        assert!(s.choice_dirty && s.title_locked && s.model.as_deref() == Some("opus"));
        assert_eq!(s.queued.len(), 1, "the handoff note is queued once");
        assert_eq!(s.queued[0].system.as_deref(), Some("migrate"));
        assert!(matches!(s.t.items.last(), Some(Item::Migrated { .. })));
    }

    #[test]
    fn the_engine_swap_retires_the_old_connection_and_returns_the_handoff() {
        let mut h = host_with_session();
        let before = h.sessions[0].connection.generation();
        h.sessions[0].t.resume = Some("thread".into());
        let m = CrossMigration {
            sid: 1,
            role: "chat".into(),
            has_parent: false,
            was_active: false,
            was_sleep_cut: false,
            last_failed: false,
            from_label: "Claude".into(),
            to_label: "Codex".into(),
            target_agent: AgentKind::Codex,
            target_profile: None,
            target_models: vec![],
            target_model: Some("gpt".into()),
            card_lane: None,
            card_ctx: None,
            cwd: std::env::temp_dir(),
        };
        let handoff = h
            .swap_engine(m, Some("rules".into()), None, "expired")
            .expect("handoff");
        assert!(handoff.contains("Claude") && handoff.contains("Codex"));
        let s = &h.sessions[0];
        assert_eq!(
            (s.agent, s.model.as_deref(), s.preamble.as_deref()),
            (AgentKind::Codex, Some("gpt"), Some("rules"))
        );
        assert!(s.inject_memory && s.t.resume.is_none() && s.connection.generation() > before);
        assert!(
            h.swap_engine(
                CrossMigration {
                    sid: 9,
                    role: String::new(),
                    has_parent: false,
                    was_active: false,
                    was_sleep_cut: false,
                    last_failed: false,
                    from_label: String::new(),
                    to_label: String::new(),
                    target_agent: AgentKind::Codex,
                    target_profile: None,
                    target_models: vec![],
                    target_model: None,
                    card_lane: None,
                    card_ctx: None,
                    cwd: std::env::temp_dir()
                },
                None,
                None,
                ""
            )
            .is_none()
        );
    }
}
