use std::path::PathBuf;
use std::time::Duration;

use futures::channel::mpsc;
use gpui::Context;
use moe_acp::AgentKind;
use moe_core::Item;
use serde_json::{Value, json};

use crate::session::{PendingMessage, Session};
use super::*;

/// (added, removed, files) of uncommitted work, untracked files counted as added lines.
/// Ends a session's agent for good (it would otherwise outlive Moe under its holder).
/// `stop_session`'s rule: a session may stop itself or one it started; a worker only itself.
/// A coordinator also stops the workers of its own project (Autopilot starts those, not it).
fn may_stop(caller: u64, role: &str, target: u64, target_parent: Option<u64>, same_project_worker: bool) -> Result<(), String> {
    if caller == target || (role != "worker" && target_parent == Some(caller)) || (role == "coordinator" && same_project_worker) {
        Ok(())
    } else {
        Err(format!("session {caller} may only stop itself{}", if role == "worker" { "" } else { " or sessions it started" }))
    }
}

/// Resolves a `session_id`: a key, or the aliases "orchestrator" (the caller's project coordinator)
/// and "parent" (the caller's parent). `live` is (numeric id, key, title) per session; an alias
/// resolves only when exactly one session fits. A numeric id is never acted on (it is renumbered
/// at every launch), but the error names the key when the number is a live session.
pub(super) fn resolve_target(v: &str, live: &[(u64, &str, &str)], orchestrators: &[u64], parent: Option<u64>) -> Result<u64, String> {
    if let Some((id, ..)) = live.iter().find(|(_, k, _)| *k == v) {
        return Ok(*id);
    }
    match v {
        "orchestrator" => match orchestrators {
            [id] => Ok(*id),
            [] => Err("no orchestrator: this project has none running (it is off or archived); address a session by its session_id from list_sessions".into()),
            _ => Err("\"orchestrator\" is ambiguous: this project has several orchestrators; use a session_id from list_sessions".into()),
        },
        "parent" => parent.filter(|p| live.iter().any(|(id, ..)| id == p)).ok_or_else(|| "no parent: this session was not started by another live session; use a session_id from list_sessions".into()),
        _ => Err(match v.parse::<u64>().ok().and_then(|n| live.iter().find(|(id, ..)| *id == n)) {
            Some((_, k, t)) => format!("numeric ids change when Moe restarts, so {v} is refused: use {k} ({t})"),
            None => format!("no session {v}: use a session_id from list_sessions, or \"orchestrator\" / \"parent\" (numeric ids change when Moe restarts)"),
        }),
    }
}

/// How `send_message` delivers to a session.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Delivery {
    /// Idle: a turn of its own.
    Send,
    /// Joins the running turn.
    Steer,
    /// Waits in `Session::queued` for the turn's end.
    Queue,
    /// Stops the running turn and goes first in the queue.
    Interrupt,
}

/// `send_message`'s choice by the target's state and the caller's `priority` (Claude Code's
/// `now`/`next`/`later`); `steers` is whether the agent can join a running turn.
fn delivery(running: bool, priority: &str, steers: bool) -> Result<Delivery, String> {
    Ok(match priority {
        "now" | "next" | "later" if !running => Delivery::Send,
        "now" => Delivery::Interrupt,
        "next" if steers => Delivery::Steer,
        "next" | "later" => Delivery::Queue,
        p => return Err(format!("priority must be now, next or later, not {p:?}")),
    })
}

impl Moe {
    // ---- sessions MCP -------------------------------------------------------

