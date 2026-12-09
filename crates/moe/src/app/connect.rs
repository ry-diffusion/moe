use std::sync::Arc;
use std::time::Instant;

use futures::channel::mpsc;
use gpui::Context;
use moe_acp::{AgentKind, Client, Event};
use moe_core::orchestrator::{self, Decision};
use moe_plugins::wit;
use moe_core::{Item, Level};
use moe_i18n::I18n;
use serde_json::{Value, json};

use crate::session::parse_models;
use super::*;

/// How long an agent gets to answer `initialize`/`session/new` before the session fails and offers a retry.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
/// Agy may wait on a browser sign-in before it answers, so it gets longer.
const CONNECT_TIMEOUT_AUTH: std::time::Duration = std::time::Duration::from_secs(180);

fn connect_timeout(agent: AgentKind) -> std::time::Duration {
    if agent == AgentKind::Agy { CONNECT_TIMEOUT_AUTH } else { CONNECT_TIMEOUT }
}

pub(super) fn is_current_connection(sessions: &[Session], sid: u64, generation: u64) -> bool {
    sessions.iter().any(|s| s.id == sid && s.connection.is_current(generation))
}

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

/// What to do with a session that has to reach its agent (card #318). One rule for every sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ensure {
    /// Already attached: deliver now.
    Attach,
    /// A reattach or connect is in flight: keep the message in the pending queue; it flushes when that lands.
    Queue,
    /// Nothing alive and nothing in flight: start a fresh holder.
    Spawn,
}

