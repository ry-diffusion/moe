use std::sync::Arc;

use futures::channel::mpsc;
use gpui::Context;
use moe_acp::{AgentKind, Client, Event};
use moe_core::orchestrator::{self, Decision};
use moe_plugins::wit;
use moe_core::{Item, Level};
use moe_i18n::I18n;
use serde_json::{Value, json};

use super::*;

pub(super) use moe_host::connect::{Applied, Opened, ReattachPlan, auto_continue_allowed, connect_timeout, idle_compact_allowed, is_current_connection};

pub(super) async fn consume_agent_events(
    this: gpui::WeakEntity<Moe>,
    sid: u64,
    generation: u64,
    cx: &mut gpui::AsyncApp,
    mut rx: mpsc::UnboundedReceiver<Event>,
) {
    while let Some(ev) = rx.next().await {
        let current = this.update(cx, |this, cx| {
            if !this.is_current_connection(sid, generation) {
                return false;
            }
            this.on_event(sid, ev, cx);
            true
        });
        if !matches!(current, Ok(true)) {
            break;
        }
    }
}

impl Moe {
    // ---- agent side ---------------------------------------------------------

    fn mcp_servers(&self, sid: u64, token: Option<String>) -> Vec<Value> {
        let mut v = self.host.plugins.mcp_servers();
        match std::env::current_exe() {
            Ok(exe) => {
                let key = self.host.sessions.iter().find(|s| s.id == sid).map_or_default(|s| s.key.clone());
                if let Some(token) = token {
                    v.push(moe_mcp::server_entry(&exe, &key, &token));
                } else {
                    tracing::warn!(sid, "no session token; sessions MCP not offered to this agent");
                }
            }
            Err(e) => tracing::warn!(error = %e, "no current exe; sessions MCP not offered"),
        }
        v
    }

    pub(super) fn connect(&mut self, sid: u64, cx: &mut Context<Self>) {
        let Some(key) = self.host.sessions.iter().find(|s| s.id == sid).map(|s| s.key.clone()) else { return };
        if !self.connect_allowed(sid) {
            return;
        }
        // Connecting from now on (as it always was after this check): sends queue while the token is minted.
        if let Some(s) = self.session_mut(sid) {
            s.connecting = true;
        }
        // Minted at the first connect and kept (a reattached agent still holds the one it started with): an
        // insert whose result is the token, so an awaited call on moe-io, never a sync write on the UI thread.
        cx.spawn(async move |this, cx| {
            let token = crate::store::call("session token", move |db| db.ensure_session_token(&key, &moe_mcp::new_token())).await;
            let _ = this.update(cx, |this, cx| this.connect_with_token(sid, token, cx));
        })
        .detach();
    }

    fn connect_allowed(&self, sid: u64) -> bool {
        self.host.connect_allowed(sid)
    }

