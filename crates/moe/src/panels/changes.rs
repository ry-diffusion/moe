//! What the Alterações pane needs from the machine (card #687). The pane itself is `impl Ui` in `moe_ui::changes`; git runs here, in the
//! background, and its answers wait in `Panels` for the pane to read through `ShellReads::changes_view`.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

use gpui::{Context, Window};
use moe_ui::changes::{ChangesView, GitStatusInfo};

use crate::app::Moe;

pub(crate) fn git_out(cwd: &Path, args: &[&str]) -> String {
    std::process::Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .output()
        .ok()
        .map_or_default(|o| String::from_utf8_lossy(&o.stdout).to_string())
}

fn run_cmd(cwd: &Path, bin: &str, args: &[String]) -> Result<String, String> {
    let resolved = moe_acp::which(bin).unwrap_or_else(|| std::path::PathBuf::from(bin));
    let out = std::process::Command::new(resolved)
        .args(args)
        .current_dir(cwd)
        .env("PATH", moe_acp::search_path())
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

/// `git diff --numstat` lines as (file, added, removed); binary files ("-") count 0.
fn parse_numstat(out: &str) -> Vec<(String, u64, u64)> {
    out.lines()
        .filter_map(|l| {
            let mut it = l.split('\t');
            let (a, r, f) = (it.next()?, it.next()?, it.next()?);
            Some((f.to_string(), a.parse().unwrap_or(0), r.parse().unwrap_or(0)))
        })
        .collect()
}

/// Parses `git status --porcelain=v1 --branch` into branch, upstream, ahead/behind, staged set,
/// and untracked files.
pub(crate) fn parse_branch_status(out: &str) -> (String, bool, u64, u64, HashSet<String>, Vec<String>) {
    let (mut branch, mut has_upstream, mut ahead, mut behind) = (String::new(), false, 0, 0);
    let (mut staged, mut untracked) = (HashSet::new(), Vec::new());
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            let head = rest.split(" [").next().unwrap_or(rest);
            if head.starts_with("HEAD (no branch)") {
                // Detached HEAD: no branch, so push/PR stay disabled by the empty-branch guards.
                branch = String::new();
            } else if let Some((local, _)) = head.split_once("...") {
                branch = local.trim().to_string();
                has_upstream = true;
            } else {
                branch = head.trim_start_matches("No commits yet on ").trim().to_string();
            }
            if let Some(bracket) = rest.split_once(" [").map(|(_, b)| b.trim_end_matches(']')) {
                for part in bracket.split(',') {
                    let part = part.trim();
                    if let Some(n) = part.strip_prefix("ahead ") {
                        ahead = n.trim().parse().unwrap_or(0);
                    } else if let Some(n) = part.strip_prefix("behind ") {
                        behind = n.trim().parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }
        if line.len() < 4 {
            continue;
        }
        let bytes = line.as_bytes();
        let (x, y) = (bytes[0] as char, bytes[1] as char);
        let raw_path = line[3..].trim();
        let path = raw_path.rsplit_once(" -> ").map_or(raw_path, |(_, to)| to).trim_matches('"').to_string();
        if x == '?' && y == '?' {
            untracked.push(path);
        } else if x != ' ' {
            staged.insert(path);
        }
    }
    (branch, has_upstream, ahead, behind, staged, untracked)
}

fn fetch_git_status(cwd: &Path) -> GitStatusInfo {
    let status = git_out(cwd, &["status", "--porcelain=v1", "--branch"]);
    let (branch, has_upstream, ahead, behind, staged, untracked) = parse_branch_status(&status);
    let remote = git_out(cwd, &["remote", "get-url", "origin"]);
    let remote_url = (!remote.trim().is_empty()).then(|| remote.trim().to_string());
    GitStatusInfo { branch, has_upstream, ahead, behind, remote_url, staged, untracked }
}

impl Moe {
    pub(crate) fn trigger_changes_refresh(&mut self) {
        self.panels.changes = None;
    }

    pub(crate) fn run_git_action(&mut self, cwd: std::path::PathBuf, bin: &'static str, args: Vec<String>, ok_msg: String, clear_commit: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.panels.git_action_busy {
            return;
        }
        self.panels.git_action_busy = true;
        self.ui.changes.git_action_msg = None;
        self.ui.changes.confirm_base = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let res = cx.background_executor().spawn(async move { run_cmd(&cwd, bin, &args) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.panels.git_action_busy = false;
                match res {
                    Ok(out) => {
                        let msg = if out.is_empty() { ok_msg } else { out.lines().next().unwrap_or(&ok_msg).to_string() };
                        this.ui.changes.git_action_msg = Some((false, msg));
                        if clear_commit {
                            this.panels.commit_input.update(cx, |s, cx| {
                                s.set_value(String::new(), window, cx);
                            });
                        }
                        this.trigger_changes_refresh();
                    }
                    Err(e) => {
                        this.ui.changes.git_action_msg = Some((true, e));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }


    /// The pane moved to another session or folder: the git data of the old one is dropped. True when it did.
    pub(crate) fn changes_scope(&mut self, sid: u64) -> bool {
        let cwd = self.sessions().get(sid).map_or_else(|| self.cwd.clone(), |s| s.cwd().to_path_buf());
        let scope = (sid, cwd);
        if self.panels.changes_scope.as_ref() == Some(&scope) {
            return false;
        }
        self.panels.changes_scope = Some(scope);
        self.panels.changes = None;
        self.panels.git_info = None;
        true
    }

    /// git runs in the background (never in render): on the 3 s staleness check, and when the open file changes.
    pub(crate) fn changes_refresh(&mut self, sid: u64, open: Option<String>, cx: &mut Context<Self>) {
        let cwd = self.sessions().get(sid).map_or_else(|| self.cwd.clone(), |s| s.cwd().to_path_buf());
        let stale = self.panels.changes.as_ref().is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(3));
        let need_diff = open.as_ref().is_some_and(|f| self.panels.change_diff.as_ref().is_none_or(|(d, _)| d != f));
        if !(stale || need_diff) || self.panels.changes_busy {
            return;
        }
        self.panels.changes_busy = true;
        let (scope, file) = ((sid, cwd.clone()), open);
        cx.spawn(async move |this, cx| {
            let (files, info, diff) = cx
                .background_executor()
                .spawn(async move {
                    let mut files = parse_numstat(&git_out(&cwd, &["diff", "--numstat", "HEAD"]));
                    let info = fetch_git_status(&cwd);
                    for u in &info.untracked {
                        if !files.iter().any(|(f, _, _)| f == u) {
                            files.push((u.clone(), 0, 0));
                        }
                    }
                    let diff = file.map(|f| {
                        let text = git_out(&cwd, &["diff", "HEAD", "--", &f]);
                        (f, text)
                    });
                    (files, info, diff)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.panels.changes_busy = false;
                // The panel moved to another session or folder meanwhile: drop the stale answer.
                if this.panels.changes_scope.as_ref() == Some(&scope) {
                    this.panels.changes = Some((Instant::now(), files));
                    this.panels.git_info = Some(info);
                    this.panels.change_diff = diff;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What the pane draws for `sid`: git's last answer, the busy flags and the project's base branch.
    pub(crate) fn changes_view(&self, sid: u64) -> ChangesView {
        let cwd = self.sessions().get(sid).map_or_else(|| self.cwd.clone(), |s| s.cwd().to_path_buf());
        let project_root = self.project_of(sid).unwrap_or_else(|| cwd.clone());
        ChangesView {
            loaded: self.panels.changes.is_some(),
            files: self.panels.changes.as_ref().map_or_default(|(_, f)| f.clone()),
            info: self.panels.git_info.clone().unwrap_or_default(),
            busy: self.panels.git_action_busy,
            blast_busy: self.panels.blast_busy,
            diff: self.panels.change_diff.clone(),
            cwd,
            base_branch: moe_host::orchestra::base_branch(&project_root),
            blast_enabled: self.feat_blast_radius,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numstat_parses_counts_and_binaries() {
        assert_eq!(parse_numstat("3\t1\ta.rs\n-\t-\timg.png\nbad\n"), vec![("a.rs".into(), 3, 1), ("img.png".into(), 0, 0)]);
    }

    #[test]
    fn branch_status_parses_ahead_behind_staged_and_untracked() {
        let out = "## feat/x...origin/feat/x [ahead 2, behind 1]\nM  src/a.rs\n M src/b.rs\nA  src/c.rs\n?? notes.md\n";
        let (br, up, ahead, behind, staged, untracked) = parse_branch_status(out);
        assert_eq!((br.as_str(), up, ahead, behind), ("feat/x", true, 2, 1));
        assert!(staged.contains("src/a.rs") && staged.contains("src/c.rs") && !staged.contains("src/b.rs"));
        assert_eq!(untracked, vec!["notes.md"]);
    }

    #[test]
    fn detached_head_has_no_branch_so_push_and_pr_are_disabled() {
        let (br, up, ..) = parse_branch_status("## HEAD (no branch)\nM  a.rs\n");
        assert!(br.is_empty() && !up);
        // The panel disables Push and PR on `busy || branch.is_empty()`, and on_base needs a branch.
        let on_base = !br.is_empty() && moe_ui::changes::is_base_branch(&br, None);
        assert!(!on_base);
    }
}