    pub(super) fn start_mcp_listener(&self, cx: &mut Context<Self>) {
        // Tests never bind (or replace) the real sessions socket.
        if cfg!(test) {
            return;
        }
        let (tx, mut rx) = mpsc::unbounded::<McpCall>();
        let path = moe_mcp::socket_path();
        if let Err(e) = moe_mcp::listen(&path, move |req, reply| {
            let _ = tx.unbounded_send(McpCall { req, reply });
        }) {
            tracing::error!(error = %e, path = %path.display(), "sessions MCP socket not available");
            return;
        }
        cx.spawn(async move |this, cx| {
            while let Some(call) = rx.next().await {
                // read_terminal can wait for new output: it waits on its own, so other calls go on.
                let wait = if call.req.tool == "read_terminal" { call.req.args["wait_for_output_ms"].as_u64().unwrap_or(0).min(30_000) } else { 0 };
                if wait > 0 {
                    cx.spawn({
                        let this = this.clone();
                        async move |cx| {
                            let tab = call.req.args["tab_id"].as_str().map(str::to_string);
                            let probe = |cx: &mut gpui::AsyncApp| this.update(cx, |this, _| this.term_probe(this.caller(&call.req), tab.as_deref())).ok().flatten();
                            let before = probe(cx);
                            let until = std::time::Instant::now() + Duration::from_millis(wait);
                            let mut waited = true;
                            while std::time::Instant::now() < until {
                                cx.background_executor().timer(Duration::from_millis(100)).await;
                                if probe(cx) != before {
                                    waited = false;
                                    break;
                                }
                            }
                            let r = this.update(cx, |this, cx| this.handle_mcp(&call.req, cx)).unwrap_or_else(|_| Err("moe is closing".into()));
                            let r = r.map(|t| if waited { format!("[waited {wait}ms: no new output]\n\n{t}") } else { t });
                            let _ = call.reply.send(r);
                        }
                    })
                    .detach();
                    continue;
                }
                match this.update(cx, |this, cx| this.handle_mcp_step(&call.req, cx)) {
                    Ok(McpStep::Now(r)) => {
                        let _ = call.reply.send(r);
                    }
                    // Slow reads run off the main thread; the reply goes out when the main-thread half is done.
                    Ok(McpStep::Background(work)) => {
                        let this = this.clone();
                        cx.spawn(async move |cx| {
                            let finish = cx.background_executor().spawn(async move { work() }).await;
                            let r = this.update(cx, |this, cx| finish(this, cx)).unwrap_or_else(|_| Err("moe is closing".into()));
                            let _ = call.reply.send(r);
                        })
                        .detach();
                    }
                    Ok(McpStep::Later(work)) => {
                        let this = this.clone();
                        cx.spawn(async move |cx| {
                            let start = cx.background_executor().spawn(async move { work() }).await;
                            let started = this.update(cx, |this, cx| start(this, cx)).unwrap_or_else(|_| Err("moe is closing".into()));
                            let r = match started {
                                Ok(rx) => rx.await.unwrap_or_else(|_| Err("moe is closing".into())),
                                Err(e) => Err(e),
                            };
                            let _ = call.reply.send(r);
                        })
                        .detach();
                    }
                    Err(_) => {
                        let _ = call.reply.send(Err("moe is closing".into()));
                    }
                }
            }
        })
        .detach();
    }

    /// A session as the protocol and the sessions MCP show it. `session_id` is its key: numeric ids are
    /// renumbered on every Moe launch, so an id held across a restart would name another session.
    pub(super) fn session_info(&self, s: &Session, cut: Option<usize>) -> moe_proto::SessionInfo {
        moe_proto::SessionInfo {
            session_id: s.key.clone(),
            title: s.display_title().to_string(),
            agent: s.agent.code().to_string(),
            cwd: s.cwd.display().to_string(),
            status: match s.status() {
                "connecting" => moe_proto::SessionStatus::Connecting,
                "running" => moe_proto::SessionStatus::Running,
                "idle" => moe_proto::SessionStatus::Idle,
                _ => moe_proto::SessionStatus::Closed,
            },
            parent: s.parent.and_then(|p| self.sessions.iter().find(|x| x.id == p)).map(|p| p.key.clone()),
            plan: s.t.plan().unwrap_or_default().iter().map(moe_proto::PlanStep::from).collect(),
            last_message: s.t.last_agent_text().map(|t| cut.map_or_else(|| t.to_string(), |n| cut_text(t, n))),
            turns: s.t.usage.turns,
            tokens: s.t.usage.tokens,
        }
    }

    pub(super) fn session_json(&self, s: &Session, cut: Option<usize>) -> Value {
        serde_json::to_value(self.session_info(s, cut)).unwrap_or(Value::Null)
    }

    /// Resolves a `session_id` (a key, or the aliases "orchestrator" and "parent" relative to `caller`) to a
    /// session. The one resolver of the sessions MCP and the in-process client.
    pub(super) fn resolve_session(&self, v: &str, caller: Option<u64>) -> Result<u64, String> {
        let me = caller.and_then(|c| self.sessions.iter().find(|s| s.id == c));
        let orchestrators: Vec<u64> = caller
            .and_then(|c| self.project_of(c))
            .map_or_default(|p| self.sessions.iter().filter(|s| s.role == "coordinator" && s.cwd == p && !s.archived).map(|s| s.id).collect());
        let live: Vec<(u64, &str, String)> = self.sessions.iter().map(|s| (s.id, s.key.as_str(), s.display_title().to_string())).collect();
        let live: Vec<(u64, &str, &str)> = live.iter().map(|(i, k, t)| (*i, *k, t.as_str())).collect();
        resolve_target(v, &live, &orchestrators, me.and_then(|m| m.parent))
    }

