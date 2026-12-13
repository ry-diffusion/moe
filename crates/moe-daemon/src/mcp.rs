//! The sessions MCP socket of the daemon (ADR 0062 item 5): the tools that are Host calls.
//!
//! The desktop dispatches in `app/mcp.rs` on its entity; this is the same protocol (`moe_mcp::listen`, the same caller proof, the same role
//! guard) over the Host handle. A tool that is not served answers with an error that says so.

use std::path::Path;

use moe_host::actor::HostHandle;

use crate::DaemonError;
use crate::ask::Ask as _;

/// Whether the daemon answers `tool`: the shared handler's tools (card #561 moved the board tools and `start_session` into it).
pub fn serves(tool: &str) -> bool {
    moe_host::mcp_serve::serves(tool)
}

/// What a tool the daemon does not answer gets: a typed [`moe_host::mcp_board::WindowOnly`] for the ones that need the app's window
/// (the terminal's PTY, `restart_app`), else the "not available yet" text. Never a panic.
fn unavailable(tool: &str) -> String {
    match moe_host::mcp_board::window_only(tool) {
        Some(window) => window.to_string(),
        None => format!("{tool} is not available in the daemon yet (ADR 0062); the desktop app serves it"),
    }
}

pub fn listen(sock: &Path, host: HostHandle, hub: moe_host::hub::Hub) -> Result<(), DaemonError> {
    moe_mcp::listen(sock, move |req, reply| {
        let r = handle(&host, &hub, &req);
        let _ = reply.send(r);
    })
    .map_err(|e| DaemonError::Mcp(e.to_string()))
}

/// One call, on the connection's own thread: the slow parts (git) run here, the decisions on the Host's.
pub fn handle(h: &HostHandle, hub: &moe_host::hub::Hub, req: &moe_mcp::Request) -> Result<String, String> {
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
    // The same handler as the desktop's. A card's move is shown to the hub's clients; what only a window does has no window here.
    let served = futures::executor::block_on(moe_host::mcp_serve::serve_prepared(h.clone(), tool.clone(), args, prep)).ok_or("no answer")?;
    for effect in served.effects {
        match effect {
            moe_host::mcp_serve::UiEffect::Moved(moved) => hub.card_changed(moved.view),
            effect => tracing::debug!(?effect, tool = %tool, "window-only effect ignored by the daemon"),
        }
    }
    served.text
}
