//! The sessions MCP socket of the daemon (ADR 0062 item 5): the tools that are Host calls.
//!
//! The desktop dispatches in `app/mcp.rs` on its entity; this is the same protocol (`moe_mcp::listen`, the same caller proof, the same role
//! guard) over the Host handle. A tool that is not served answers with an error that says so.

use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use moe_host::actor::HostHandle;
use moe_host::terminals;

use crate::DaemonError;
use crate::ask::Ask as _;
use crate::owner::App;
use crate::remote::Remote;
use crate::views::Views;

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

/// `app`: what serves the tools that need one (the terminals, `restart_app`). `remote`: who opens a design, when there is one.
pub fn listen(sock: &Path, host: HostHandle, hub: moe_host::hub::Hub, app: Option<Arc<dyn App>>, views: Arc<Views>, remote: Option<Weak<Remote>>) -> Result<(), DaemonError> {
    moe_mcp::listen(sock, move |req, reply| {
        if req.tool == "design_open" {
            let _ = reply.send(design_tool(&host, remote.as_ref(), &req));
            return;
        }
        if crate::design::agent::TOOLS.contains(&req.tool.as_str()) {
            let _ = reply.send(draw_tool(&host, remote.as_ref(), &req));
            return;
        }
        // The browser's tools go to the views when there is an engine (ADR 0197); else to what a window has.
        if req.tool.starts_with("browser_") && views.ready() {
            let _ = reply.send(views_tool(&host, &views, &req));
            return;
        }
        let r = match &app {
            Some(app) if moe_host::mcp_board::window_only(&req.tool).is_some() => app_tool(&host, app, &req),
            _ => handle(&host, &hub, &req),
        };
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

fn design_tool(h: &HostHandle, remote: Option<&Weak<Remote>>, req: &moe_mcp::Request) -> Result<String, String> {
    tracing::info!(tool = %req.tool, from = ?req.from, "sessions MCP call");
    let prep = h
        .call("mcp_prepare", {
            let (tool, args, from, token) = (req.tool.clone(), req.args.clone(), req.from.clone(), req.token.clone());
            move |host| host.mcp_prepare(&tool, &args, from.as_deref(), token.as_deref())
        })
        .ok_or("moe is closing")?;
    prep.refused?;
    let sid = prep.auth.session.ok_or("design_open works from inside a Moe session")?;
    let (at, save) = h.call("mcp_project_of", move |host| Some((host.project_of(sid)?, host.i18n.t("design-save")))).flatten().ok_or("no such session")?;
    let path = req.args["path"].as_str().ok_or("path is required")?;
    let remote = remote.and_then(Weak::upgrade).ok_or("designs do not open in this Moe: its device store did not open")?;
    crate::design::open_for_agent(&remote, &at, path, &save)
}

/// The tools an agent draws with (ADR 0230). Who it is and where it works is what the Host says, never the call.
fn draw_tool(h: &HostHandle, remote: Option<&Weak<Remote>>, req: &moe_mcp::Request) -> Result<String, String> {
    tracing::info!(tool = %req.tool, from = ?req.from, "sessions MCP call");
    let prep = h
        .call("mcp_prepare", {
            let (tool, args, from, token) = (req.tool.clone(), req.args.clone(), req.from.clone(), req.token.clone());
            move |host| host.mcp_prepare(&tool, &args, from.as_deref(), token.as_deref())
        })
        .ok_or("moe is closing")?;
    prep.refused?;
    let sid = prep.auth.session.ok_or("an agent draws from inside a Moe session")?;
    let by = h.call("mcp_who_draws", move |host| {
        let s = host.session(sid)?;
        let name = moe_core::persona::parts(s.display_title()).0.chars().take(40).collect();
        Some(crate::design::agent::Caller { key: s.key.clone(), name, project: host.project_of(sid)?, cwd: s.cwd.clone(), contract: s.held() })
    });
    let remote = remote.and_then(Weak::upgrade).ok_or("designs do not open in this Moe: its device store did not open")?;
    crate::design::agent::tool(&remote, &by.flatten().ok_or("no such session")?, &req.tool, &req.args)
}

fn views_tool(h: &HostHandle, views: &Views, req: &moe_mcp::Request) -> Result<String, String> {
    tracing::info!(tool = %req.tool, from = ?req.from, "sessions MCP call");
    let prep = h
        .call("mcp_prepare", {
            let (tool, args, from, token) = (req.tool.clone(), req.args.clone(), req.from.clone(), req.token.clone());
            move |host| host.mcp_prepare(&tool, &args, from.as_deref(), token.as_deref())
        })
        .ok_or("moe is closing")?;
    prep.refused?;
    let sid = prep.auth.session.ok_or(terminals::NO_SESSION)?;
    let key = h.read("browser_tool", move |host| host.session(sid).map(|s| s.key.clone())).flatten().ok_or("no such session")?;
    views.tool(&key, &req.tool, &req.args)
}

/// The tools a daemon refuses and an app serves, on the connection's own thread: a shell may have to start, or be waited for.
fn app_tool(h: &HostHandle, app: &Arc<dyn App>, req: &moe_mcp::Request) -> Result<String, String> {
    tracing::info!(tool = %req.tool, from = ?req.from, "sessions MCP call");
    let prep = h
        .call("mcp_prepare", {
            let (tool, args, from, token) = (req.tool.clone(), req.args.clone(), req.from.clone(), req.token.clone());
            move |host| host.mcp_prepare(&tool, &args, from.as_deref(), token.as_deref())
        })
        .ok_or("moe is closing")?;
    prep.refused?;
    if req.tool == "restart_app" {
        tracing::info!(from = ?prep.auth.session, "restart requested by an agent");
        return crate::restart::ask(h, app, prep.auth.session);
    }
    let sid = prep.auth.session.ok_or(terminals::NO_SESSION)?;
    if req.tool.starts_with("browser_") {
        let key = h.read("browser_tool", move |host| host.session(sid).map(|s| s.key.clone())).flatten().ok_or("no such session")?;
        let (tx, answered) = std::sync::mpsc::channel();
        app.browser(key, req.tool.clone(), req.args.clone(), Box::new(move |said| {
            let _ = tx.send(said);
        }));
        return answered
            .recv_timeout(Duration::from_secs(35))
            .unwrap_or_else(|_| Err("the browser did not answer (is Moe's window open, and the page loaded?)".into()));
    }
    let (terms, cwd, title) = h
        .read("terminal_tool", move |host| (host.terminals.clone(), host.session(sid).map_or_else(|| host.new_session.cwd.clone(), |s| s.cwd.clone()), host.i18n.t("panel-terminal")))
        .ok_or("moe is closing")?;
    let wait = if req.tool == "read_terminal" { req.args["wait_for_output_ms"].as_u64().unwrap_or(0).min(30_000) } else { 0 };
    let new = wait == 0 || {
        let tab = req.args["tab_id"].as_str();
        let (before, until) = (terms.probe(sid, tab), Instant::now() + Duration::from_millis(wait));
        loop {
            if terms.probe(sid, tab) != before {
                break true;
            }
            if Instant::now() >= until {
                break false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let text = terminals::agent_tool(&terms, &req.tool, &req.args, sid, &cwd, title)?;
    Ok(if new { text } else { format!("[waited {wait}ms: no new output]\n\n{text}") })
}
