//! Git of the Changes panel (card MOE-1105): what the current app's pane and the `*_changes` commands of a client run. The rules are in
//! `moe_core::changes`. Everything here blocks: never on the actor or the window's thread.

use std::path::{Path, PathBuf};

use moe_core::blast_radius::BlastReport;
use moe_core::changes::{GitStatusInfo, parse_branch_status, parse_numstat};

/// (file, added, removed)
pub type Files = Vec<(String, u64, u64)>;

/// What git prints, and nothing when it refuses. Names come as they are, accents too.
pub(crate) fn git_out(cwd: &Path, args: &[&str]) -> String {
    std::process::Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(["-c", "core.quotepath=off"])
        .args(args)
        // To look takes no lock, or a commit of that moment is refused (MOE-1554).
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()
        .map_or_default(|o| String::from_utf8_lossy(&o.stdout).to_string())
}

/// Runs `bin` in `cwd` and answers what it said. It cannot ask for a password: there is nobody to type it.
pub fn run_cmd(cwd: &Path, bin: &str, args: &[String]) -> Result<String, String> {
    let resolved = moe_acp::which(bin).unwrap_or_else(|| PathBuf::from(bin));
    let out = std::process::Command::new(resolved)
        .args(args)
        .current_dir(cwd)
        .env("PATH", moe_acp::search_path())
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{bin}: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok(if stdout.is_empty() { stderr } else { stdout })
    } else {
        Err(if stderr.is_empty() { stdout } else { stderr })
    }
}

/// The top folder of the checkout `cwd` is in: the names git gives are from there. None outside a repository.
pub fn top(cwd: &Path) -> Option<PathBuf> {
    let out = git_out(cwd, &["rev-parse", "--show-toplevel"]);
    (!out.trim().is_empty()).then(|| PathBuf::from(out.trim_end_matches(['\n', '\r'])))
}

/// The changed files with their lines, the new ones at the end, and where the branch stands. A file that moved is one that left and one that
/// came: each has a name git takes back.
pub fn read(cwd: &Path) -> (Files, GitStatusInfo) {
    let mut files = parse_numstat(&git_out(cwd, &["diff", "--numstat", "--no-renames", "HEAD"]));
    let status = git_out(cwd, &["status", "--porcelain=v1", "--branch", "--no-renames"]);
    let (branch, has_upstream, ahead, behind, staged, untracked) = parse_branch_status(&status);
    let remote = git_out(cwd, &["remote", "get-url", "origin"]);
    let remote_url = (!remote.trim().is_empty()).then(|| remote.trim().to_string());
    for u in &untracked {
        if !files.iter().any(|(f, _, _)| f == u) {
            files.push((u.clone(), 0, 0));
        }
    }
    (files, GitStatusInfo { branch, has_upstream, ahead, behind, remote_url, staged, untracked })
}

pub fn file_diff(cwd: &Path, file: &str) -> String {
    git_out(cwd, &["diff", "HEAD", "--", file])
}

/// A file git does not know yet, as a diff that adds all of it.
pub fn new_file_diff(cwd: &Path, file: &str) -> String {
    git_out(cwd, &["diff", "--no-index", "--", "/dev/null", file])
}

/// Who else the changes of `cwd`, the top of a checkout of `project`, touch: as the map of its symbols has it, or by the words when there is none.
pub fn blast_radius(project: &Path, cwd: &Path, files: &Files) -> BlastReport {
    let mut diff = git_out(cwd, &["diff", "HEAD"]);
    // `git diff HEAD` skips untracked files: add them as all-added diffs.
    for f in git_out(cwd, &["ls-files", "--others", "--exclude-standard"]).lines() {
        diff.push_str(&new_file_diff(cwd, f));
    }
    // The map is of the project's own checkout, as it is now. Any other one is looked at from where it left.
    let left = (top(project).as_deref() != Some(cwd)).then(|| git_out(cwd, &["rev-parse", "HEAD"]).trim().to_string());
    of_diff(project, cwd, files, &diff, left.as_deref())
}

/// The same, for a diff that is there already. `left`: the revision it starts from, when it is not of the project's own checkout.
pub fn of_diff(project: &Path, cwd: &Path, files: &Files, diff: &str, left: Option<&str>) -> BlastReport {
    use moe_core::blast_radius::{analyze_blast_radius, mapped_blast_radius};
    match crate::code_map::touched(project, diff, left) {
        Some(touched) => mapped_blast_radius(files, diff, touched),
        None => analyze_blast_radius(cwd, files, diff),
    }
}
