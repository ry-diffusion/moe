//! Glue between Moe's sessions and the plugin host (WIT types, bundled plugin folder, change counters).
//! Moved from the shell's `app/plugins.rs` as it was (card #354).

use std::path::PathBuf;

use moe_core::Next;
use moe_core::orchestrator::{Decision, StopWhy};
use moe_plugins::wit;

use crate::session::Session;

/// Bundled plugins: in the .app's Resources, or the repo's assets when running from cargo.
pub fn builtin_plugins_dir() -> PathBuf {
    let bundled = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("../Resources/plugins")));
    bundled.filter(|d| d.is_dir()).unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/plugins")))
}

pub fn wit_session(s: &Session) -> wit::Session {
    let u = &s.t.usage;
    wit::Session {
        id: s.id,
        title: s.display_title().to_string(),
        project: s.folder(),
        cwd: s.cwd.display().to_string(),
        agent: s.agent.code().to_string(),
        branch: s.branch(),
        acp_id: s.acp_id.clone(),
        usage: wit::Usage {
            cost_usd: u.cost.as_ref().filter(|(_, c)| c == "USD").map(|(a, _)| *a),
            tokens: u.tokens,
            turns: u.turns,
            agent_secs: u.agent_secs,
            context: if u.ctx_size > 0 { u.ctx_used as f32 / u.ctx_size as f32 } else { 0. },
        },
        last_message: s.t.last_agent_text().map(str::to_string),
    }
}

pub fn wit_decision(d: &Decision) -> (wit::Decision, Option<String>) {
    match d {
        Decision::Done => (wit::Decision::Done, None),
        Decision::Continue(Next::FixNow { what }) => (wit::Decision::FixNow, Some(what.clone())),
        Decision::Continue(Next::Verify) => (wit::Decision::Verify, None),
        Decision::Continue(Next::NextStep { step, .. }) => (wit::Decision::NextStep, Some(step.clone())),
        Decision::Continue(Next::Resume) => (wit::Decision::Resume, None),
        Decision::Stop { reason: StopWhy::Loop { what, .. } } => (wit::Decision::Loop, Some(what.clone())),
        Decision::Stop { reason: StopWhy::RoundLimit } => (wit::Decision::RoundLimit, None),
        Decision::Stop { reason: StopWhy::Cancelled } => (wit::Decision::Cancelled, None),
        Decision::Stop { reason: StopWhy::Refused } => (wit::Decision::Refused, None),
    }
}

/// What the plugin host's counters (ui, cards) moving since `seen` ask of the app: (repaint, reload the cards cache).
pub fn plugin_changes(seen: (u64, u64), now: (u64, u64)) -> (bool, bool) {
    (now.0 != seen.0, now.1 != seen.1)
}

#[cfg(test)]
mod tests {
    use super::plugin_changes;

    #[test]
    fn a_busy_toggle_repaints_but_does_not_reload_cards() {
        // The host's ui version moved (busy mark, band), its cards version did not.
        assert_eq!(plugin_changes((3, 7), (4, 7)), (true, false));
        assert_eq!(plugin_changes((3, 7), (3, 7)), (false, false));
        // A plugin command that changed cards reloads them.
        assert_eq!(plugin_changes((3, 7), (3, 8)), (false, true));
    }
}
