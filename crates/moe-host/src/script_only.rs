//! Whether `script` is the only tool of a conversation of Claude (MOE-1466). The setting decides for a new one, which keeps it until the
//! person changes that one (MOE-1472).

use crate::store;

const SETTING: &str = "script_only";

pub fn enabled() -> bool {
    store::setting(SETTING).as_deref() != Some("off")
}

pub fn set_enabled(on: bool) {
    tracing::info!(on, "script_only setting");
    store::set_setting("script only", SETTING, if on { "on" } else { "off" });
}

/// For the conversation of `session_key`. `fresh`: it has nothing to resume. One that has, and of which nothing was kept, is from before.
pub fn of(session_key: &str, fresh: bool) -> bool {
    store::setting(&format!("{SETTING}:{session_key}")).map_or_else(|| fresh && enabled(), |kept| kept == "on")
}

/// Keeps it for this conversation, whatever the setting says later.
pub fn keep(session_key: &str, on: bool) {
    store::set_setting("script only, of a conversation", &format!("{SETTING}:{session_key}"), if on { "on" } else { "off" });
}
