use std::path::PathBuf;
use std::time::Duration;
use futures::channel::mpsc;
use gpui::Context;
use serde_json::json;
use super::*;
use moe_host::mcp_rules::{Caller, ListArgs};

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
                    Ok(McpStep::Actor(answer)) => {
                        cx.spawn(async move |_cx| {
                            let _ = call.reply.send(answer.await);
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

    pub(super) fn resolve_session(&self, v: &str, caller: Option<u64>) -> Result<u64, String> {
        self.door_resolve_session(v, caller)
    }

    pub(super) fn list_sessions_data(&self, caller: Option<u64>, a: &ListArgs) -> Result<(Option<String>, Vec<moe_proto::SessionInfo>), String> {
        self.door_list_sessions_data(caller, *a)
    }

    pub(super) fn session_data(&self, id: u64) -> Result<moe_proto::SessionInfo, String> {
        self.door_session_data(id)
    }

    /// Who made an MCP call, proven by its token (see [`authenticate`]).
    fn authenticate_call(&self, req: &moe_mcp::Request) -> Caller {
        self.door_authenticate_call(&req.tool, req.from.as_deref(), req.token.as_deref())
    }

    /// The session that made an MCP call, if it proved which one it is.
    pub fn caller(&self, req: &moe_mcp::Request) -> Option<u64> {
        self.authenticate_call(req).session
    }

    /// The tools whose answer needs git, `df` or file reads: they reply through [`McpStep::Background`].
    fn is_deferred_tool(tool: &str) -> bool {
        moe_host::mcp::is_deferred_tool(tool)
    }

    /// Entry of the sessions MCP: the slow tools hand their reads to the background executor,
    /// every other tool answers at once.
    fn handle_mcp_step(&mut self, req: &moe_mcp::Request, cx: &mut Context<Self>) -> McpStep {
        if req.tool == "watch_pr" {
            return self.watch_pr_step(req);
        }
        if !Self::is_deferred_tool(&req.tool) {
            return McpStep::Now(self.handle_mcp(req, cx));
        }
        tracing::info!(tool = %req.tool, from = ?req.from, "sessions MCP call (answered after a background read)");
        let auth = self.authenticate_call(req);
        let step = Self::check_mcp_role(req, &auth).and_then(|()| self.board_deferred(&req.tool, &req.args, auth.session));
        step.unwrap_or_else(|e| McpStep::Now(Err(e)))
    }

    /// `watch_pr` is one message to the Host, which reads and changes the live registry (card #535): the reply goes out when it answers.
    fn watch_pr_step(&self, req: &moe_mcp::Request) -> McpStep {
        tracing::info!(tool = %req.tool, from = ?req.from, "sessions MCP call (answered by the Host)");
        let auth = self.authenticate_call(req);
        if let Err(e) = Self::check_mcp_role(req, &auth) {
            return McpStep::Now(Err(e));
        }
        let Some(sid) = auth.session else { return McpStep::Now(Err("this tool only works from inside a Moe session".into())) };
        let answer = self.door_watch_pr(sid, req.args.clone());
        McpStep::Actor(Box::pin(async move { answer.await.unwrap_or_else(|| Err("moe is closing".into())) }))
    }

    /// The one role guard of the sessions MCP; `board_tool` keeps only the own-card/epoch check.
    fn check_mcp_role(req: &moe_mcp::Request, auth: &Caller) -> Result<(), String> {
        moe_host::mcp::check_role(&req.tool, &req.args, &auth.role)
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
            "watch_pr" => Err("watch_pr answers through the Host actor (handle_mcp_step)".into()),
            "send_message" => {
                let id = target("session_id")?;
                let msg = a["message"].as_str().ok_or("message is required")?;
                let priority = a["priority"].as_str().unwrap_or("next");
                self.deliver_message(from, false, id, msg.to_string(), vec![], vec![], priority, cx).map(|d| d.text)
            }
            "spawn_task" | "start_session" => {
                let prompt = a["prompt"].as_str().ok_or("prompt is required")?.to_string();
                let key = self.start_session(from, a["title"].as_str(), Some(prompt), a["agent"].as_str(), a["cwd"].as_str().map(PathBuf::from), cx);
                Ok(json!({"session_id": key, "status": "started"}).to_string())
            }
            "stop_session" => {
                let id = target("session_id")?;
                let end = a["end"].as_bool().unwrap_or(false);
                let reason = a["reason"].as_str().unwrap_or("stopped by its orchestrator");
                self.stop_session(from, id, end, reason, cx)
            }
            "dismiss_task" => {
                let id = target("session_id")?;
                self.door_may_dismiss(from, id)?;
                // Today's meaning, kept: dismissing deletes the session. Now through the one delete path.
                self.delete_sessions(vec![id], cx);
                Ok(format!("session {id} dismissed"))
            }
            "artifact" => {
                let msg = self.door_publish_artifact(from, a.clone())?;
                if let Some(sid) = from {
                    self.save(sid);
                }
                cx.notify();
                Ok(msg)
            }
            "update_plan" | "mark_chapter" | "wrap_up" => {
                let msg = self.door_transcript_tool(&req.tool, from, a.clone())?;
                cx.notify();
                Ok(msg)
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
            "board_link_design" | "board_design_reply" | "board_decide" => self.board_tool(&req.tool, a, from, cx),
            "run_in_terminal" | "read_terminal" | "open_terminal_tab" | "list_terminal_tabs" | "stop_terminal_tab" => self.terminal_tool(&req.tool, a, from, cx),
            other => Err(format!("unknown tool {other}")),
        }
    }
}
#[cfg(test)]
#[path = "characterization/mcp.rs"]
pub(in crate::app) mod characterization;

#[cfg(test)]
mod tests {
    use moe_host::mcp_rules::{authenticate, Caller};

    use moe_host::orchestra::{UNTRUSTED, cards::tool_allowed};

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
            assert_eq!(c, Caller { session: None, role: UNTRUSTED.into() }, "{token:?}");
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
        assert_eq!(moe_host::lifecycle::startup_token_keys(&rows), ["idle"]);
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
        let c = moe_host::mcp_rules::authenticate_checked(&SESSIONS, None, Some("coord"), None);
        assert_eq!((c.session, privileged(&c.role)), (None, true));
        let c = moe_host::mcp_rules::authenticate_checked(&SESSIONS, Some(&tokens()), None, Some("tc"));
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
        use moe_host::mcp_rules::resolve_target as r;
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

    use moe_host::mcp_rules::*;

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
