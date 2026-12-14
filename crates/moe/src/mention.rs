//! The "@" popup of the composer, shell side: listing the project's files (git, a capped walk: I/O) and the refresh that runs it in the
//! background. The ranking, the bots and the cache live in `moe_ui::mention`.

use std::path::Path;
use std::process::Command;

use gpui::Context;
use moe_ui::mention::with_dirs;

use crate::app::Moe;

const WALK_CAP: usize = 20_000;

/// Every file of `dir` plus the directories above them (those end in "/"), relative paths.
/// Git repos: tracked + untracked-not-ignored; anything else: a capped walk.
pub fn list(dir: &Path) -> Vec<String> {
    let files = git_files(dir).unwrap_or_else(|| walk(dir));
    with_dirs(files)
}

fn git_files(dir: &Path) -> Option<Vec<String>> {
    let out = Command::new("git").arg("-C").arg(dir).args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).split('\0').filter(|s| !s.is_empty()).map(str::to_string).collect())
}

/// shortcut: stops at `WALK_CAP` entries (breadth is by directory order), upgrade when a big non-git folder matters.
fn walk(dir: &Path) -> Vec<String> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            if out.len() >= WALK_CAP {
                return out;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ty) = e.file_type() else { continue };
            if ty.is_dir() {
                if !matches!(name.as_str(), ".git" | "node_modules" | "target") {
                    stack.push(e.path());
                }
            } else if let Ok(rel) = e.path().strip_prefix(dir) {
                let s = rel.to_string_lossy();
                #[cfg(windows)]
                let s = s.replace('\\', "/");
                #[cfg(not(windows))]
                let s = s.into_owned();
                out.push(s);
            }
        }
    }
    out
}

impl Moe {
    /// The folder "@" lists: the current session's, else the app's.
    pub fn mention_dir(&self) -> std::path::PathBuf {
        self.cur().map_or_else(|| self.cwd.clone(), |s| s.cwd.clone())
    }

    /// Lists the folder in the background unless the cache is under 5 s old or a listing is running.
    pub fn mention_refresh(&mut self, cx: &mut Context<Self>) {
        let dir = self.mention_dir();
        if self.ui.mention_fresh(&dir) {
            return;
        }
        self.ui.mention_begin(dir.clone());
        cx.spawn(async move |this, cx| {
            let d = dir.clone();
            let files = cx.background_executor().spawn(async move { list(&d) }).await;
            this.update(cx, |t, cx| {
                tracing::debug!(dir = %dir.display(), n = files.len(), "listed files for @");
                t.ui.mention_done(dir, files);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