    /// `list_sessions`: the optional note ("3 of 9 sessions shown...") and the sessions. One entry in full
    /// (no note) when asked by `session_id`; otherwise the lean default (live + the caller's children).
    pub(super) fn list_sessions_data(&self, caller: Option<u64>, a: &ListArgs) -> Result<(Option<String>, Vec<Value>), String> {
        if let Some(key) = a.session_id {
            let id = self.resolve_session(key, caller)?;
            return Ok((None, vec![self.session_data(id)?]));
        }
        let rows: Vec<ListRow> = self.sessions.iter().map(|s| ListRow { status: s.status(), parent: s.parent, folder: s.folder(), cwd: s.cwd.display().to_string() }).collect();
        let q = ListQuery { all: a.all.unwrap_or(false), status: a.status, project: a.project };
        let picked = select_sessions(&rows, caller, &q);
        let total = rows.len();
        let list: Vec<Value> = picked.iter().map(|&i| self.session_json(&self.sessions[i], Some(LAST_MESSAGE_CUT))).collect();
        let note = if picked.len() < total && !q.all { format!("{} of {total} sessions shown (live ones and your children, last_message cut to {LAST_MESSAGE_CUT} chars); all:true lists every one, session_id gives one in full", picked.len()) } else { format!("{} sessions", picked.len()) };
        Ok((Some(note), list))
    }

    /// `get_session`: one session in full.
    pub(super) fn session_data(&self, id: u64) -> Result<Value, String> {
        let s = self.sessions.iter().find(|s| s.id == id).ok_or("no such session")?;
        Ok(self.session_json(s, None))
    }

    /// Who made an MCP call, proven by its token (see [`authenticate`]).
    fn authenticate_call(&self, req: &moe_mcp::Request) -> Caller {
        let sessions: Vec<(u64, &str, &str)> = self.sessions.iter().map(|s| (s.id, s.key.as_str(), s.role.as_str())).collect();
        let tokens = crate::store::read("session tokens", moe_db::Db::session_tokens);
        let c = authenticate_checked(&sessions, tokens.as_deref(), req.from.as_deref(), req.token.as_deref());
        if c.session.is_none() {
            tracing::warn!(tool = %req.tool, from = ?req.from, has_token = req.token.is_some(), "sessions MCP caller is not a proven session; limited to the untrusted role");
        }
        c
    }

    /// The session that made an MCP call, if it proved which one it is.
    pub fn caller(&self, req: &moe_mcp::Request) -> Option<u64> {
        self.authenticate_call(req).session
    }

    /// The tools whose answer needs git, `df` or file reads: they reply through [`McpStep::Background`].
    fn is_deferred_tool(tool: &str) -> bool {
        matches!(tool, "board_list" | "board_add" | "board_move" | "set_base_branch" | "adr" | "spawn_worker")
    }

    /// Entry of the sessions MCP: the slow tools hand their reads to the background executor,
    /// every other tool answers at once.
    fn handle_mcp_step(&mut self, req: &moe_mcp::Request, cx: &mut Context<Self>) -> McpStep {
        if !Self::is_deferred_tool(&req.tool) {
            return McpStep::Now(self.handle_mcp(req, cx));
        }
        tracing::info!(tool = %req.tool, from = ?req.from, "sessions MCP call (answered after a background read)");
        let auth = self.authenticate_call(req);
        let step = Self::check_mcp_role(req, &auth).and_then(|()| self.board_deferred(&req.tool, &req.args, auth.session));
        step.unwrap_or_else(|e| McpStep::Now(Err(e)))
    }

    /// The one role guard of the sessions MCP; `board_tool` keeps only the own-card/epoch check.
    fn check_mcp_role(req: &moe_mcp::Request, auth: &Caller) -> Result<(), String> {
        let a = &req.args;
        let role = auth.role.as_str();
        let card = a["card"].as_i64().or_else(|| a["card"].as_str().and_then(|s| s.trim_start_matches('#').parse().ok()));
        let from_lane = card.filter(|_| req.tool == "board_move").and_then(|c| crate::store::read("card", |db| db.card(c))).map(|c| c.lane);
        crate::orchestra::tool_allowed(role, &req.tool, from_lane.as_deref(), a["lane"].as_str())
    }

