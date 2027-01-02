//! Reaching an agent and hearing from it, the host's half (card #450; ADR 0003, 0031, 0033, 0042). Whether a session may
//! connect, the reattach after a restart, what an opened session or an agent event does to the session: all on `Host`,
//! with no GPUI. Every callback of a connection is scoped to the generation that started it: `is_current` decides, and
//! a superseded connection changes nothing.

use std::sync::Arc;
use std::time::Instant;

use moe_acp::{AcpError, AgentKind, Client, Event};
use moe_core::{Decision, Item};
use serde_json::Value;

use crate::edit::{ConnectStart, Edited, SessionEdit};
use crate::host::Host;
use crate::session::{ModelOpt, Session, is_placeholder_models, parse_models};

/// How long an agent gets to answer `initialize`/`session/new` before the session fails and offers a retry.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
/// Agy may wait on a browser sign-in before it answers, so it gets longer.
const CONNECT_TIMEOUT_AUTH: std::time::Duration = std::time::Duration::from_secs(180);

pub fn connect_timeout(agent: AgentKind) -> std::time::Duration {
    if agent == AgentKind::Agy { CONNECT_TIMEOUT_AUTH } else { CONNECT_TIMEOUT }
}

/// The most events handed to the Host in one message.
const BATCH: usize = 256;

/// The events already waiting in `rx`, after `first`, in order (card #650). A batch ends after a permission request (the council reads the
/// transcript's last item right after it) and after the agent's exit.
pub fn drain_batch(first: Event, rx: &mut futures::channel::mpsc::UnboundedReceiver<Event>) -> Vec<Event> {
    let ends = |ev: &Event| matches!(ev, Event::Permission { .. } | Event::Exited(_));
    let mut batch = vec![first];
    while batch.len() < BATCH && !ends(&batch[batch.len() - 1]) {
        match rx.try_recv() {
            Ok(ev) => batch.push(ev),
            Err(_) => break,
        }
    }
    batch
}

pub fn is_current_connection(sessions: &crate::kept::Sessions, sid: u64, generation: u64) -> bool {
    sessions.iter().any(|s| s.id == sid && s.connection.is_current(generation))
}

/// What to do with a session that has to reach its agent (card #318). One rule for every sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ensure {
    /// Already attached: deliver now.
    Attach,
    /// A reattach or connect is in flight: keep the message in the pending queue; it flushes when that lands.
    Queue,
    /// Nothing alive and nothing in flight: start a fresh holder.
    Spawn,
}

/// Pure: an alive holder with a reattach in flight never spawns (that would kill the live agent).
pub fn decide(holder_alive: bool, reattach_in_flight: bool, connected: bool) -> Ensure {
    if connected {
        Ensure::Attach
    } else if reattach_in_flight {
        Ensure::Queue
    } else {
        let _ = holder_alive; // alive without a reattach: connect() clears a stale/dying holder as before.
        Ensure::Spawn
    }
}

/// An idle `/compact` is only sent to an idle, connected agent whose account is awake: while
/// asleep it would spend rounds against the limit.
pub fn idle_compact_allowed(running: bool, connecting: bool, has_agent: bool, compacting: bool, asleep: bool) -> bool {
    !running && !connecting && has_agent && !compacting && !asleep
}

/// The orchestrator continues a turn by itself only when nothing the user queued is waiting,
/// rounds are left and the account is awake.
pub fn auto_continue_allowed(is_continue: bool, rounds_left: bool, has_queued: bool, asleep: bool) -> bool {
    is_continue && rounds_left && !has_queued && !asleep
}

/// An agent that dies while connecting retries once when a prompt waits for it, and never on top of a failed open.
pub fn retry_connect_after_exit(was_connecting: bool, has_buffered: bool, already_retried: bool, open_failed: bool) -> bool {
    was_connecting && has_buffered && !already_retried && !open_failed
}

pub fn retry_after_exit(s: &Session, was_connecting: bool) -> bool {
    retry_connect_after_exit(was_connecting, !s.queue.is_empty() || s.compact_on_wake, s.connect_retried, s.failed)
}

/// What a reattach needs to attach: the holder's socket, where to replay from, and the connection it belongs to.
pub struct ReattachPlan {
    pub sock: std::path::PathBuf,
    pub from: u64,
    pub generation: u64,
    pub connection: crate::session::AgentConnection,
}

