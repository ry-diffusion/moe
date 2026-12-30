//! Whether `script` is the only tool of a conversation of Claude (MOE-1466). The setting decides for a new one, which keeps it to its end:
//! its history names the tools it began with.

use crate::store;

const SETTING: &str = "script_only";

pub fn enabled() -> bool {
    store::setting(SETTING).as_deref() == Some("on")
}

pub fn set_enabled(on: bool) {
    tracing::info!(on, "script_only setting");
    store::set_setting("script only", SETTING, if on { "on" } else { "off" });
}

/// For the conversation of `session_key` that connects now. `fresh`: it has nothing to resume.
pub fn of(session_key: &str, fresh: bool) -> bool {
    let key = format!("{SETTING}:{session_key}");
    let was = store::setting(&key).as_deref() == Some("on");
    if !fresh {
        return was;
    }
    let now = enabled();
    if now != was {
        store::set_setting("script only, of a conversation", &key, if now { "on" } else { "off" });
    }
    now
}