    fn handle_mcp(&mut self, req: &moe_mcp::Request, cx: &mut Context<Self>) -> Result<String, String> {
        tracing::info!(tool = %req.tool, from = ?req.from, "sessions MCP call");
        let a = &req.args;
        let auth = self.authenticate_call(req);
        // Targets by key or alias only: a numeric id from before a restart would silently name another session.
        let target = |key: &str| -> Result<u64, String> { self.resolve_session(a[key].as_str().ok_or_else(|| format!("{key} is required"))?, auth.session) };
        let from = auth.session;
        Self::check_mcp_role(req, &auth)?;
        match req.tool.as_str() {
            "list_sessions" => {
                let q = ListArgs { all: a["all"].as_bool(), status: a["status"].as_str(), project: a["project"].as_str(), session_id: a["session_id"].as_str() };
                let (note, list) = self.list_sessions_data(from, &q)?;
                Ok(match note {
                    Some(n) => format!("{n}\n{}", serde_json::to_string_pretty(&list).unwrap_or_default()),
                    None => serde_json::to_string_pretty(&list).unwrap_or_default(),
                })
            }
            "get_session" => {
                let id = target("session_id")?;
                Ok(serde_json::to_string_pretty(&self.session_data(id)?).unwrap_or_default())
            }
            "watch_pr" => self.watch_pr(from.ok_or("this tool only works from inside a Moe session")?, a),
            "send_message" => {
                let id = target("session_id")?;
                let msg = a["message"].as_str().ok_or("message is required")?;
                let priority = a["priority"].as_str().unwrap_or("next");
                self.auto_unarchive(id, cx);
                let s = self.sessions.iter().find(|s| s.id == id).ok_or("no such session")?;
                // agy speaks plain ACP: no _moe/steer, so "next" waits for the turn's end.
                let how = delivery(s.running, priority, s.agent != AgentKind::Agy)?;
                let sender = from.and_then(|f| self.sessions.iter().find(|s| s.id == f)).map_or_else(|| "another session".to_string(), |f| format!("session {} ({})", f.id, f.display_title()));
                if let Some(note) = self.guard_repeat(from, id, msg, cx) {
                    return Ok(note);
                }
                let text = format!("[moe] Message from {sender}:\n{msg}");
                tracing::info!(sid = id, priority, ?how, "send_message");
                match how {
                    Delivery::Send => self.send_system(id, text, "note", cx),
                    Delivery::Steer => {
                        let message = PendingMessage::new(text, vec![], Some("note"));
                        let mid = message.id;
                        self.session_mut(id).ok_or("no such session")?.queued.push(message);
                        self.persist_pending();
                        self.steer(id, mid, false, cx);
                        cx.notify();
                    }
                    Delivery::Queue | Delivery::Interrupt => {
                        let s = self.session_mut(id).ok_or("no such session")?;
                        let message = PendingMessage::new(text, vec![], Some("note"));
                        if how == Delivery::Queue {
                            s.queued.push(message);
                        } else {
                            // Ahead of the queue: turn_done's send_queued runs it once the cancel lands.
                            s.queued.insert(0, message);
                            if let (Some(c), Some(a)) = (&s.client, &s.acp_id) {
                                c.cancel(a);
                            }
                        }
                        self.persist_pending();
                        cx.notify();
                    }
                }
                Ok(match how {
                    Delivery::Send => format!("sent: session {id} starts a turn with it"),
                    Delivery::Steer => format!("steered: session {id} reads it in its current turn"),
                    Delivery::Queue => format!("queued: session {id} reads it when its turn ends"),
                    Delivery::Interrupt => format!("interrupted: session {id}'s turn was stopped; it reads this next"),
                })
            }
            "spawn_task" | "start_session" => {
                let prompt = a["prompt"].as_str().ok_or("prompt is required")?.to_string();
                let parent = from.and_then(|f| self.sessions.iter().find(|s| s.id == f));
                let agent = a["agent"].as_str().and_then(AgentKind::from_code).or(parent.map(|p| p.agent)).unwrap_or(self.agent);
                let cwd = a["cwd"].as_str().map(PathBuf::from).filter(|p| p.is_dir()).or(parent.map(|p| p.cwd.clone())).unwrap_or_else(|| self.cwd.clone());
                let id = self.create_session(agent, cwd, from, cx);
                if let Some(s) = self.session_mut(id) {
                    s.title = a["title"].as_str().map_or_else(|| prompt.chars().take(70).collect(), str::to_string);
                }
                self.send_user(id, prompt, vec![], cx);
                let key = self.sessions.iter().find(|s| s.id == id).map_or_default(|s| s.key.clone());
                Ok(json!({"session_id": key, "status": "started"}).to_string())
            }
            "stop_session" => {
                let id = target("session_id")?;
                let end = a["end"].as_bool().unwrap_or(false);
                let reason = a["reason"].as_str().unwrap_or("stopped by its orchestrator");
                let s = self.sessions.iter().find(|s| s.id == id).ok_or("no such session")?;
                if let Some(f) = from.and_then(|f| self.sessions.iter().find(|s| s.id == f)) {
                    let mine = s.role == "worker" && s.card_id.is_some() && self.project_of(id) == self.project_of(f.id);
                    may_stop(f.id, &f.role, id, s.parent, mine)?;
                }
                let (running, card) = (s.running, s.card_id.filter(|_| s.role == "worker"));
                tracing::info!(sid = id, end, reason, from = ?from, "stop_session");
                if running {
                    self.cancel_turn(id, cx);
                }
                if !end {
                    return Ok(if running { format!("cancelled: session {id}'s turn stops (closed locally in 5 s if the agent doesn't answer)") } else { format!("session {id} was not running") });
                }
                if let Some(s) = self.session_mut(id) {
                    s.halt_and_archive();
                }
                self.save(id);
                if let Some(c) = card.and_then(|c| crate::store::read("card", |db| db.card(c))).filter(|c| !matches!(c.lane.as_str(), "ready" | "done")) {
                    crate::store::send("release", move |db| db.release(c.id));
                    let _ = self.move_card(c.id, "inbox", Some(&format!("worker ended: {reason}")), cx);
                }
                cx.notify();
                Ok(format!("ended: session {id} stopped and archived{}", card.map_or(String::new(), |c| format!("; card #{c} back to the inbox"))))
            }
            "dismiss_task" => {
                let id = target("session_id")?;
                let s = self.sessions.iter().find(|s| s.id == id).ok_or("no such session")?;
                if let Some(f) = from.and_then(|f| self.sessions.iter().find(|s| s.id == f)) {
                    may_stop(f.id, &f.role, id, s.parent, false)?;
                }
                // Today's meaning, kept: dismissing deletes the session. Now through the one delete path.
                self.delete_sessions(vec![id], cx);
                Ok(format!("session {id} dismissed"))
            }
            "artifact" => {
                let sid = from.ok_or("artifacts are published from inside a Moe session")?;
                let content = a["content"].as_str().ok_or("content is required")?.to_string();
                let kind = a["kind"].as_str().unwrap_or("");
                if !kind.is_empty() && !moe_core::artifact::KINDS.contains(&kind) {
                    return Err(format!("kind must be one of {:?}", moe_core::artifact::KINDS));
                }
                let s = self.session_mut(sid).ok_or("calling session is gone")?;
                let art = s.t.publish(a["id"].as_str(), kind, a["title"].as_str().unwrap_or(""), content);
                tracing::info!(sid, id = %art.id, version = art.version, kind = %art.kind, "artifact published");
                self.save(sid);
                cx.notify();
                Ok(format!("Artifact {} v{} ({}) is shown in Moe as a card; update it with id \"{}\".", art.title, art.version, art.kind, art.id))
            }
            "update_plan" | "mark_chapter" | "wrap_up" => {
                let sid = from.ok_or("this tool only works from inside a Moe session")?;
                let s = self.session_mut(sid).ok_or("calling session is gone")?;
                match req.tool.as_str() {
                    "update_plan" => {
                        let entries: Vec<Value> = a["items"].as_array().or(a["entries"].as_array()).cloned().unwrap_or_default();
                        let entries: Vec<Value> = entries.iter().map(|e| json!({"content": e["content"].as_str().or(e["title"].as_str()).unwrap_or_default(), "status": e["status"].as_str().unwrap_or("pending")})).collect();
                        s.t.apply(&json!({"update": {"sessionUpdate": "plan", "entries": entries}}));
                    }
                    "mark_chapter" => s.t.items.push(Item::Chapter { title: a["title"].as_str().unwrap_or_default().to_string() }),
                    _ => s.t.items.push(Item::Chapter { title: format!("✓ {}", a["recap"].as_str().or(a["summary"].as_str()).unwrap_or_default()) }),
                }
                cx.notify();
                Ok("ok".into())
            }
            "restart_app" => {
                tracing::info!(?from, "restart requested by an agent");
                // No save here: `restart` saves once, after the delay (card #335).
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    cx.update(crate::restart);
                })
                .detach();
                Ok("Moe restarts in a moment; you keep running and it reattaches.".into())
            }
            "board_link_design" | "board_design_reply" | "board_decide" | "integrate" => self.board_tool(&req.tool, a, from, cx),
            "run_in_terminal" | "read_terminal" | "open_terminal_tab" | "list_terminal_tabs" | "stop_terminal_tab" => self.terminal_tool(&req.tool, a, from, cx),
            other => Err(format!("unknown tool {other}")),
        }
    }
}

