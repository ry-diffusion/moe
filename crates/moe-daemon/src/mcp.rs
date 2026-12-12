//! The sessions MCP socket of the daemon (ADR 0062 item 5): the tools that are Host calls.
//!
//! The desktop dispatches in `app/mcp.rs` on its entity; this is the same protocol (`moe_mcp::listen`, the same caller proof, the same role
//! guard) over the Host handle. A tool that is not served answers with an error that says so.

use std::path::{Path, PathBuf};

use moe_host::actor::HostHandle;
use moe_host::mcp_rules::ListArgs;
use serde_json::json;

use crate::DaemonError;
use crate::ask::Ask as _;

/// Tools the daemon serves. Everything else answers [`unavailable`].
pub const SERVED: [&str; 4] = ["list_sessions", "get_session", "start_session", "spawn_task"];

fn unavailable(tool: &str) -> String {
    format!("{tool} is not available in the daemon yet (ADR 0062); the desktop app serves it")
}

pub fn listen(sock: &Path, host: HostHandle, default_cwd: PathBuf) -> Result<(), DaemonError> {
    moe_mcp::listen(sock, move |req, reply| {
        let r = handle(&host, &default_cwd, &req);
        let _ = reply.send(r);
    })
    .map_err(|e| DaemonError::Mcp(e.to_string()))
}

/// One call, on the connection's own thread: the slow parts (git) run here, the decisions on the Host's.
pub fn handle(h: &HostHandle, default_cwd: &Path, req: &moe_mcp::Request) -> Result<String, String> {
    tracing::info!(tool = %req.tool, from = ?req.from, "sessions MCP call");
    if !SERVED.contains(&req.tool.as_str()) {
        return Err(unavailable(&req.tool));
    }
    let (tool, args, from, token) = (req.tool.clone(), req.args.clone(), req.from.clone(), req.token.clone());
    let caller = h
        .read("mcp_auth", {
            let (tool, from, token) = (tool.clone(), from.clone(), token.clone());
            move |host| host.authenticate_call(&tool, from.as_deref(), token.as_deref())
        })
        .ok_or("the daemon is stopping")?;
    moe_host::mcp::check_role(&tool, &args, &caller.role)?;
    let from = caller.session;
    match tool.as_str() {
        "list_sessions" => {
            let a = args.clone();
            let (note, list) = h
                .read("mcp_list_sessions", move |host| {
                    let q = ListArgs { all: a["all"].as_bool(), status: a["status"].as_str(), project: a["project"].as_str(), session_id: a["session_id"].as_str() };
                    host.list_sessions_data(from, &q)
                })
                .ok_or("the daemon is stopping")??;
            let body = serde_json::to_string_pretty(&list).unwrap_or_default();
            Ok(note.map_or(body.clone(), |n| format!("{n}\n{body}")))
        }
        "get_session" => {
            let key = args["session_id"].as_str().ok_or("session_id is required")?.to_string();
            h.read("mcp_get_session", move |host| {
                let id = host.resolve_session(&key, from)?;
                host.session_data(id).map(|s| serde_json::to_string_pretty(&s).unwrap_or_default())
            })
            .ok_or("the daemon is stopping")?
        }
        _ => start_session(h, default_cwd, &args, from),
    }
}

/// `start_session`: a session in `cwd` (the caller's by default), with the prompt sent when one is given (like the protocol's `NewSession`,
/// whose prompt is optional; the desktop's MCP tool insists on one). Returns its key.
fn start_session(h: &HostHandle, default_cwd: &Path, args: &serde_json::Value, from: Option<u64>) -> Result<String, String> {
    let prompt = args["prompt"].as_str().map(str::to_string);
    let (title, agent, cwd) = (args["title"].as_str().map(str::to_owned), args["agent"].as_str().map(str::to_owned), args["cwd"].as_str().map(PathBuf::from));
    let default_cwd = default_cwd.to_path_buf();
    let (agent, cwd) = h.read("mcp_start_target", move |host| host.start_target(from, agent.as_deref(), cwd, host.new_session.agent, &default_cwd)).ok_or("the daemon is stopping")?;
    // git runs here, not on the actor.
    let branch = moe_host::session::git_branch(&cwd);
    let key = h
        .call("mcp_start_session", move |host| {
            let id = host.create_background_session(agent, cwd, from, branch);
            host.name_new_session(id, title.as_deref(), prompt.as_deref());
            host.save(id);
            if let Some(prompt) = prompt {
                host.send_prompt(id, prompt, vec![], vec![], None);
            }
            host.session(id).map(|s| s.key.clone())
        })
        .ok_or("the daemon is stopping")?
        .ok_or("the session was not created")?;
    Ok(json!({"session_id": key, "status": "started"}).to_string())
}
