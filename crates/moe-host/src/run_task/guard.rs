//! The refusal of direct runs outside the adapters' permission path (card #824):
//!
//! - `moe task-guard`: Claude Code's `PreToolUse` hook for `Bash`. Hooks run in every permission mode, bypass included, so the model
//!   gets the refusal even when no permission is asked. It reads the hook's JSON on stdin and answers `deny` with the refusal text.
//!   It also refuses a file of the project edited by hand in the shell (MOE-1467, [`moe_core::tasks::by_hand`]).
//! - `moe tool-shim <program> <args>`: what the `npm`, `pnpm`, `yarn` and `bun` shims run (the `cargo` shim checks the same before it
//!   queues, see [`crate::cargo_shim`]). The shims are first on the agent's PATH, so Codex and AGY in any mode, and a command hidden
//!   in a script, are refused too: the message goes to stderr and the exit code is 2.
//!
//! Both only act for an agent Moe marked ([`moe_core::tasks::load::GUARD_ENV`]); a runner never is.

use std::io::Read as _;
use std::path::Path;

use moe_core::tasks::load::{by_hand_refusal, guard_on, refusal_in};

/// The programs that get a shim besides `cargo`.
pub const SHIMMED: &[&str] = &["npm", "pnpm", "yarn", "bun"];

/// The hook's answer for a `PreToolUse` input (None: let it run).
pub fn hook_answer(input: &serde_json::Value, guard: bool) -> Option<serde_json::Value> {
    if input["tool_name"].as_str().is_some_and(|t| t != "Bash") {
        return None;
    }
    let line = input["tool_input"]["command"].as_str()?;
    let cwd = input["cwd"].as_str().map(std::path::PathBuf::from).or_else(|| std::env::current_dir().ok())?;
    let reason = refusal_in(&cwd, line, guard).or_else(|| by_hand_refusal(&cwd, line, guard))?;
    Some(serde_json::json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason}}))
}

/// `moe task-guard`: the hook. Always exits 0 (an error here must never block the agent's shell).
pub fn hook_main() -> i32 {
    let mut s = String::new();
    if std::io::stdin().read_to_string(&mut s).is_err() {
        return 0;
    }
    let Ok(input) = serde_json::from_str::<serde_json::Value>(&s) else { return 0 };
    if let Some(answer) = hook_answer(&input, guard_on()) {
        println!("{answer}");
    }
    0
}

/// The refusal for `program args...` run by an agent in `cwd` (the shims), when it is a task.
pub fn shim_refusal(cwd: &Path, program: &str, args: &[String], guard: bool) -> Option<String> {
    let mut words = vec![program.to_string()];
    words.extend(args.iter().cloned());
    refusal_in(cwd, &moe_core::tasks::shell::join(&words), guard)
}

/// `moe tool-shim <program> <args>`: refuses a task run directly, else execs the real program (the first on PATH outside the shim
/// directory).
pub fn shim_main(args: &[String]) -> i32 {
    let Some(program) = args.first() else {
        eprintln!("usage: moe tool-shim <program> [args]");
        return 2;
    };
    let rest = &args[1..];
    let cwd = std::env::current_dir().unwrap_or_default();
    if let Some(msg) = shim_refusal(&cwd, program, rest, guard_on()) {
        eprintln!("{msg}");
        return 2;
    }
    let shim = crate::cargo_shim::shim_dir();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let Some(real) = std::env::split_paths(&path).filter(|d| *d != shim).map(|d| d.join(program)).find(|c| c.is_file()) else {
        eprintln!("moe: {program}: not found on PATH outside {}", shim.display());
        return 127;
    };
    let mut cmd = std::process::Command::new(real);
    cmd.args(rest);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        let e = cmd.exec();
        eprintln!("moe: {program}: {e}");
        126
    }
    #[cfg(not(unix))]
    match cmd.status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("moe: {program}: {e}");
            126
        }
    }
}

/// The shim script of `program` for executable `exe`.
pub fn script(exe: &Path, program: &str) -> String {
    let exe = exe.display().to_string().replace('\'', "'\\''");
    format!("#!/bin/sh\n# Moe's {program} shim (card #824): a declared task run directly is refused; run_task runs it.\nexec '{exe}' tool-shim {program} \"$@\"\n")
}