    fn connect_with_token(&mut self, sid: u64, token: Option<String>, cx: &mut Context<Self>) {
        // The token call was awaited: the session may be gone or already connected meanwhile.
        if !self.host.sessions.iter().any(|s| s.id == sid) || !self.connect_allowed(sid) {
            if let Some(s) = self.session_mut(sid) {
                s.connecting = false;
            }
            return;
        }
        let mcp = self.mcp_servers(sid, token);
        let thinking = self.thinking_display.clone();
        let Some(s) = self.session_mut(sid) else { return };
        s.connecting = true;
        let generation = s.connection.advance();
        let connection = s.connection.clone();
        let (agent, cwd, profile_id) = (s.agent, s.cwd.clone(), s.profile_id.clone());
        let extra_env = self.profile_env(agent, profile_id.as_deref());
        let worktree = self.host.sessions.iter().find(|s| s.id == sid)
            .filter(|s| matches!(s.role.as_str(), "worker" | "reviewer") && s.worktree.as_ref() == Some(&s.cwd))
            .and_then(|s| s.card_id)
            .and_then(|id| crate::store::read("session card", |db| db.card(id)))
            .map(|c| (std::path::PathBuf::from(c.project), c.id));
        // Workers and reviewers of a card run lean unless the project opted out (ADR 0037); chat and coordinator keep the full config.
        let lean_project = self.host.sessions.iter().find(|s| s.id == sid)
            .filter(|s| agent == AgentKind::Claude && matches!(s.role.as_str(), "worker" | "reviewer"))
            .and_then(|s| s.card_id)
            .and_then(|id| crate::store::read("session card", |db| db.card(id)))
            .map(|c| std::path::PathBuf::from(c.project))
            .filter(|p| crate::orchestra::lean_agents(p));
        let keep = lean_project.as_deref().map_or_default(crate::orchestra::lean_keep);
        let Some(s) = self.session_mut(sid) else { return };
        let meta = json!({"model": s.model, "effort": s.effort, "thinking": thinking, "resume": s.t.resume, "permission_mode": s.perm_mode, "lean": lean_project.is_some(), "keep_mcp": keep});
        // Antigravity resumes with session/load and replays its history: drop the replay.
        s.replaying = s.agent == AgentKind::Agy && s.t.resume.is_some();
        let key = s.key.clone();
        let (tx, rx) = mpsc::unbounded::<Event>();
        let loaded = tx.clone();
        cx.spawn(async move |this, cx| {
            // The agent runs under its own detached `moe hold`, so it outlives this app
            // (restart, update, crash); events reach us through the holder's socket.
            let k = key.clone();
            let c2 = cwd.clone();
            let env_hold = extra_env.clone();
            let held = cx.background_executor().spawn(async move {
                connection.with_holder(generation, || {
                    if let Some((project, card)) = worktree {
                        crate::orchestra::restore_session_worktree(&project, card, &c2).map_err(moe_acp::AcpError::Hold)?;
                    }
                    moe_acp::hold::spawn_with_env(&k, agent, &c2, &env_hold).and_then(|sock| Client::attach(&sock, 0))
                })
            }).await;
            let Some(held) = held else { return };
            if !matches!(this.update(cx, |this, _| this.is_current_connection(sid, generation)), Ok(true)) {
                return;
            }
            let client = match held {
                Ok((c, mut events)) => {
                    let fwd = tx.clone();
                    cx.background_executor()
                        .spawn(async move {
                            while let Some(e) = events.next().await {
                                if fwd.unbounded_send(e).is_err() {
                                    break;
                                }
                            }
                        })
                        .detach();
                    Ok(c)
                }
                Err(e) => {
                    tracing::warn!(sid, error = %e, "agent holder unavailable; running the agent inside Moe (it stops when Moe quits)");
                    // Spawning a process blocks: do it on the background executor.
                    let cwd = cwd.clone();
                    cx.background_executor().spawn(async move { Client::spawn_with_env(agent, &cwd, tx, &extra_env) }).await
                }
            };
            let opened = cx
                .background_executor()
                .spawn(async move {
                    let c = client?;
                    let (id, result) = c.open_session_within(connect_timeout(agent), &cwd, mcp, meta).await?;
                    let _ = loaded.unbounded_send(Event::Loaded);
                    Ok::<_, moe_acp::AcpError>((c, id, result))
                })
                .await;
            let current = this.update(cx, |this, cx| {
                if !this.is_current_connection(sid, generation) {
                    return false;
                }
                this.connected(sid, opened, cx);
                true
            });
            if !matches!(current, Ok(true)) {
                return;
            }
            consume_agent_events(this, sid, generation, cx, rx).await;
        })
        .detach();
        cx.notify();
    }

