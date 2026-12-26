//! The agent environment Moe may inherit when it starts (card MOE-1182): `open` hands the caller's environment to the app, so a Moe
//! reopened from an agent's terminal would pass that agent's guard, session and message token on to its gates, holders, agents and the
//! next restart. The app and the daemon drop it once, before their first thread.

use std::ffi::{OsStr, OsString};
use std::path::Path;

/// What Moe itself puts in the environment of an agent, a gate or a task. Every other `MOE_*` is a setting of whoever opened it.
const MOE_VARS: &[&str] = &[
    "MOE_BRANCH", "MOE_CARD", "MOE_GATE_BASE", "MOE_GATE_CACHE_DIR", "MOE_GATE_PHASE", "MOE_HEAVY_BUDGET", "MOE_HEAVY_HELD", "MOE_JOBSERVER",
    "MOE_LOCAL_TOP", "MOE_PREBUILT", "MOE_PROJECT", "MOE_RUN_TASK", "MOE_SESSION", "MOE_TASK_GUARD", "MOE_TASK_RUNNER", "MOE_TOKEN",
    "MOE_WARM_TARGET", "MOE_WORKTREE",
];

/// The `CLAUDE_CODE_*` that configure login, the network or the user's shell. Every other one describes a running agent.
const CLAUDE_SETTINGS: &[&str] = &[
    "CLAUDE_CODE_API_KEY_HELPER_TTL_MS", "CLAUDE_CODE_CERT_STORE", "CLAUDE_CODE_CLIENT_CERT", "CLAUDE_CODE_CLIENT_KEY",
    "CLAUDE_CODE_CLIENT_KEY_PASSPHRASE", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "CLAUDE_CODE_GIT_BASH_PATH",
    "CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS", "CLAUDE_CODE_MAX_OUTPUT_TOKENS", "CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_PROXY_RESOLVES_HOSTS",
    "CLAUDE_CODE_SHELL", "CLAUDE_CODE_SKIP_BEDROCK_AUTH", "CLAUDE_CODE_SKIP_FOUNDRY_AUTH", "CLAUDE_CODE_SKIP_VERTEX_AUTH",
    "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_FOUNDRY", "CLAUDE_CODE_USE_VERTEX",
];

/// What the environment of a running agent has besides.
const AGENT_VARS: &[&str] = &["AI_AGENT", "CLAUDECODE", "CLAUDE_EFFORT", "CLAUDE_PID", "GIT_EDITOR"];

/// The share of the machine Moe gives an agent; theirs only when `MOE_HEAVY_BUDGET` says Moe set them, the user's otherwise.
const BUDGET_VARS: &[&str] = &["CARGO_BUILD_JOBS", "NEXTEST_TEST_THREADS", "RUST_TEST_THREADS"];

/// Whether the variable `name` is an agent's context and not a setting. `budgeted`: the environment has `MOE_HEAVY_BUDGET`.
fn is_agents(name: &str, budgeted: bool) -> bool {
    if name.starts_with("CLAUDE_CODE_") {
        return !CLAUDE_SETTINGS.contains(&name);
    }
    MOE_VARS.contains(&name) || AGENT_VARS.contains(&name) || (budgeted && BUDGET_VARS.contains(&name))
}

/// `path` without the shim directory Moe puts first on an agent's PATH; `None` when it is not there.
fn without_shims(path: &OsStr, shim: &Path) -> Option<OsString> {
    std::env::split_paths(path).any(|d| d == shim).then(|| std::env::join_paths(std::env::split_paths(path).filter(|d| d != shim)).ok())?
}

/// Removes the inherited agent environment from this process, so that no child of it sees it.
///
/// # Safety
/// Call it from `main` before any thread exists: it writes the process environment.
#[allow(unsafe_code)]
pub unsafe fn strip() {
    let budgeted = std::env::var_os("MOE_HEAVY_BUDGET").is_some();
    let leaked: Vec<OsString> = std::env::vars_os().map(|(k, _)| k).filter(|k| k.to_str().is_some_and(|k| is_agents(k, budgeted))).collect();
    let path = std::env::var_os("PATH").and_then(|p| without_shims(&p, &crate::cargo_shim::shim_dir()));
    // SAFETY: the caller guarantees no other thread reads or writes the environment.
    unsafe {
        for name in leaked {
            std::env::remove_var(name);
        }
        if let Some(path) = path {
            std::env::set_var("PATH", path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_logins_and_proxies_stay() {
        let logins = [
            "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_BASE_URL", "OPENAI_API_KEY", "CLAUDE_CONFIG_DIR", "CODEX_HOME",
            "HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY", "ALL_PROXY", "https_proxy", "SSH_AUTH_SOCK", "PATH", "HOME",
        ];
        for name in CLAUDE_SETTINGS.iter().chain(&logins).chain(BUDGET_VARS).chain(&["MOE_ACP_CLAUDE", "MOE_LOG", "MOE_WEB_HOSTS", "MOE_ENGINE_PROGRAM"]) {
            assert!(!is_agents(name, false), "{name}");
        }
    }

    #[test]
    fn agent_context_goes() {
        for name in MOE_VARS.iter().chain(AGENT_VARS).chain(&["CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_MESSAGING_TOKEN", "CLAUDE_CODE_SUBAGENT_MODEL"]) {
            assert!(is_agents(name, false), "{name}");
        }
        assert!(BUDGET_VARS.iter().all(|name| is_agents(name, true)));
    }

    #[test]
    fn only_the_shim_directory_leaves_the_path() {
        let join = |dirs: &[&str]| std::env::join_paths(dirs).unwrap();
        assert_eq!(without_shims(&join(&["/q/bin", "/usr/bin", "/bin"]), Path::new("/q/bin")), Some(join(&["/usr/bin", "/bin"])));
        assert_eq!(without_shims(&join(&["/usr/bin"]), Path::new("/q/bin")), None);
    }

    /// The process test: this test binary starts itself with an agent's environment, strips it and runs `env` as the child.
    #[cfg(unix)]
    #[test]
    fn a_child_of_a_stripped_process_does_not_get_the_agent_environment() {
        const CHILD: &str = "INHERITED_ENV_1182_CHILD";
        if std::env::var_os(CHILD).is_some() {
            // SAFETY: a process of its own that runs only this test; nothing else touches the environment.
            #[allow(unsafe_code)]
            unsafe {
                strip();
            }
            assert!(std::process::Command::new("/usr/bin/env").status().unwrap().success());
            return;
        }
        let name = "inherited_env::tests::a_child_of_a_stripped_process_does_not_get_the_agent_environment";
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env(CHILD, "1")
            .env("MOE_TASK_GUARD", "1")
            .env("CLAUDE_CODE_SESSION_ID", "leaked")
            .env("MOE_GATE_NO_CACHE", "1")
            .output()
            .unwrap();
        let env = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{env}{}", String::from_utf8_lossy(&out.stderr));
        assert!(env.lines().any(|l| l == "MOE_GATE_NO_CACHE=1"), "{env}");
        assert!(!env.lines().any(|l| l.starts_with("MOE_TASK_GUARD=") || l.starts_with("CLAUDE_CODE_SESSION_ID=")), "{env}");
    }
}