/// What an opened session means for the shell.
pub enum Opened {
    /// The session is gone (deleted while connecting).
    Gone,
    /// Connected. `discovered` are models to remember for the agent; the shell tells the plugins, saves, flushes the queue.
    Ready { discovered: Option<(AgentKind, Vec<ModelOpt>)> },
    /// Could not open: an error item is in the transcript, the queues must be persisted.
    Failed,
}

/// What an agent event asks of the shell after the session took it.
#[derive(Debug, PartialEq)]
pub enum Applied {
    /// The session is gone.
    Gone,
    /// Nothing more (a replay point, or output replayed on resume).
    Quiet,
    /// A turn that ended while Moe was away: finish it with this result.
    OrphanTurnEnd(Value),
    /// The session took the event. `retry_connect`: the agent died while connecting with a prompt waiting.
    Taken { retry_connect: bool },
}

impl Host {
    /// Whether a session about to connect may spawn a holder: not when it is connected or a reattach is in flight.
    pub fn connect_allowed(&self, sid: u64) -> bool {
        let Some(s) = self.session(sid) else { return true };
        if s.rewinding || s.moving.is_some() {
            return false;
        }
        let verdict = decide(moe_acp::hold::alive(&s.key), s.reattaching, s.client.is_some());
        if verdict != Ensure::Spawn {
            if s.reattaching {
                tracing::warn!(sid, key = %s.key, ?verdict, "refusing to spawn a holder: a reattach is in flight; the message stays queued");
            }
            return false;
        }
        true
    }

    /// The lists found at startup (Codex's cache, `agy models`): a list an agent already gave wins, and sessions still on the placeholder
    /// list take the new one (card #514).
    pub fn models_discovered(&mut self, found: Vec<(AgentKind, Vec<ModelOpt>)>) {
        for (agent, models) in found {
            self.discovered_models.entry(agent).or_insert_with(|| models.clone());
            for s in &mut self.sessions {
                if s.agent == agent && is_placeholder_models(&s.models) {
                    s.models = models.clone().into();
                }
            }
        }
    }

    /// The language changed: the Host's texts follow (one instance, built here, never per call).
    pub fn set_lang(&mut self, lang: moe_i18n::Lang) {
        if self.i18n.lang != lang {
            self.i18n = moe_i18n::I18n::new(lang);
        }
    }

    /// Connects a session to its agent (card #514), whole on the actor: marks it connecting, mints the token on moe-io, decides what the
    /// agent is told, starts the holder and opens the session off the actor, and decides the outcome back on it. A connection superseded
    /// meanwhile (stopped, migrated, reattached) changes nothing (ADR 0031/0033). The shell only flushes the queue and listens to the
    /// event stream of the connect that won (`Done::connected`).
    pub fn connect(&mut self, sid: u64) {
        let Some(key) = self.session(sid).map(|s| s.key.clone()) else { return };
        if !self.connect_allowed(sid) {
            return;
        }
        // Connecting from now on: sends queue while the token is minted.
        self.edit(sid, SessionEdit::SetConnecting(true));
        let Some(me) = self.mailbox.clone() else {
            self.edit(sid, SessionEdit::SetConnecting(false));
            return;
        };
        // Minted at the first connect and kept (a reattached agent still holds the one it started with): an insert on moe-io.
        self.runtime
            .spawn(async move {
                let token = crate::store::call("session token", move |db| db.ensure_session_token(&key, &moe_mcp::new_token())).await;
                me.post_named("connect_with_token", move |h| h.connect_with_token(sid, token));
            })
            .detach();
    }

