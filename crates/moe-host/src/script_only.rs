//! Whether a conversation works only by `script` (MOE-1466, MOE-1480, MOE-1550). The setting decides for a new one, which keeps it
//! until the person changes that one (MOE-1472). One from before the script passes to it with its next message (MOE-1479).

use moe_acp::AgentKind;

use crate::store;

const SETTING: &str = "script_only";

pub fn enabled() -> bool {
    store::setting(SETTING).as_deref() != Some("off")
}

pub fn set_enabled(on: bool) {
    tracing::info!(on, "script_only setting");
    store::set_setting("script only", SETTING, if on { "on" } else { "off" });
}

/// Whether a conversation that began may pass to the script, or leave it. One of agy keeps the tools it began with.
pub fn changes(agent: AgentKind) -> bool {
    agent != AgentKind::Agy
}

/// What was kept for the conversation of `session_key`.
pub fn kept(session_key: &str) -> Option<bool> {
    store::setting(&format!("{SETTING}:{session_key}")).map(|kept| kept == "on")
}

/// For the conversation of `session_key`. `fresh`: it has nothing to resume. One that has, and of which nothing was kept, is from before.
pub fn of(session_key: &str, fresh: bool) -> bool {
    kept(session_key).unwrap_or_else(|| fresh && enabled())
}

/// Keeps it for this conversation, whatever the setting says later.
pub fn keep(session_key: &str, on: bool) {
    store::set_setting("script only, of a conversation", &format!("{SETTING}:{session_key}"), if on { "on" } else { "off" });
}