/// Pure: an alive holder with a reattach in flight never spawns (that would kill the live agent).
pub(super) fn decide(holder_alive: bool, reattach_in_flight: bool, connected: bool) -> Ensure {
    if connected {
        Ensure::Attach
    } else if reattach_in_flight {
        Ensure::Queue
    } else {
        let _ = holder_alive; // alive without a reattach: connect() clears a stale/dying holder as before.
        Ensure::Spawn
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

    /// The verdict of `decide` for a session that is about to connect; logs a refused reattach.
    fn connect_allowed(&self, sid: u64) -> bool {
        if let Some(s) = self.host.sessions.iter().find(|s| s.id == sid) {
            let verdict = decide(moe_acp::hold::alive(&s.key), s.reattaching, s.client.is_some());
            if verdict != Ensure::Spawn {
                if s.reattaching {
                    tracing::warn!(sid, key = %s.key, ?verdict, "refusing to spawn a holder: a reattach is in flight; the message stays queued");
                }
                return false;
            }
        }
        true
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
        let Some(s) = self.session_mut(sid) else { return };
        if !s.transcript_loaded || s.client.is_some() || s.acp_id.is_none() || !moe_acp::hold::alive(&s.key) {
            return;
        }
        let generation = s.connection.advance();
        s.reattaching = true;
        let connection = s.connection.clone();
        let (sock, from) = (moe_acp::hold::sock_path(&s.key), s.last_seq);
        tracing::info!(sid, key = %s.key, from, "reattaching to held agent");
        // A prompt unanswered when saved: its end comes in the replay. Output saved after a turn
        // end (the agent woke on its own) is not a turn Moe sent, and nothing would ever end it.
        s.running = s.t.awaiting_turn_end();
        if s.running {
            s.turn_started = Some(Instant::now());
        }
        cx.spawn(async move |this, cx| {
            let attached = cx.background_executor().spawn(async move {
                connection.with_holder(generation, || Client::attach(&sock, from))
            }).await;
            let Some(attached) = attached else {
                // Superseded (stopped, migrated): whoever took over owns the state; just do not stay stuck.
                this.update(cx, |this, _| {
                    if let Some(s) = this.session_mut(sid).filter(|s| s.connection.is_current(generation)) {
                        s.reattaching = false;
                    }
                }).ok();
                return;
            };
            let rx = match attached {
                Ok((c, rx)) => {
                    let current = this.update(cx, |this, cx| {
                        let Some(s) = this.session_mut(sid).filter(|s| s.connection.is_current(generation)) else {
                            return false;
                        };
                        s.client = Some(c);
                        s.reattaching = false;
                        s.choice_dirty |= s.agent == AgentKind::Agy;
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
                        if let Some(s) = this.session_mut(sid).filter(|s| s.connection.is_current(generation)) {
                            s.running = false;
                            s.reattaching = false;
                            s.idle_compacting = false;
                            s.acp_id = None;
                        }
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
        let Some(s) = self.session_mut(sid) else { return };
        s.connecting = false;
        match opened {
            Ok((c, id, result)) => {
                tracing::info!(sid, acp = %id, "session open");
                let (models, current) = parse_models(&result);
                let agent = s.agent;
                if !models.is_empty() {
                    s.models.clone_from(&models);
                }
                if agent == AgentKind::Agy {
                    s.choice_dirty = s.model.is_some() && s.model != current;
                }
                if s.model.is_none() {
                    s.model = current;
                }
                if !crate::session::is_placeholder_models(&models) {
                    self.discovered_models.insert(agent, models);
                }
                let Some(s) = self.session_mut(sid) else { return };
                s.client = Some(c);
                s.acp_id = Some(id.clone());
                // Antigravity's own session id is its resume token.
                if s.agent == AgentKind::Agy {
                    s.t.resume = Some(id.clone());
                }
                // Plugins (e.g. Backboard) hear about it; they never block the chat.
                let ev = wit::Event::SessionStart(wit_session(s));
                self.host.plugins.emit(ev);
                // The acp id is the resume token: without a save a crash before the first turn ends loses it.
                self.save(sid);
                self.send_queued(sid, cx);
            }
            Err(e) => {
                tracing::error!(sid, error = %e, "could not open session");
                s.failed = true;
                s.connect_retried = false;
                // The prompt that triggered the connect stays buffered: the next send reconnects and delivers it.
                s.t.items.push(Item::Error { text: format!("{e}\n{hint}") });
                self.persist_pending();
            }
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
        let mut retry_connect = false;
        let Some(s) = self.session_mut(sid) else { return };
        // The replay point moves only once the transcript has applied everything before it.
        if let Event::Seq(n) = ev {
            s.last_seq = n;
            return;
        }
        if s.replaying && !matches!(ev, Event::Loaded | Event::Exited(_)) {
            return;
        }
        match ev {
            Event::Loaded => s.replaying = false,
            Event::Seq(_) => {}
            Event::Update(params) => {
                let update = &params["update"];
                if update["sessionUpdate"] == "_moe_steer_taken"
                    && let Some(mid) = update["messageId"].as_u64()
                {
                    s.accept_steer(mid);
                } else {
                    s.t.apply(&params);
                    if s.keeps_own_title() && !s.title.is_empty() {
                        s.t.title = None;
                    }
                }
            }
            // A prompt sent before a restart finished while Moe was away.
            Event::Orphan(v) => {
                if s.running
                    && let Some(r) = v.get("result").filter(|r| r.get("stopReason").is_some()).cloned()
                {
                    tracing::info!(sid, "turn that ended while Moe was away");
                    self.turn_done(sid, Ok(r), cx);
                    return;
                }
                tracing::debug!(sid, ?v, "orphan response ignored");
            }
            Event::Permission { id, params } => {
                s.t.push_permission(id.clone(), &params);
                let last = s.t.items.len() - 1;
                if rule_ctx.is_some_and(|(rules, project, i)| super::perm::rule_answer(s, last, &rules, &project, &i)) {
                    // answered by a persistent rule
                } else if auto_answer(s, last) {
                    // answered by the session's permission mode
                } else if s.level.auto_approve()
                    && let Some(Item::Permission(p)) = s.t.items.last_mut()
                    && p.questions.is_empty()
                    && let Some(o) = p.options.iter().find(|o| o.kind == "allow_once")
                {
                    tracing::info!(sid, title = %p.title, "ultra: auto-approved once");
                    if let Some(c) = &s.client {
                        c.respond(id, moe_acp::permission_selected(&o.id));
                    }
                    p.answer = Some(o.name.clone());
                }
            }
            // Only the connection ended (a newer attach, or Moe is going away): the agent lives on.
            Event::Exited(_) if s.client.as_ref().is_some_and(|_| moe_acp::hold::alive(&s.key)) && !s.connecting => {
                tracing::info!(sid, "detached from held agent; it keeps running");
                s.client = None;
            }
            Event::Exited(tail) => {
                tracing::warn!(sid, "agent process exited");
                let was_connecting = s.connecting;
                s.t.agent_exited();
                if s.turn_active() || !tail.is_empty() && s.client.is_some() {
                    let last = tail.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default().to_string();
                    s.t.items.push(Item::Error { text: format!("agent exited. {last}") });
                }
                s.client = None;
                s.acp_id = None;
                s.running = false;
                s.connecting = false;
                s.reattaching = false;
                s.idle_compacting = false;
                for message in &mut s.queued {
                    message.steering = false;
                    message.changing = false;
                }
                // Only an exit that hit a connect retries; an exit mid-turn or after a stop must not revive the session.
                retry_connect = retry_after_exit(s, was_connecting);
                s.connect_retried |= retry_connect;
            }
        }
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
                self.schedule_notify(cx);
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

/// An idle `/compact` is only sent to an idle, connected agent whose account is awake: while
/// asleep it would spend rounds against the limit.
pub(super) fn idle_compact_allowed(running: bool, connecting: bool, has_agent: bool, compacting: bool, asleep: bool) -> bool {
    !running && !connecting && has_agent && !compacting && !asleep
}

/// The orchestrator continues a turn by itself only when nothing the user queued is waiting,
/// rounds are left and the account is awake.
pub(super) fn auto_continue_allowed(is_continue: bool, rounds_left: bool, has_queued: bool, asleep: bool) -> bool {
    is_continue && rounds_left && !has_queued && !asleep
}

/// The agent died while connecting with a prompt buffered in `queue` (the one that
/// triggered the connect): it would sit there until an unrelated send. One retry only, so a
/// dying agent cannot loop; the prompt was never sent, so a retry cannot send it twice.
/// Not after a failed open: the error is already in the transcript and the next send
/// reconnects (events keep flowing after that Err, so an Exited can follow it). Not for an
/// exit outside a connect (mid-turn, after a stop): that must not revive the session.
pub(super) fn retry_connect_after_exit(was_connecting: bool, has_buffered: bool, already_retried: bool, open_failed: bool) -> bool {
    was_connecting && has_buffered && !already_retried && !open_failed
}

/// `was_connecting` is `connecting` as it was before the Exited reset.
fn retry_after_exit(s: &crate::session::Session, was_connecting: bool) -> bool {
    retry_connect_after_exit(was_connecting, !s.queue.is_empty(), s.connect_retried, s.failed)
}

#[cfg(test)]
mod tests {
    use super::{auto_continue_allowed, idle_compact_allowed, retry_after_exit, retry_connect_after_exit};
    use crate::session::Session;

    #[test]
    fn asleep_blocks_idle_compaction_and_auto_continue() {
        assert!(idle_compact_allowed(false, false, true, false, false));
        assert!(!idle_compact_allowed(false, false, true, false, true), "asleep: no /compact");
        assert!(!idle_compact_allowed(true, false, true, false, false));
        assert!(!idle_compact_allowed(false, false, false, false, false));
        assert!(auto_continue_allowed(true, true, false, false));
        assert!(!auto_continue_allowed(true, true, false, true), "asleep: no auto-continue");
        assert!(!auto_continue_allowed(true, true, true, false));
        assert!(!auto_continue_allowed(true, false, false, false));
        assert!(!auto_continue_allowed(false, true, false, false));
    }

    use super::{Ensure, decide};

    #[test]
    fn alive_holder_with_a_reattach_in_flight_never_spawns() {
        // `holder_alive` is an input by spec but does not change the verdict today: only an in-flight
        // reattach blocks a spawn, an alive holder alone still spawns (connect() clears a dying one).
        for connected in [false, true] {
            assert_ne!(decide(true, true, connected), Ensure::Spawn);
        }
        assert_eq!(decide(true, true, false), Ensure::Queue);
        assert_eq!(decide(false, true, false), Ensure::Queue);
        assert_eq!(decide(true, false, true), Ensure::Attach);
        // Characterization: nothing in flight and not connected spawns, alive or not.
        assert_eq!(decide(false, false, false), Ensure::Spawn);
        assert_eq!(decide(true, false, false), Ensure::Spawn);
    }

    /// Restart simulation: holder alive, reattach in flight, a notice arrives. It is verdict Queue
    /// (no spawn), stays in the pending queue and comes out exactly once after the reattach lands.
    #[test]
    fn notice_during_reattach_is_delivered_exactly_once_after_it_lands() {
        let mut s = session();
        s.reattaching = true;
        assert!(s.turn_active(), "reattaching counts as busy");
        assert!(s.flush_blocked(), "send_queued must hold back while the reattach is in flight");
        // What deliver_blocks does with no client: buffer, then ask the one rule.
        buffer(&mut s);
        assert_eq!(decide(true, s.reattaching, s.client.is_some()), Ensure::Queue);
        assert_eq!(s.queue.len(), 1);
        // Another trigger (nudge) while still in flight changes nothing.
        assert_eq!(decide(true, s.reattaching, s.client.is_some()), Ensure::Queue);
        // The reattach lands (reattach() clears the flag, then calls send_queued): the gate opens, the flush pops once.
        s.reattaching = false;
        assert!(!s.flush_blocked());
        assert!(s.queue.pop_front().is_some());
        assert!(s.queue.pop_front().is_none(), "no second delivery");
    }

    #[test]
    fn migrate_rewind_and_stop_clear_a_stuck_reattach() {
        let mut s = session();
        s.reattaching = true;
        s.connecting = true;
        s.reset_agent_link();
        assert!(!s.reattaching && !s.connecting && !s.flush_blocked());
        assert_eq!(decide(true, s.reattaching, false), Ensure::Spawn, "the session can reconnect again");
    }

    fn session() -> Session {
        Session::new(1, moe_acp::AgentKind::Claude, ".".into(), moe_core::Level::Off)
    }

    fn buffer(s: &mut Session) {
        s.buffer_prompt(vec![serde_json::json!({"type": "text", "text": "hi"})], false);
    }

    #[test]
    fn retries_once_when_the_agent_dies_while_connecting_with_a_buffered_prompt() {
        assert!(retry_connect_after_exit(true, true, false, false));
        assert!(!retry_connect_after_exit(true, true, true, false));
        assert!(!retry_connect_after_exit(true, false, false, false));
    }

    #[test]
    fn no_retry_on_top_of_a_failed_open() {
        assert!(!retry_connect_after_exit(true, true, false, true));
    }

    #[test]
    fn exit_while_connecting_with_a_buffered_prompt_retries() {
        let mut s = session();
        buffer(&mut s);
        assert!(retry_after_exit(&s, true));
    }

    #[test]
    fn exit_outside_a_connect_never_retries() {
        let mut s = session();
        buffer(&mut s);
        assert!(!retry_after_exit(&s, false));
    }

    #[test]
    fn queued_notes_alone_do_not_retry() {
        let s = session();
        assert!(!retry_after_exit(&s, true));
    }

    #[test]
    fn once_only_and_not_after_a_failed_open() {
        let mut s = session();
        buffer(&mut s);
        s.connect_retried = true;
        assert!(!retry_after_exit(&s, true));
        s.connect_retried = false;
        s.failed = true;
        assert!(!retry_after_exit(&s, true));
    }
}
