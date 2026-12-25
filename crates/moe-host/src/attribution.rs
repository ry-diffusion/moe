//! The "signature in commits and PRs" setting (card #496, ADR 0057): one value for every engine Moe starts, global with an
//! optional override per project. The default is none. The Host reads and writes it (ADR 0053); a session's connect
//! step puts the effective value in `_meta.moe.attribution` and each adapter turns it into its engine's control.

use std::path::Path;

use moe_acp::Attribution;

use crate::{orchestra, store};

const MODE: &str = "attribution";
const COMMIT: &str = "attribution_commit";
const PR: &str = "attribution_pr";

/// The global value: what a project without its own override uses.
pub fn global() -> Attribution {
    Attribution::from_parts(store::setting(MODE).as_deref(), &store::setting(COMMIT).unwrap_or_default(), &store::setting(PR).unwrap_or_default())
}

/// The two custom texts as stored, whatever the mode is (they stay when the user switches away and back).
pub fn global_texts() -> (String, String) {
    (store::setting(COMMIT).unwrap_or_default(), store::setting(PR).unwrap_or_default())
}

/// Sets the global value. The custom texts are only written with `Custom`, so switching to None and back keeps them.
pub fn set_global(a: &Attribution) {
    tracing::info!(mode = a.code(), "signature setting changed (global)");
    store::set_setting("signature mode", MODE, a.code());
    if let Attribution::Custom { commit, pr } = a {
        set_global_texts(commit, pr);
    }
}

pub fn set_global_texts(commit: &str, pr: &str) {
    store::set_setting("signature commit text", COMMIT, commit);
    store::set_setting("signature pr text", PR, pr);
}

/// The project's own value, or None when it follows the global one. A project on custom text without texts of its own
/// uses the global texts.
pub fn project_override(project: &Path) -> Option<Attribution> {
    let mode = orchestra::project_pick(project, MODE)?;
    let (g_commit, g_pr) = global_texts();
    Some(Attribution::from_parts(Some(&mode), &orchestra::project_pick(project, COMMIT).unwrap_or(g_commit), &orchestra::project_pick(project, PR).unwrap_or(g_pr)))
}

/// Sets the project's value, or with None clears it back to the global one.
pub fn set_project(project: &Path, a: Option<&Attribution>) {
    tracing::info!(project = %project.display(), mode = a.map(Attribution::code), "signature setting changed (project)");
    orchestra::set_project_pick(project, MODE, a.map(Attribution::code));
    orchestra::set_project_pick(project, COMMIT, a.map(Attribution::commit_text));
    orchestra::set_project_pick(project, PR, a.map(Attribution::pr_text));
}

/// The mode a project shows when it has none of its own.
pub const FOLLOW: &str = "follow";

/// The mode of a project ([`FOLLOW`]: the global one), or the global one with `None`.
pub fn mode_of(project: Option<&Path>) -> &'static str {
    match project {
        None => global().code(),
        Some(p) => project_override(p).map_or(FOLLOW, |a| a.code()),
    }
}

/// Picks a mode; the texts already typed stay for later.
pub fn pick_mode(project: Option<&Path>, code: &str) {
    match project {
        None => {
            let (commit, pr) = global_texts();
            set_global(&Attribution::from_parts(Some(code), &commit, &pr));
        }
        // Custom on a project starts from the global texts (an empty pair means "the global ones").
        Some(p) => set_project(p, (code != FOLLOW).then(|| Attribution::from_parts(Some(code), "", "")).as_ref()),
    }
}

/// What an agent started for `project` signs with: the project's override, else the global value, else none.
pub fn effective(project: Option<&Path>) -> Attribution {
    project.and_then(project_override).unwrap_or_else(global)
}

/// Whether the engine can honour the setting, so the UI never promises more than it does (card #496).
/// Claude Code has `--settings`. Codex adds its trailer from a workspace policy the `ChatGPT` account sets on the
/// server (`commit_attribution_enabled`), with no flag or config key to change it from here. Antigravity's CLI
/// carries no trailer text and has no setting for one.
pub fn engine_honours(agent: moe_acp::AgentKind) -> bool {
    matches!(agent, moe_acp::AgentKind::Claude)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_none_then_global_then_project_override() {
        // A project path no other test uses: the settings cache is shared by the whole test process.
        let p = Path::new("/nonexistent/496-attribution");
        assert_eq!(effective(Some(p)), Attribution::None);
        set_global(&Attribution::Custom { commit: "c".into(), pr: "p".into() });
        assert_eq!(effective(Some(p)), Attribution::Custom { commit: "c".into(), pr: "p".into() });
        set_project(p, Some(&Attribution::Agent));
        assert_eq!(effective(Some(p)), Attribution::Agent);
        assert_eq!(effective(None), Attribution::Custom { commit: "c".into(), pr: "p".into() });
        set_project(p, None);
        assert_eq!(project_override(p), None);
        assert_eq!(effective(Some(p)), global());
        set_global(&Attribution::None);
        assert_eq!(effective(Some(p)), Attribution::None);
    }

    #[test]
    fn only_claude_is_promised() {
        assert!(engine_honours(moe_acp::AgentKind::Claude));
        assert!(!engine_honours(moe_acp::AgentKind::Codex));
        assert!(!engine_honours(moe_acp::AgentKind::Agy));
    }
}
