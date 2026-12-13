//! The one handler of the sessions MCP's Host-only tools (card #541, ADR 0053 and the amendment to ADR 0062).
//!
//! The desktop and the daemon both call [`serve_prepared`] after the Host has proven the caller and run the role guard
//! ([`crate::host::Host::mcp_prepare`]). It has no GPUI and no thread of its own: it is a future over the Host handle, so the
//! daemon blocks on it on its connection thread and the shell spawns it. What only a window can do (forget a deleted session in
//! the navigation, caches and selection) is returned as a [`UiEffect`] that the daemon ignores and the shell applies.
//!
//! A tool this handler does not serve returns `None`: the shell keeps its own arm for it (`start_session`, `send_message` and others) and the daemon
//! answers "not available in the daemon yet" until that tool moves here too.

use serde_json::Value;

use crate::actor::HostHandle;
use crate::mcp::McpPrepared;
use crate::sessions::Deleted;

/// The tools [`serve_prepared`] answers.
pub const SERVED: [&str; 8] = [
    "list_sessions",
    "get_session",
    "artifact",
    "update_plan",
    "mark_chapter",
    "wrap_up",
    "watch_pr",
    "dismiss_task",
];

/// What only a window does after a tool ran. The daemon ignores them (and logs them at debug).
#[derive(Debug)]
pub enum UiEffect {
    /// Sessions were deleted: forget them in the navigation, the caches and the selection.
    Deleted(Deleted),
}

/// The answer of a tool and the window-only effects it asks for.
#[derive(Debug)]
pub struct Served {
    pub text: Result<String, String>,
    pub effects: Vec<UiEffect>,
}

impl Served {
    fn text(text: Result<String, String>) -> Self {
        Self {
            text,
            effects: vec![],
        }
    }
}

/// Whether [`serve_prepared`] answers `tool`.
pub fn serves(tool: &str) -> bool {
    SERVED.contains(&tool)
}

const CLOSING: &str = "moe is closing";

/// Runs `tool` for a caller the Host already proved. `None` when this handler does not serve the tool.
pub async fn serve_prepared(
    h: HostHandle,
    tool: String,
    args: Value,
    prep: McpPrepared,
) -> Option<Served> {
    let tool = tool.as_str();
    if !serves(tool) {
        return None;
    }
    if let Err(e) = prep.refused {
        return Some(Served::text(Err(e)));
    }
    let from = prep.auth.session;
    Some(match tool {
        "list_sessions" | "get_session" => {
            Served::text(prep.text.unwrap_or_else(|| Err("no answer".into())))
        }
        "artifact" => Served::text(
            h.call_async("mcp_artifact", move |host| {
                let r = host.publish_artifact(from, &args);
                if r.is_ok()
                    && let Some(sid) = from
                {
                    host.save(sid);
                }
                r
            })
            .await
            .unwrap_or_else(|| Err(CLOSING.into())),
        ),
        "update_plan" | "mark_chapter" | "wrap_up" => {
            let tool = tool.to_string();
            Served::text(
                h.call_async("mcp_transcript_tool", move |host| {
                    host.transcript_tool(&tool, from, &args)
                })
                .await
                .unwrap_or_else(|| Err(CLOSING.into())),
            )
        }
        "watch_pr" => match from {
            None => Served::text(Err("this tool only works from inside a Moe session".into())),
            Some(sid) => Served::text(
                h.call_async("mcp_watch_pr", move |host| host.watch_pr(sid, &args))
                    .await
                    .unwrap_or_else(|| Err(CLOSING.into())),
            ),
        },
        // Today's meaning, kept: dismissing deletes the session, through the one delete path.
        "dismiss_task" => match prep
            .target
            .unwrap_or_else(|| Err("session_id is required".into()))
        {
            Err(e) => Served::text(Err(e)),
            Ok(id) => match h
                .call_async("mcp_dismiss_task", move |host| {
                    host.delete_sessions(vec![id])
                })
                .await
            {
                None => Served::text(Err(CLOSING.into())),
                Some(deleted) => Served {
                    text: Ok(format!("session {id} dismissed")),
                    effects: vec![UiEffect::Deleted(deleted)],
                },
            },
        },
        _ => return None,
    })
}