    /// After a restart: picks up an agent still running under its holder, replaying what
    /// it said since the transcript was last saved. No new ACP session is opened.
    pub fn reattach(&mut self, sid: u64, cx: &mut Context<Self>) {
        let Some(ReattachPlan { sock, from, generation, connection }) = self.host.begin_reattach(sid) else { return };
        cx.spawn(async move |this, cx| {
            let attached = cx.background_executor().spawn(async move {
                connection.with_holder(generation, || Client::attach(&sock, from))
            }).await;
            let Some(attached) = attached else {
                this.update(cx, |this, _| this.host.reattach_superseded(sid, generation)).ok();
                return;
            };
            let rx = match attached {
                Ok((c, rx)) => {
                    let current = this.update(cx, |this, cx| {
                        if !this.host.reattached(sid, generation, c) {
                            return false;
                        }
                        // What was queued while the attach was in flight goes out now, once.
                        this.send_queued(sid, cx);
                        cx.notify();
                        true
                    });
                    if !matches!(current, Ok(true)) {
                        return;
                    }
                    rx
                }
                Err(e) => {
                    tracing::warn!(sid, error = %e, "reattach failed");
                    this.update(cx, |this, cx| {
                        this.host.reattach_failed(sid, generation);
                        this.send_queued(sid, cx);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            consume_agent_events(this, sid, generation, cx, rx).await;
        })
        .detach();
    }

    pub(super) fn is_current_connection(&self, sid: u64, generation: u64) -> bool {
        is_current_connection(&self.host.sessions, sid, generation)
    }

    fn connected(&mut self, sid: u64, opened: Result<(Arc<Client>, String, Value), moe_acp::AcpError>, cx: &mut Context<Self>) {
        let hint = self.i18n.t("connect-hint");
        match self.host.apply_opened(sid, opened, &hint) {
            Opened::Gone => return,
            Opened::Ready { discovered } => {
                if let Some((agent, models)) = discovered {
                    self.discovered_models.insert(agent, models);
                }
                if let Some(s) = self.host.session(sid) {
                    // Plugins (e.g. Backboard) hear about it; they never block the chat.
                    self.host.plugins.emit(wit::Event::SessionStart(wit_session(s)));
                }
                // The acp id is the resume token: without a save a crash before the first turn ends loses it.
                self.save(sid);
                self.send_queued(sid, cx);
            }
            Opened::Failed => self.persist_pending(),
        }
        cx.notify();
    }

    pub(super) fn on_event(&mut self, sid: u64, ev: Event, cx: &mut Context<Self>) {
        // A question card takes the keyboard when it shows (see `render`).
        if let Event::Permission { params, .. } = &ev
            && params["toolCall"]["_meta"]["moe"]["questions"].is_array()
        {
            self.ask_autofocus = Some(sid);
        }
        // Live rate-limit updates from Claude Code stream.
        if let Event::Update(params) = &ev
            && params["update"]["sessionUpdate"] == "session_info_update"
            && let Some(rl) = params["update"]["_meta"]["moe"]["rateLimit"].as_object()
        {
            let val = serde_json::Value::Object(rl.clone());
            let (s_agent, s_profile) = self.host.sessions.iter().find(|s| s.id == sid).map_or((AgentKind::Claude, None), |s| (s.agent, s.profile_id.clone()));
            self.host.profile_limits.entry((s_agent, s_profile.clone())).or_default().apply_event(&val);
            if val["status"] == "rejected" {
                self.quota_hit(s_agent, s_profile.as_deref(), cx);
            }
        }
        if let Event::Update(params) = &ev
            && params["update"]["sessionUpdate"] == "session_info_update"
            && let Some(limits) = crate::limits::parse_codex_rate_limits(&params["update"]["_meta"]["moe"]["codexRateLimits"])
            && let Some(s) = self.host.sessions.iter().find(|s| s.id == sid && s.agent == AgentKind::Codex)
        {
            let profile = s.profile_id.clone();
            self.host.profile_limits.entry((AgentKind::Codex, profile)).or_default().apply_live_codex(limits);
        }
        // Persistent permission rules answer before the mode or the user does.
        let rule_ctx = matches!(ev, Event::Permission { .. }).then(|| (self.host.perm_rules.clone(), self.project_of(sid).map_or_default(|p| p.display().to_string()), I18n::new(self.i18n.lang)));
        let is_permission = matches!(ev, Event::Permission { .. });
        let is_current = self.host.current == Some(sid);
        let is_stream_chunk = matches!(
            &ev,
            Event::Update(p) if matches!(p["update"]["sessionUpdate"].as_str(), Some("agent_message_chunk" | "agent_thought_chunk"))
        );
        let applied = self.host.apply_agent_event(sid, ev, |s, idx| {
            // Persistent rules answer before the session's mode does.
            rule_ctx.is_some_and(|(rules, project, i)| super::perm::rule_answer(s, idx, &rules, &project, &i)) || auto_answer(s, idx)
        });
        let retry_connect = match applied {
            Applied::Gone | Applied::Quiet => return,
            Applied::OrphanTurnEnd(r) => {
                self.turn_done(sid, Ok(r), cx);
                return;
            }
            Applied::Taken { retry_connect } => retry_connect,
        };
        if retry_connect {
            tracing::info!(sid, "agent died while connecting with a message waiting; connecting once more");
            // send_queued reconnects through the normal path (sleep and steer guards included) and keeps the order.
            self.send_queued(sid, cx);
        }
        // FSD: a prompt still open after the rules and the mode went to the council (#152).
        if is_permission
            && let Some(idx) = self.host.sessions.iter().find(|s| s.id == sid).and_then(|s| s.t.items.len().checked_sub(1))
        {
            self.council_permission(sid, idx, cx);
        }
        // Work the agent does on its own (a background task woke it) counts as activity.
        if let Some(s) = self.session_mut(sid)
            && s.t.awake.is_some()
        {
            s.last_activity = std::time::SystemTime::now();
        }
        self.ensure_ticking(cx);
        // The host path (ADR 0049, 1.6): what the fold just changed reaches the client mirror as events.
        if super::read::host_sessions_enabled() {
            self.sync_session_mirror(cx);
        }
        if is_stream_chunk {
            if is_current {
                self.schedule_notify();
            }
        } else {
            cx.notify();
        }
    }

    /// Fires a silent `/compact` while a Claude session is idle (just before the 1h prompt cache expires).
    pub fn start_idle_compaction(&mut self, sid: u64, cx: &mut Context<Self>) {
        let asleep = self.sleeping_until(sid).is_some();
        let Some(s) = self.session_mut(sid) else { return };
        if !idle_compact_allowed(s.running, s.connecting, s.client.is_some() && s.acp_id.is_some(), s.idle_compacting, asleep) {
            return;
        }
        tracing::info!(sid, key = %s.key, "starting idle compaction before prompt cache expires");
        s.idle_compacting = true;
        if s.idle_compacted_at != Some(s.last_activity) {
            s.idle_compact_failures = 0;
            s.idle_compact_failed_at = None;
        }
        s.idle_compacted_at = Some(s.last_activity);
        if !s.t.items.iter().rev().take(3).any(|it| matches!(it, Item::Compact { done: false, .. })) {
            s.t.items.push(Item::Compact { done: false, from: 0, to: None, idle: true });
        }
        self.send_blocks(sid, vec![json!({"type": "text", "text": "/compact"})], cx);
        cx.notify();
    }

    pub(super) fn turn_done(&mut self, sid: u64, r: Result<Value, moe_acp::AcpError>, cx: &mut Context<Self>) {
        // The agent's late reply to a turn cancel_turn already closed locally.
        if self.host.sessions.iter().any(|s| s.id == sid && !s.running && s.turn_started.is_none()) {
            tracing::debug!(sid, "late end of a turn already closed");
            return;
        }
        // Codex puts a plan-limit error on its terminal result so holder replay handles it too.
        let quota_reported_at = r.as_ref().ok().and_then(|result| result["_meta"]["moe"]["quotaError"]["reportedAt"].as_i64()).filter(|t| *t > 0);
        let send_queued = !matches!(r, Err(moe_acp::AcpError::ModelChoice { .. }));
        let r = r.map_err(|error| error.to_string()).and_then(|result| match result["_meta"]["moe"]["quotaError"]["message"].as_str() {
            Some(error) => Err(error.to_string()),
            None => Ok(result),
        });
        let was_idle_compact = self.host.sessions.iter().any(|s| s.id == sid && s.idle_compacting);
        // Coordinator/worker bookkeeping once this turn is fully recorded.
        let me = cx.entity();
        // The user's queued message first, then coordinator notes (they wait for an idle session).
        let me2 = me.clone();
        let me3 = me.clone();
        if send_queued {
            cx.defer(move |cx| me2.update(cx, |this, cx| this.send_queued(sid, cx)));
        }
        if !was_idle_compact {
            cx.defer(move |cx| me.update(cx, |this, cx| this.orchestra_turn_end(sid, cx)));
        }
        let mut cancelled_steer = false;
        let Some(s) = self.session_mut(sid) else { return };
        s.running = false;
        s.applying_model = false;
        s.idle_compacting = false;
        // The agent answered, so a later death earns a fresh retry.
        s.connect_retried &= r.is_err();
        if s.agent == AgentKind::Claude && r.as_ref().is_ok_and(|v| v["stopReason"] == "cancelled") {
            s.queued.retain(|m| !m.steering);
            cancelled_steer = true;
        }
        if !was_idle_compact {
            s.last_activity = std::time::SystemTime::now();
        }
        let s = if cancelled_steer {
            self.persist_pending();
            let Some(s) = self.session_mut(sid) else { return };
            s
        } else {
            s
        };
        s.failed = !was_idle_compact && r.is_err();
        let secs = s.turn_started.take().map_or(0, |t| t.elapsed().as_secs());
        // The card's active agent time: worker and reviewer turns only (failed ones too: the agent worked).
        if !was_idle_compact && matches!(s.role.as_str(), "worker" | "reviewer")
            && let Some(card) = s.card_id {
                crate::store::send("agent_secs", move |db| db.add_agent_secs(card, secs as i64));
            }
        if was_idle_compact {
            // Drop any dangling in-progress idle compaction spinner if compact_boundary never came.
            s.t.items.retain(|it| !matches!(it, Item::Compact { done: false, idle: true, .. }));
            if let Err(e) = &r {
                s.idle_compact_failures = s.idle_compact_failures.saturating_add(1);
                s.idle_compact_failed_at = Some(std::time::SystemTime::now());
                tracing::warn!(sid, error = %e, failures = s.idle_compact_failures, "idle compaction failed; one retry after the backoff");
            } else {
                s.idle_compact_failures = 0;
                s.idle_compact_failed_at = None;
            }
            self.save(sid);
            // Notices that arrived during the compaction wait, and finished workers, are handled now.
            cx.defer(move |cx| me3.update(cx, |this, cx| this.orchestra_compaction_end(sid, cx)));
            cx.notify();
            return;
        }
        let resp = match r {
            Ok(v) => v,
            Err(msg) => {
                tracing::error!(sid, error = %msg, "prompt failed");
                s.t.items.push(Item::Error { text: msg.clone() });
                self.turn_failed(sid, &msg, quota_reported_at, cx);
                self.save(sid);
                cx.notify();
                return;
            }
        };
        // Claude reports "You've hit your 5-hour limit" as an error update on a turn that still ends Ok.
        let limit_text = match s.t.items.last() {
            Some(Item::Error { text }) if moe_core::sleep::is_plan_limit(text) => Some(text.clone()),
            _ => None,
        };
        s.sleep_cut = false;
        let stop = s.t.end_turn(&resp, secs);
        let cwd = s.cwd.clone();
        if let Some(text) = limit_text {
            self.turn_failed(sid, &text, None, cx);
        } else if !self.host.sleeps.is_empty() {
            self.save_cuts();
        }
        self.save(sid);
        self.refresh_git(cwd, cx);
        let Some(s) = self.session_mut(sid) else { return };
        if s.level == Level::Off {
            let ev = wit::Event::TurnEnd(wit::TurnEnd { session: wit_session(s), decision: wit::Decision::Off, detail: None });
            self.host.plugins.emit(ev);
            cx.notify();
            return;
        }
        let decision = orchestrator::decide(&s.t, &stop, s.level, s.rounds);
        let asleep = self.sleeping_until(sid).is_some();
        let Some(s) = self.session_mut(sid) else { return };
        // A message the user queued takes the next turn instead of an automatic continue.
        let auto = auto_continue_allowed(matches!(decision, Decision::Continue(_)), s.level.max_rounds() > s.rounds, !s.queue.is_empty() || !s.queued.is_empty(), asleep);
        let prompt = match &decision {
            Decision::Continue(n) if auto => Some(n.prompt()),
            _ => None,
        };
        let (kind, detail) = wit_decision(&decision);
        let ev = wit::Event::TurnEnd(wit::TurnEnd { session: wit_session(s), decision: kind, detail });
        self.host.plugins.emit(ev);
        let Some(s) = self.session_mut(sid) else { return };
        // "Done" adds nothing the agent's own last message doesn't already say.
        let at_limit = matches!(decision, Decision::Stop { reason: orchestrator::StopWhy::RoundLimit });
        if decision != Decision::Done {
            s.t.items.push(Item::Orchestrator { decision, sent: prompt.is_some() });
        }
        if at_limit {
            self.round_limit_question(sid, cx);
        }
        let Some(s) = self.session_mut(sid) else { return };
        if let Some(p) = prompt {
            s.rounds += 1;
            self.send_blocks(sid, vec![json!({"type": "text", "text": p})], cx);
        }
        cx.notify();
    }
}