/// How much of `last_message` `list_sessions` keeps by default.
pub(super) const LAST_MESSAGE_CUT: usize = 300;

/// `t` cut to at most `max` bytes on a char boundary, with an ellipsis when something was dropped.
pub(super) fn cut_text(t: &str, max: usize) -> String {
    if t.len() <= max {
        return t.to_string();
    }
    let end = (0..=max).rev().find(|&i| t.is_char_boundary(i)).unwrap_or(0);
    format!("{}…", &t[..end])
}

/// The arguments of `list_sessions`, from MCP or from `Command::ListSessions`.
pub(super) struct ListArgs<'a> {
    pub all: Option<bool>,
    pub status: Option<&'a str>,
    pub project: Option<&'a str>,
    pub session_id: Option<&'a str>,
}

/// What `list_sessions` needs of a session to choose it.
pub(super) struct ListRow {
    status: &'static str,
    parent: Option<u64>,
    folder: String,
    cwd: String,
}

pub(super) struct ListQuery<'a> {
    all: bool,
    status: Option<&'a str>,
    project: Option<&'a str>,
}

/// Indices of the sessions `list_sessions` returns. Default: not closed, plus the caller's own
/// children. `all` or an explicit `status` start from every session; `project` matches the folder
/// name or the full path.
pub(super) fn select_sessions(rows: &[ListRow], caller: Option<u64>, q: &ListQuery) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, r)| {
            let base = q.all || q.status.is_some() || r.status != "closed" || (caller.is_some() && r.parent == caller);
            base && q.status.is_none_or(|s| r.status == s) && q.project.is_none_or(|p| r.folder == p || r.cwd == p)
        })
        .map(|(i, _)| i)
        .collect()
}