    /// The MCP servers every agent of session `sid` is offered: the plugins', and Moe's own (the session's token).
    fn mcp_servers(&self, sid: u64, token: Option<String>) -> Vec<Value> {
        // A member of the council only reads: it has no server that could write, of anybody's (MOE-1590).
        let member = self.session(sid).is_some_and(|s| s.role == moe_core::MEMBER);
        let mut v = if member { vec![] } else { self.plugins.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).mcp_servers() };
        match moe_acp::app_exe::current() {
            Ok(exe) => {
                let key = self.session(sid).map_or_default(|s| s.key.clone());
                if let Some(token) = token {
                    let mut entry = moe_mcp::server_entry(&exe, &key, &token);
                    // Card #824: the run_task tool is offered only while its setting is on.
                    if crate::run_task::enabled()
                        && let Some(env) = entry["env"].as_array_mut()
                    {
                        env.push(serde_json::json!({"name": "MOE_RUN_TASK", "value": "1"}));
                    }
                    v.push(entry);
                } else {
                    tracing::warn!(sid, "no session token; sessions MCP not offered to this agent");
                }
            }
            Err(e) => {
                tracing::warn!(sid, error = %e, "sessions MCP not offered");
                // Say why the agent is without its Moe tools.
                self.park_ui_effect(crate::agent_event::UiEffect::NeedsYou { text: e.to_string() });
            }
        }
        v
    }

    /// Extra env vars for spawning an agent under `profile_id` (`CLAUDE_CONFIG_DIR` / `CODEX_HOME`).
    pub fn profile_env(&self, agent: AgentKind, profile_id: Option<&str>) -> Vec<(String, String)> {
        let Some(pid) = profile_id else { return vec![] };
        self.agent_profiles.iter().find(|p| p.id == pid && p.agent_kind() == Some(agent)).and_then(crate::accounts::AgentProfile::env_pair).into_iter().collect()
    }

    /// The token call landed: the session may be gone or connected meanwhile.
    pub fn connect_with_token(&mut self, sid: u64, token: Option<String>) {
        if self.session(sid).is_none() || !self.connect_allowed(sid) {
            self.edit(sid, SessionEdit::SetConnecting(false));
            return;
        }
        let Some(me) = self.mailbox.clone() else {
            self.edit(sid, SessionEdit::SetConnecting(false));
            return;
        };
        let mcp = self.mcp_servers(sid, token);
        let thinking = self.thinking_display.clone();
        let Some(Edited::Connect(ConnectStart { generation, connection, agent, cwd, profile_id })) = self.edit(sid, SessionEdit::BeginConnect) else { return };
        let mut extra_env = self.profile_env(agent, profile_id.as_deref());
        let card_of = |h: &Self| h.session(sid).filter(|s| matches!(s.role.as_str(), "worker" | "reviewer")).and_then(|s| s.card_id).and_then(|id| crate::store::read("session card", |db| db.card(id)));
        let worktree = card_of(self).filter(|_| self.session(sid).is_some_and(|s| s.worktree.as_deref() == Some(s.cwd.as_path()))).map(|c| (std::path::PathBuf::from(c.project), c.id));
        let worktree_project = worktree.as_ref().map(|(p, _)| p.clone());
        // Card #822: a worker or reviewer in a cargo worktree builds through the machine's heavy queue (the `cargo` shim first on PATH)
        // and its rustc jobs share the machine's jobserver; this does not depend on what the model chooses to run.
        if let Some((_, card)) = worktree.as_ref().filter(|_| cwd.join("Cargo.toml").is_file()) {
            extra_env.extend(crate::orchestra::heavy::agent_env(*card, &moe_acp::search_path()));
        }
        // Card #824: with run_task on, the agent's direct runs of a declared task are refused (Claude's Bash hook, the adapters'
        // permission path, and the cargo/npm shims first on PATH for every engine), and its project's tasks.toml is watched.
        extra_env.extend(crate::run_task::agent_env(&cwd, &extra_env, &moe_acp::search_path()));
        // Workers and reviewers of a card run lean unless the project opted out (ADR 0037); chat and coordinator keep the full config.
        let lean_project = card_of(self).filter(|_| agent == AgentKind::Claude).map(|c| std::path::PathBuf::from(c.project)).filter(|p| crate::orchestra::lean_agents(p));
        let keep = lean_project.as_deref().map_or_default(crate::orchestra::lean_keep);
        // The signature setting (card #496): the card's project when there is one, else the session's own folder.
        let signature_project = worktree_project.clone().unwrap_or_else(|| cwd.clone());
        let attribution = crate::attribution::effective(Some(&signature_project)).to_meta();
        // It reads and comments, and no server of the person's lets it do more (MOE-1590).
        let member = self.session(sid).is_some_and(|s| s.role == moe_core::MEMBER);
        let Some(Edited::Meta(m)) = self.edit(sid, SessionEdit::ConnectMeta) else { return };
        // Only the script holds a contract.
        let held = m.contract.is_some() && (m.resume.is_none() || crate::script_only::changes(agent));
        let script = held || crate::script_only::of(&m.key, m.resume.is_none());
        if script {
            crate::script_only::keep(&m.key, true);
        }
        let meta = serde_json::json!({"model": m.model, "effort": m.effort, "thinking": thinking, "resume": m.resume, "permission_mode": m.perm_mode, "lean": lean_project.is_some(), "keep_mcp": keep, "alone": member, "attribution": attribution, "script": script, "talks": m.talks, "contract": m.contract, "commits": m.commits});
        let key = m.key;
        let (tx, rx) = futures::channel::mpsc::unbounded::<Event>();
        let runtime = self.runtime.executor();
        #[cfg(any(test, feature = "test-support"))]
        let fake_agent = self.agent_command.clone();
        self.runtime
            .spawn(async move {
                // The agent runs under its own detached `moe hold`, so it outlives this app (restart, update, crash); events reach us through the holder's socket.
                let (k, c2, env_hold) = (key.clone(), cwd.clone(), extra_env.clone());
                let held = smol::unblock(move || {
                    connection.with_holder(generation, || {
                        if let Some((project, card)) = worktree {
                            crate::orchestra::restore_session_worktree(&project, card, &c2).map_err(AcpError::Hold)?;
                        }
                        #[cfg(any(test, feature = "test-support"))]
                        if let Some(fake) = fake_agent {
                            // A test's agent, started in place of the holder: the same client and the same event stream the connect uses below.
                            let (etx, erx) = futures::channel::mpsc::unbounded::<Event>();
                            return Client::spawn_command_with_env(&fake.bin, &fake.args, &c2, etx, &env_hold).map(|c| (c, erx));
                        }
                        moe_acp::hold::spawn_with_env(&k, agent, &c2, &env_hold).inspect(|_| moe_acp::hold::note_version(&k, moe_core::version::full())).and_then(|sock| Client::attach(&sock, 0))
                    })
                })
                .await;
                // Superseded before the holder started: whoever took over owns the state.
                let Some(held) = held else { return };
                if !current_on(&me, sid, generation).await {
                    return;
                }
                let client = match held {
                    Ok((c, mut events)) => {
                        let fwd = tx.clone();
                        runtime
                            .spawn(async move {
                                use futures::StreamExt as _;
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
                        let cwd = cwd.clone();
                        smol::unblock(move || Client::spawn_with_env(agent, &cwd, tx, &extra_env)).await
                    }
                };
                let opened = async {
                    let c = client?;
                    let (id, result) = c.open_session_within(connect_timeout(agent), &cwd, mcp, meta).await?;
                    Ok::<_, AcpError>((c, id, result))
                }
                .await;
                me.post_named("connect_landed", move |h| h.connect_landed(sid, generation, opened, rx));
            })
            .detach();
    }

    /// The open answered. A connection that is no longer current changes nothing; otherwise the session takes the result, plugins hear
    /// of it, it is saved (the acp id is the resume token: a crash before the first turn would lose it) and the shell is told.
    pub fn connect_landed(&mut self, sid: u64, generation: u64, opened: Result<(Arc<Client>, String, Value), AcpError>, events: futures::channel::mpsc::UnboundedReceiver<Event>) {
        if !is_current_connection(&self.sessions, sid, generation) {
            return;
        }
        let hint = self.i18n.t("connect-hint");
        match self.apply_opened(sid, opened, &hint) {
            Opened::Gone => {}
            Opened::Ready { .. } => {
                // Plugins (e.g. Backboard) hear about it; they never block the chat.
                if let Some(s) = self.session(sid) {
                    self.plugins.emit(moe_plugins::wit::Event::SessionStart(crate::plugin_glue::wit_session(s)));
                }
                self.save(sid);
                // It may have changed since this connection began.
                self.tell_contract(sid);
                self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).connected.push(crate::work::Connected { sid, generation, events });
                self.changes.notify(crate::host::Change::Done);
                // What queued while the agent connected (a worker's brief, a message sent meanwhile) goes out now, once, here and nowhere else
                // (card #534): the daemon has no window to do it.
                self.send_queued(sid);
            }
            Opened::Failed => self.persist_pending(),
        }
    }

    /// After a restart: marks a session with a live holder as reattaching and returns what to attach. `None` when it
    /// has nothing to reattach to (no transcript yet, already connected, no agent session, no holder).
    pub fn begin_reattach(&mut self, sid: u64) -> Option<ReattachPlan> {
        let s = self.session_mut(sid)?;
        // One attach per session (card #565): the launch's resume and a transcript load both ask, and a second attach would replace the
        // first one's connection while its replay is still arriving. `reattaching` is the guard: set here, cleared when the attach lands (ADR 0033).
        if s.moving.is_some() || s.reattaching || !s.transcript_loaded || s.client.is_some() || s.acp_id.is_none() || !moe_acp::hold::alive(&s.key) {
            return None;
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
        Some(ReattachPlan { sock, from, generation, connection })
    }

    /// After a restart (card #508): marks the session reattaching, attaches off the actor and decides the outcome back on it. A
    /// connection that was superseded meanwhile (stopped, migrated) changes nothing and parks nothing. The shell only listens to
    /// the event stream of the attach that won, and flushes what queued while it was in flight.
    pub fn reattach(&mut self, sid: u64) {
        let Some(ReattachPlan { sock, from, generation, connection }) = self.begin_reattach(sid) else { return self.say_cut(sid) };
        let Some(me) = self.mailbox.clone() else {
            self.reattach_superseded(sid, generation);
            return;
        };
        self.runtime
            .spawn(async move {
                let attached = smol::unblock(move || connection.with_holder(generation, || Client::attach(&sock, from))).await;
                me.post_named("reattach_landed", move |h| h.reattach_landed(sid, generation, attached));
            })
            .detach();
    }

    /// The agent of a message nobody answered is gone, with the computer or by a fall: said once, where the answer would be (MOE-1555).
    fn say_cut(&mut self, sid: u64) {
        let text = self.i18n.t("turn-cut");
        let Some(s) = self.session_mut(sid) else { return };
        let busy = s.client.is_some() || s.reattaching || s.connecting || s.running;
        if busy || !s.transcript_loaded || s.acp_id.is_none() || !s.t.awaiting_turn_end() {
            return;
        }
        tracing::warn!(sid, "a turn was cut: its agent is gone");
        s.t.items.push(Item::Error { text });
        s.acp_id = None;
        self.save(sid);
    }

    /// The attach answered. `None`: the connection was no longer current when the attach would have started.
    pub fn reattach_landed(&mut self, sid: u64, generation: u64, attached: Option<Result<(Arc<Client>, futures::channel::mpsc::UnboundedReceiver<Event>), AcpError>>) {
        let events = match attached {
            None => {
                self.reattach_superseded(sid, generation);
                return;
            }
            Some(Ok((client, rx))) => {
                if !self.reattached(sid, generation, client) {
                    return;
                }
                Some(rx)
            }
            Some(Err(e)) => {
                tracing::warn!(sid, error = %e, "reattach failed");
                if !self.reattach_failed(sid, generation) {
                    return;
                }
                None
            }
        };
        self.tell_contract(sid);
        self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).reattached.push(crate::work::Reattached { sid, generation, events });
        self.changes.notify(crate::host::Change::Done);
        self.send_queued(sid);
    }

    /// The attach was superseded (stopped, migrated): whoever took over owns the state; just do not stay stuck.
    pub fn reattach_superseded(&mut self, sid: u64, generation: u64) {
        if let Some(s) = self.session_mut(sid).filter(|s| s.connection.is_current(generation)) {
            s.reattaching = false;
        }
    }

    /// The attach worked. False when the connection is no longer the current one (drop the events).
    pub fn reattached(&mut self, sid: u64, generation: u64, client: Arc<Client>) -> bool {
        let Some(s) = self.session_mut(sid).filter(|s| s.connection.is_current(generation)) else { return false };
        s.client = Some(client);
        s.reattaching = false;
        s.choice_dirty |= s.agent == AgentKind::Agy;
        let from = moe_acp::hold::started_by(&s.key);
        s.agent_from = (from.as_deref() != Some(moe_core::version::full())).then(|| from.unwrap_or_default());
        true
    }

    /// The attach failed: the session is idle and without an agent session; the queue flushes (and reconnects).
    pub fn reattach_failed(&mut self, sid: u64, generation: u64) -> bool {
        let Some(s) = self.session_mut(sid).filter(|s| s.connection.is_current(generation)) else { return false };
        s.running = false;
        s.reattaching = false;
        s.idle_compacting = false;
        s.acp_id = None;
        true
    }

    /// A new session opened (or did not); `hint` is the text that follows an error.
    pub fn apply_opened(&mut self, sid: u64, opened: Result<(Arc<Client>, String, Value), AcpError>, hint: &str) -> Opened {
        let Some(s) = self.session_mut(sid) else { return Opened::Gone };
        s.connecting = false;
        match opened {
            Ok((c, id, result)) => {
                tracing::info!(sid, acp = %id, "session open");
                let (models, current) = parse_models(&result);
                let agent = s.agent;
                if !models.is_empty() {
                    s.models = models.clone().into();
                }
                if agent == AgentKind::Agy {
                    s.choice_dirty = s.model.is_some() && s.model != current;
                }
                if s.model.is_none() {
                    s.model = current;
                }
                s.client = Some(c);
                s.agent_from = None;
                s.acp_id = Some(id);
                let discovered = (!is_placeholder_models(&models)).then_some((agent, models));
                // The picker's list for this engine is the one the agent just gave (card #514: the Host owns it, the snapshot publishes it).
                if let Some((agent, models)) = &discovered {
                    self.discovered_models.insert(*agent, models.clone());
                }
                Opened::Ready { discovered }
            }
            Err(e) => {
                tracing::error!(sid, error = %e, "could not open session");
                s.failed = true;
                s.connect_retried = false;
                // The prompt that triggered the connect stays buffered: the next send reconnects and delivers it.
                s.t.items.push(Item::Error { text: format!("{e}\n{hint}") });
                Opened::Failed
            }
        }
    }

    /// What an agent event does to its session. `answer` is asked first about a permission request (the shell's
    /// persistent rules, then the session's mode) and says whether it answered. Returns what the shell must do next.
    pub fn apply_agent_event(&mut self, sid: u64, ev: Event, answer: impl FnOnce(&mut Session, usize) -> bool) -> Applied {
        let Some(s) = self.session_mut(sid) else { return Applied::Gone };
        // The replay point moves only once the transcript has applied everything before it.
        if let Event::Seq(n) = ev {
            s.last_seq = n;
            return Applied::Quiet;
        }
        let mut retry_connect = false;
        let mut late_answer = false;
        let mut ended = None;
        match ev {
            Event::Seq(_) => {}
            Event::Update(params) => {
                let update = &params["update"];
                if update["sessionUpdate"] == "_moe_steer_taken"
                    && let Some(mid) = update["messageId"].as_u64()
                {
                    s.accept_steer(mid);
                } else {
                    // A chunk of the answer after its turn already ended: nothing else will save it (card #574).
                    late_answer = update["sessionUpdate"] == "agent_message_chunk" && matches!(s.t.items.last(), Some(Item::TurnEnd { .. } | Item::Orchestrator { decision: Decision::Done, .. }));
                    s.t.apply(&params);
                    ended = s.step_ended(update);
                    if s.keeps_own_title()
                        && !s.title.is_empty()
                        && let Some(said) = s.t.title.take()
                    {
                        s.is_about(&said);
                    }
                }
            }
            // A prompt sent before a restart finished while Moe was away.
            Event::Orphan(v) => {
                if s.running
                    && let Some(r) = v.get("result").filter(|r| r.get("stopReason").is_some()).cloned()
                {
                    tracing::info!(sid, "turn that ended while Moe was away");
                    return Applied::OrphanTurnEnd(r);
                }
                tracing::debug!(sid, ?v, "orphan response ignored");
            }
            Event::Permission { id, params } => {
                s.t.push_permission(id.clone(), &params);
                let last = s.t.items.len() - 1;
                if answer(s, last) {
                    // answered by a persistent rule or by the session's permission mode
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
        if let Some(file) = ended {
            self.follow_step(sid, file);
        }
        if late_answer {
            self.save(sid);
        }
        Applied::Taken { retry_connect }
    }
}

/// Asks the actor whether `generation` is still the session's current connection (the off-actor half cannot look at the session itself).
async fn current_on(me: &crate::actor::HostHandle, sid: u64, generation: u64) -> bool {
    me.call_async("connect_current", move |h| is_current_connection(&h.sessions, sid, generation)).await.unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn session() -> Session {
        Session::new(1, AgentKind::Claude, ".".into(), moe_core::Level::Off)
    }

    fn host() -> Host {
        let mut h = Host::new();
        let mut s = session();
        s.key = "c450".into();
        h.sessions.push(s);
        h
    }

    fn buffer(s: &mut Session) {
        s.buffer_prompt(vec![json!({"type": "text", "text": "hi"})], false);
    }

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
        buffer(&mut s);
        assert_eq!(decide(true, s.reattaching, s.client.is_some()), Ensure::Queue);
        assert_eq!(s.queue.len(), 1);
        assert_eq!(decide(true, s.reattaching, s.client.is_some()), Ensure::Queue);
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

    #[test]
    fn retries_once_when_the_agent_dies_while_connecting_with_a_buffered_prompt() {
        assert!(retry_connect_after_exit(true, true, false, false));
        assert!(!retry_connect_after_exit(true, true, true, false));
        assert!(!retry_connect_after_exit(true, false, false, false));
        assert!(!retry_connect_after_exit(true, true, false, true), "no retry on top of a failed open");
    }

    #[test]
    fn exit_rules_for_a_session() {
        let mut s = session();
        buffer(&mut s);
        assert!(retry_after_exit(&s, true));
        assert!(!retry_after_exit(&s, false), "outside a connect never");
        s.connect_retried = true;
        assert!(!retry_after_exit(&s, true), "once only");
        s.connect_retried = false;
        s.failed = true;
        assert!(!retry_after_exit(&s, true), "not after a failed open");
        assert!(!retry_after_exit(&session(), true), "queued notes alone do not retry");
    }

    /// ADR 0042: a reattach needs a loaded transcript, an agent session and a live holder; without a holder it does nothing.
    #[test]
    fn a_reattach_needs_a_holder_and_a_loaded_transcript() {
        let mut h = host();
        assert!(h.begin_reattach(1).is_none(), "no agent session id yet");
        h.sessions[0].acp_id = Some("acp".into());
        assert!(h.begin_reattach(1).is_none(), "no holder is alive for this key");
        assert!(!h.sessions[0].reattaching);
        h.sessions[0].transcript_loaded = false;
        assert!(h.begin_reattach(1).is_none());
    }

    #[test]
    fn a_turn_whose_agent_is_gone_is_said_once() {
        let mut h = host();
        h.sessions[0].transcript_loaded = true;
        let said = |h: &Host| h.sessions[0].t.items.iter().filter(|i| matches!(i, Item::Error { .. })).count();
        h.reattach(1);
        h.sessions[0].t.push_user("oi".into(), vec![]);
        h.reattach(1);
        assert_eq!(said(&h), 0, "no agent ever had it");
        h.sessions[0].acp_id = Some("acp".into());
        h.reattach(1);
        h.reattach(1);
        assert_eq!(said(&h), 1);
        assert!(!h.sessions[0].t.awaiting_turn_end());
    }

    /// ADR 0031/0033: the callbacks of a replaced connection change nothing.
    #[test]
    fn reattach_callbacks_of_a_superseded_connection_are_ignored() {
        let mut h = host();
        h.sessions[0].reattaching = true;
        let old = h.sessions[0].connection.generation();
        h.sessions[0].connection.advance();
        h.reattach_superseded(1, old);
        assert!(h.sessions[0].reattaching, "someone else owns the state now");
        h.sessions[0].acp_id = Some("a".into());
        h.sessions[0].running = true;
        h.reattach_failed(1, old);
        assert!(h.sessions[0].running && h.sessions[0].acp_id.is_some());
        let now = h.sessions[0].connection.generation();
        h.reattach_failed(1, now);
        assert!(!h.sessions[0].running && !h.sessions[0].reattaching && h.sessions[0].acp_id.is_none());
        assert!(!is_current_connection(&h.sessions, 1, old));
        assert!(is_current_connection(&h.sessions, 1, now));
    }

    #[test]
    fn a_failed_open_keeps_the_prompt_and_says_why() {
        let mut h = host();
        h.sessions[0].connecting = true;
        buffer(&mut h.sessions[0]);
        assert!(matches!(h.apply_opened(1, Err(AcpError::Exited), "try again"), Opened::Failed));
        let s = &h.sessions[0];
        assert!(s.failed && !s.connecting && !s.connect_retried);
        assert_eq!(s.queue.len(), 1, "the next send reconnects and delivers it");
        assert!(matches!(s.t.items.last(), Some(Item::Error { text }) if text.ends_with("try again")));
        assert!(matches!(h.apply_opened(9, Err(AcpError::Exited), ""), Opened::Gone));
    }

    #[test]
    fn events_move_the_replay_point_and_reach_only_their_session() {
        let mut h = host();
        let none = |_: &mut Session, _| false;
        assert_eq!(h.apply_agent_event(1, Event::Seq(7), none), Applied::Quiet);
        assert_eq!(h.sessions[0].last_seq, 7);
        let chunk = || Event::Update(json!({"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "new"}}}));
        assert_eq!(h.apply_agent_event(1, chunk(), none), Applied::Taken { retry_connect: false });
        assert_eq!(h.sessions[0].t.items.len(), 1);
        assert_eq!(h.apply_agent_event(9, chunk(), none), Applied::Gone);
    }

    /// Card #574: the rest of an answer that arrives after the turn's end joins the answer and is written at once.
    #[test]
    fn a_late_chunk_joins_the_answer_and_the_session_is_saved() {
        crate::store::chunked_for_tests();
        let mut h = host();
        h.sessions[0].key = "c574-late".into();
        h.sessions[0].transcript_loaded = true;
        let none = |_: &mut Session, _| false;
        let chunk = |t: &str| json!({"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": t}}});
        h.apply_agent_event(1, Event::Update(chunk("| a |\n|---|\n|")), none);
        h.sessions[0].t.items.push(Item::TurnEnd { secs: 1, stop: "end_turn".into() });
        h.save(1);
        let key = h.sessions[0].key.clone();
        assert!(crate::store::items_in_sync(&key, &h.sessions[0].t), "saved at the turn's end");
        h.apply_agent_event(1, Event::Update(chunk(" 1 |")), none);
        let items = &h.sessions[0].t.items;
        assert!(matches!(&items[0], Item::Agent { text, .. } if text == "| a |\n|---|\n| 1 |") && matches!(items[1], Item::TurnEnd { .. }) && items.len() == 2);
        assert!(crate::store::items_in_sync(&key, &h.sessions[0].t), "the late chunk was sent to the writer");
        // Mid-turn chunks are not saved one by one.
        h.sessions[0].t.items.push(Item::User { text: "q".into(), images: vec![], files: vec![], at: 0, system: None });
        h.apply_agent_event(1, Event::Update(chunk("x")), none);
        assert!(!crate::store::items_in_sync(&key, &h.sessions[0].t));
    }

    #[test]
    fn an_exit_while_connecting_with_a_prompt_retries_once() {
        let mut h = host();
        h.sessions[0].connecting = true;
        buffer(&mut h.sessions[0]);
        let none = |_: &mut Session, _| false;
        assert_eq!(h.apply_agent_event(1, Event::Exited(String::new()), none), Applied::Taken { retry_connect: true });
        assert!(h.sessions[0].connect_retried && !h.sessions[0].connecting);
        h.sessions[0].connecting = true;
        assert_eq!(h.apply_agent_event(1, Event::Exited(String::new()), none), Applied::Taken { retry_connect: false });
    }

    #[test]
    fn a_turn_that_ended_while_moe_was_away_is_handed_back() {
        let mut h = host();
        h.sessions[0].running = true;
        let orphan = json!({"result": {"stopReason": "end_turn"}});
        let got = h.apply_agent_event(1, Event::Orphan(orphan), |_, _| false);
        assert_eq!(got, Applied::OrphanTurnEnd(json!({"stopReason": "end_turn"})));
        h.sessions[0].running = false;
        assert_eq!(h.apply_agent_event(1, Event::Orphan(json!({"result": {"stopReason": "end_turn"}})), |_, _| false), Applied::Taken { retry_connect: false });
    }
}

#[cfg(test)]
mod batch_tests {
    use super::*;
    use futures::channel::mpsc;

    fn chunk(i: usize) -> Event {
        Event::Update(serde_json::json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": i.to_string()}}}))
    }

    /// Card #650: 500 chunks already queued reach the Host in a few messages, in order, and a permission request ends its batch.
    #[test]
    fn queued_chunks_are_drained_in_few_ordered_batches() {
        let (tx, mut rx) = mpsc::unbounded();
        for i in 0..500 {
            tx.unbounded_send(chunk(i)).unwrap();
        }
        tx.unbounded_send(Event::Permission { id: serde_json::json!(1), params: serde_json::json!({}) }).unwrap();
        tx.unbounded_send(chunk(501)).unwrap();
        let (mut batches, mut seen) = (0, Vec::new());
        while let Ok(first) = rx.try_recv() {
            let batch = drain_batch(first, &mut rx);
            assert!(batch.len() <= BATCH);
            batches += 1;
            seen.extend(batch);
        }
        assert!(batches <= 4, "{batches} messages");
        assert_eq!(seen.len(), 502);
        assert!(matches!(seen[500], Event::Permission { .. }));
        assert!(matches!(&seen[501], Event::Update(p) if p["update"]["content"]["text"] == "501"));
    }
}
