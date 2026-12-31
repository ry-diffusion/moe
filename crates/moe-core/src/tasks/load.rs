//! Reads a folder's tasks (card #824): its project root, its `.moe/tasks.toml` and Moe's defaults. The Host (`run_task`), the
//! adapters (the refusal in the agent's permission path) and the shims (`moe task-guard`, the `cargo`/`npm` shims) all load tasks
//! here, so they agree on what a task is.

use std::path::{Path, PathBuf};

use super::{NodeRunner, Project, TaskDef, TasksFile};

/// The environment variable Moe sets on an agent whose direct runs are refused (the `run_task` setting is on).
pub const GUARD_ENV: &str = "MOE_TASK_GUARD";

/// The root of the project `cwd` is in: the nearest folder up with a `.moe/tasks.toml`, else with `.git`, else `cwd`.
pub fn project_root(cwd: &Path) -> PathBuf {
    for dir in cwd.ancestors() {
        if dir.join(super::TASKS_FILE).is_file() {
            return dir.to_path_buf();
        }
        if dir.join(".git").exists() {
            return dir.to_path_buf();
        }
    }
    cwd.to_path_buf()
}

/// What the default tasks need to know of a folder.
pub fn detect(root: &Path) -> Project {
    let node = root.join("package.json").is_file().then(|| {
        if root.join("pnpm-lock.yaml").is_file() {
            NodeRunner::Pnpm
        } else if root.join("yarn.lock").is_file() {
            NodeRunner::Yarn
        } else if root.join("bun.lockb").is_file() || root.join("bun.lock").is_file() {
            NodeRunner::Bun
        } else {
            NodeRunner::Npm
        }
    });
    let package = node.and_then(|_| std::fs::read_to_string(root.join("package.json")).ok());
    let playwright = package.is_some_and(|p| p.contains("\"@playwright/test\""));
    Project { cargo: root.join("Cargo.toml").is_file(), node, playwright }
}

/// A project's tasks file, its tasks (declared, then the defaults) and the parse error when the file is broken (then only the
/// defaults apply, and the model is told).
#[derive(Debug, Clone)]
pub struct ProjectTasks {
    pub root: PathBuf,
    pub file: Option<TasksFile>,
    pub tasks: Vec<TaskDef>,
    pub error: Option<String>,
}

pub fn project_tasks(cwd: &Path) -> ProjectTasks {
    let root = project_root(cwd);
    let (file, error) = match std::fs::read_to_string(root.join(super::TASKS_FILE)) {
        Ok(text) => match TasksFile::parse(&text) {
            Ok(f) => (Some(f), None),
            Err(e) => {
                tracing::warn!(root = %root.display(), error = %e, "tasks.toml does not parse; only Moe's default tasks apply");
                (None, Some(e.to_string()))
            }
        },
        Err(_) => (None, None),
    };
    let tasks = super::effective(file.as_ref(), detect(&root));
    ProjectTasks { root, file, tasks, error }
}

/// Whether the project lets the refusal of direct runs apply (it did not set `enforce = false`).
pub fn enforced(p: &ProjectTasks) -> bool {
    p.file.as_ref().and_then(|f| f.enforce) != Some(false)
}

/// The refusal for running `line` in `cwd` directly, when it runs a task and the refusal is on: `guard` is whether Moe turned it on
/// for this agent ([`GUARD_ENV`]).
pub fn refusal_in(cwd: &Path, line: &str, guard: bool) -> Option<String> {
    if !guard {
        return None;
    }
    let p = project_tasks(cwd);
    if !enforced(&p) {
        return None;
    }
    let d = super::find_direct(line, &p.tasks)?;
    tracing::info!(cwd = %cwd.display(), command = %d.command, task = %d.task, "direct run of a task refused");
    Some(super::refusal(&d))
}

/// What a `line` edits by hand in the project (MOE-1467), when that is refused: under the same switches as [`refusal_in`].
pub fn by_hand_in(cwd: &Path, line: &str, guard: bool) -> Option<super::by_hand::ByHand> {
    if !guard {
        return None;
    }
    let edit = super::by_hand::find(line, cwd, &project_root(cwd))?;
    if !enforced(&project_tasks(cwd)) {
        return None;
    }
    tracing::info!(cwd = %cwd.display(), files = ?edit.files, "an edit through the shell refused");
    Some(edit)
}

/// Whether a `line` of a script only reads files, which its own functions do (MOE-1504), and that is refused: under the same switches.
pub fn only_reads_in(cwd: &Path, line: &str, guard: bool) -> bool {
    let only = guard && super::by_hand::only_reads(line, cwd) && enforced(&project_tasks(cwd));
    if only {
        tracing::info!(cwd = %cwd.display(), line, "a reading through the shell refused");
    }
    only
}

/// The refusal of [`by_hand_in`] for Claude: it names Claude's own tools.
pub fn by_hand_refusal(cwd: &Path, line: &str, guard: bool) -> Option<String> {
    by_hand_in(cwd, line, guard).map(|e| super::by_hand::refusal(&e))
}

/// Whether this process runs as an agent whose direct runs are refused.
pub fn guard_on() -> bool {
    std::env::var(GUARD_ENV).is_ok_and(|v| v == "1")
}

/// Claude Code's settings with the `PreToolUse` hook on Bash that runs `<exe> task-guard` (merged into `extra`, the signature
/// settings, when given). Hooks run in every permission mode, so bypass is covered too.
pub fn claude_hook_settings(exe: &Path, extra: Option<&str>) -> String {
    let mut v: serde_json::Value = extra.and_then(|e| serde_json::from_str(e).ok()).filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!({}));
    let cmd = format!("{} task-guard", super::shell::quote(&exe.display().to_string()));
    v["hooks"]["PreToolUse"] = serde_json::json!([{"matcher": "Bash", "hooks": [{"type": "command", "command": cmd, "timeout": 10}]}]);
    v.to_string()
}