/// Who a sessions-MCP call is: the proven session (if any) and the role its tools are limited by.
#[derive(Debug, PartialEq, Eq)]
pub struct Caller {
    pub session: Option<u64>,
    pub role: String,
}

fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// `sessions` are `(id, key, role)`, `tokens` `(key, token)`. `from` is only a claim:
/// - a valid token names its session, whatever `from` says, and gives that session's role;
/// - a wrong token, or no token and no session under that key, or a numeric id: no session, role
///   `untrusted`, never the empty role that allows everything;
/// - no token but a key of a session that has none yet (it was started before tokens existed and
///   its agent still holds the old `MOE_SESSION` environment): that session, with the role it really
///   has. Once a session connects it gets a token, and the key alone stops working for it.
pub fn authenticate(sessions: &[(u64, &str, &str)], tokens: &[(String, String)], from: Option<&str>, token: Option<&str>) -> Caller {
    let untrusted = || Caller { session: None, role: crate::orchestra::UNTRUSTED.into() };
    let as_session = |key: &str| sessions.iter().find(|s| s.1 == key).map(|s| Caller { session: Some(s.0), role: s.2.into() });
    match token {
        Some(t) => tokens.iter().find(|(_, k)| same_secret(k, t)).and_then(|(key, _)| as_session(key)).unwrap_or_else(untrusted),
        None => from.filter(|f| !tokens.iter().any(|(k, _)| k == f)).and_then(as_session).unwrap_or_else(untrusted),
    }
}

/// [`authenticate`] where the token list may have failed to load (`None`): that must not look like
/// "no tokens", which would accept bare keys, so the caller is untrusted.
pub fn authenticate_checked(sessions: &[(u64, &str, &str)], tokens: Option<&[(String, String)]>, from: Option<&str>, token: Option<&str>) -> Caller {
    match tokens {
        Some(t) => authenticate(sessions, t, from, token),
        None => Caller { session: None, role: crate::orchestra::UNTRUSTED.into() },
    }
}

#[cfg(test)]
#[path = "characterization/mcp.rs"]
pub(in crate::app) mod characterization;

#[cfg(test)]
mod tests {
    use super::{Moe, authenticate};

