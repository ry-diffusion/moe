//! The sessions MCP socket of the daemon (ADR 0062 item 5): the tools that are Host calls.
//!
//! The desktop dispatches in `app/mcp.rs` on its entity; this is the same protocol (`moe_mcp::listen`, the same caller proof, the same role
//! guard) over the Host handle. A tool that is not served answers with an error that says so.

use std::path::{Path, PathBuf};

use moe_host::actor::HostHandle;
use serde_json::json;

use crate::DaemonError;
use crate::ask::Ask as _;

/// Tools the daemon serves besides the shared handler's ([`moe_host::mcp_serve::SERVED`]). Everything else answers [`unavailable`].
pub const OWN: [&str; 2] = ["start_session", "spawn_task"];

/// Whether the daemon answers `tool`.
pub fn serves(tool: &str) -> bool {
    OWN.contains(&tool) || moe_host::mcp_serve::serves(tool)
}

fn unavailable(tool: &str) -> String {
    format!("{tool} is not available in the daemon yet (ADR 0062); the desktop app serves it")
}

pub fn listen(sock: &Path, host: HostHandle, hub: moe_host::hub::Hub, default_cwd: PathBuf) -> Result<(), DaemonError> {
    moe_mcp::listen(sock, move |req, reply| {
        let r = handle(&host, &hub, &default_cwd, &req);
        let _ = reply.send(r);
    })
    .map_err(|e| DaemonError::Mcp(e.to_string()))
}

/// One call, on the connection's own thread: the slow parts (git) run here, the decisions on the Host's.
pub fn handle(h: &HostHandle, hub: &moe_host::hub::Hub, default_cwd: &Path, req: &moe_mcp::Request) -> Result<String, String> {
    tracing::info!(tool = %req.tool, from = ?req.from, "sessions MCP call");
    if !serves(&req.tool) {
        return Err(unavailable(&req.tool));
    }
    let (tool, args, from, token) = (req.tool.clone(), req.args.clone(), req.from.clone(), req.token.clone());
    // The caller's proof, the role guard and the target are one Host message, as in the desktop.
    let prep = h
        .call("mcp_prepare", {
            let (tool, args) = (tool.clone(), args.clone());
            move |host| host.mcp_prepare(&tool, &args, from.as_deref(), token.as_deref())
        })
        .ok_or("the daemon is stopping")?;
    if let Err(e) = &prep.refused {
        return Err(e.clone());
    }
    let caller = prep.auth.session;
    if moe_host::mcp_serve::serves(&tool) {
        // The same handler as the desktop's. A card's move is shown to the hub's clients; what only a window does has no window here.
        let served = futures::executor::block_on(moe_host::mcp_serve::serve_prepared(h.clone(), tool.clone(), args, prep)).ok_or("no answer")?;
        for effect in served.effects {
            match effect {
                moe_host::mcp_serve::UiEffect::Moved(moved) => hub.card_changed(moved.view),
                effect @ (moe_host::mcp_serve::UiEffect::Deleted(_) | moe_host::mcp_serve::UiEffect::Repaint | moe_host::mcp_serve::UiEffect::BoardChanged { .. }) => tracing::debug!(?effect, tool = %tool, "window-only effect ignored by the daemon"),
            }
        }
        return served.text;
    }
    start_session(h, default_cwd, &args, caller)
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