    /// The tools that answer after a background read, and only them.
    #[test]
    fn only_the_git_and_disk_tools_are_deferred() {
        for t in ["board_list", "board_add", "board_move", "set_base_branch", "adr", "spawn_worker"] {
            assert!(Moe::is_deferred_tool(t), "{t}");
        }
        for t in ["integrate", "send_message", "list_sessions"] {
            assert!(!Moe::is_deferred_tool(t), "{t}");
        }
    }

    use crate::orchestra::{UNTRUSTED, tool_allowed};

    const SESSIONS: [(u64, &str, &str); 3] = [(1, "coord", "coordinator"), (2, "work", "worker"), (3, "old", "coordinator")];

    fn tokens() -> Vec<(String, String)> {
        vec![("coord".into(), "tc".into()), ("work".into(), "tw".into())]
    }

    /// The tools a forged caller must never reach.
    fn privileged(role: &str) -> bool {
        ["spawn_worker", "integrate", "restart_app"].iter().all(|t| tool_allowed(role, t, None, None).is_err())
    }

    #[test]
    fn a_forged_from_without_or_with_a_wrong_token_cannot_orchestrate() {
        // A worker names the coordinator's key, with no token or with its own token or a guessed one.
        for token in [None, Some("guess"), Some(""), Some("tc ")] {
            let c = authenticate(&SESSIONS, &tokens(), Some("coord"), token);
            assert_eq!(c, super::Caller { session: None, role: UNTRUSTED.into() }, "{token:?}");
            assert!(privileged(&c.role));
        }
        // Numeric ids (older agents) are refused too, even of an existing session id.
        let c = authenticate(&SESSIONS, &tokens(), Some("1"), None);
        assert_eq!((c.session, privileged(&c.role)), (None, true));
        assert!(privileged(&authenticate(&SESSIONS, &tokens(), None, None).role));
        // The worker's own token is the worker, whoever it says it is.
        let c = authenticate(&SESSIONS, &tokens(), Some("coord"), Some("tw"));
        assert_eq!((c.session, c.role.as_str()), (Some(2), "worker"));
        assert!(privileged(&c.role));
    }

    #[test]
    fn a_coordinator_running_since_before_the_upgrade_keeps_its_role() {
        // At launch: "old" (live holder, old env) is left tokenless, "idle" (no agent) is minted.
        let rows = [("old", false, true), ("idle", false, false), ("gone", true, false)];
        assert_eq!(super::super::startup_token_keys(&rows), ["idle"]);
        let sessions = [(1, "old", "coordinator"), (2, "idle", "coordinator")];
        let tokens = vec![("idle".to_string(), "ti".to_string())];
        // The running coordinator calls with its key only: it keeps coordinator, so it can still orchestrate.
        let c = authenticate(&sessions, &tokens, Some("old"), None);
        assert_eq!((c.session, c.role.as_str()), (Some(1), "coordinator"));
        assert!(tool_allowed(&c.role, "spawn_worker", None, None).is_ok());
        // The idle one cannot be impersonated by its bare key.
        assert_eq!(authenticate(&sessions, &tokens, Some("idle"), None).session, None);
        assert_eq!(authenticate(&sessions, &tokens, None, Some("ti")).session, Some(2));
    }

    #[test]
    fn unreadable_tokens_fail_closed() {
        let c = super::authenticate_checked(&SESSIONS, None, Some("coord"), None);
        assert_eq!((c.session, privileged(&c.role)), (None, true));
        let c = super::authenticate_checked(&SESSIONS, Some(&tokens()), None, Some("tc"));
        assert_eq!(c.session, Some(1));
    }

    #[test]
    fn a_valid_token_gets_its_sessions_role() {
        let c = authenticate(&SESSIONS, &tokens(), Some("whatever"), Some("tc"));
        assert_eq!((c.session, c.role.as_str()), (Some(1), "coordinator"));
        for t in ["spawn_worker", "integrate", "restart_app"] {
            assert!(tool_allowed(&c.role, t, None, None).is_ok());
        }
        // A token whose session is gone proves nothing.
        assert_eq!(authenticate(&SESSIONS[..1], &tokens(), None, Some("tw")).session, None);
    }

    #[test]
    fn a_session_without_a_token_yet_keeps_its_real_role_by_key() {
        let c = authenticate(&SESSIONS, &tokens(), Some("old"), None);
        assert_eq!((c.session, c.role.as_str()), (Some(3), "coordinator"));
        // Not an escalation to a role it lacks, and unknown keys get nothing.
        assert_eq!(authenticate(&SESSIONS, &tokens(), Some("nope"), None).session, None);
    }

    #[test]
    fn target_resolution() {
        use super::resolve_target as r;
        let live = [(4, "aaaa", "Orquestrador · moe"), (7, "bbbb", "worker")];
        assert_eq!(r("bbbb", &live, &[], None), Ok(7));
        assert_eq!(r("orchestrator", &live, &[4], None), Ok(4));
        assert!(r("orchestrator", &live, &[], None).unwrap_err().contains("no orchestrator"));
        assert!(r("orchestrator", &live, &[4, 7], None).unwrap_err().contains("ambiguous"));
        assert_eq!(r("parent", &live, &[], Some(4)), Ok(4));
        assert!(r("parent", &live, &[], None).unwrap_err().contains("no parent"));
        assert!(r("parent", &live, &[], Some(99)).is_err(), "a parent that is gone");
        assert_eq!(r("4", &live, &[], None).unwrap_err(), "numeric ids change when Moe restarts, so 4 is refused: use aaaa (Orquestrador · moe)");
        assert!(r("9", &live, &[], None).unwrap_err().starts_with("no session 9"));
    }

    use super::*;

    fn row(status: &'static str, parent: Option<u64>, folder: &str) -> ListRow {
        ListRow { status, parent, folder: folder.into(), cwd: format!("/w/{folder}") }
    }

    #[test]
    fn list_sessions_selection() {
        let rows = [row("running", None, "a"), row("closed", None, "a"), row("closed", Some(9), "b"), row("idle", None, "b"), row("connecting", None, "b"), row("closed", Some(8), "b")];
        let q = |all, status, project| ListQuery { all, status, project };
        assert_eq!(select_sessions(&rows, Some(9), &q(false, None, None)), [0, 2, 3, 4], "live + the caller's closed child");
        assert_eq!(select_sessions(&rows, None, &q(false, None, None)), [0, 3, 4], "no caller: live only");
        assert_eq!(select_sessions(&rows, Some(9), &q(true, None, None)).len(), 6);
        assert_eq!(select_sessions(&rows, Some(9), &q(false, Some("closed"), None)), [1, 2, 5], "status reaches closed ones");
        assert_eq!(select_sessions(&rows, Some(9), &q(false, None, Some("b"))), [2, 3, 4]);
        assert_eq!(select_sessions(&rows, None, &q(true, None, Some("/w/a"))), [0, 1], "project by path");
    }

    #[test]
    fn cut_text_respects_char_boundaries() {
        assert_eq!(cut_text("abc", 5), "abc");
        assert_eq!(cut_text("abcdef", 3), "abc…");
        assert_eq!(cut_text("aéb", 2), "a…", "never splits the two-byte é");
        assert_eq!(cut_text("日本", 4), "日…");
        assert_eq!(cut_text("é", 0), "…");
    }

    #[test]
    fn stop_session_only_reaches_yourself_or_sessions_you_started() {
        assert!(may_stop(1, "coordinator", 1, None, false).is_ok(), "itself");
        assert!(may_stop(1, "coordinator", 5, Some(1), false).is_ok(), "its worker");
        assert!(may_stop(1, "coordinator", 5, Some(2), false).is_err(), "another project's worker");
        assert!(may_stop(5, "worker", 5, Some(1), false).is_ok(), "a worker itself");
        assert!(may_stop(5, "worker", 6, Some(5), false).is_err(), "a worker never stops others");
        assert!(may_stop(1, "coordinator", 5, None, true).is_ok(), "a worker of its project that Autopilot started");
        assert!(may_stop(5, "worker", 6, None, true).is_err(), "never a worker caller");
    }

    #[test]
    fn send_message_steers_queues_or_starts_a_turn() {
        use Delivery::*;
        for p in ["now", "next", "later"] {
            assert_eq!(delivery(false, p, true), Ok(Send), "idle, {p}");
            assert_eq!(delivery(false, p, false), Ok(Send), "idle agy, {p}");
        }
        assert_eq!(delivery(true, "next", true), Ok(Steer));
        assert_eq!(delivery(true, "next", false), Ok(Queue));
        assert_eq!(delivery(true, "later", true), Ok(Queue));
        assert_eq!(delivery(true, "now", true), Ok(Interrupt));
        assert_eq!(delivery(true, "now", false), Ok(Interrupt));
        assert!(delivery(true, "soon", true).is_err());
        assert!(delivery(false, "soon", true).is_err());
    }
}
