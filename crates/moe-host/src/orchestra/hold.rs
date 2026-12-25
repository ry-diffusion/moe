//! The project checkout while an integrate tests its merge (MOE-1180, ADR 0165). The merge is made on a detached HEAD, so the base branch keeps naming
//! the last commit a gate confirmed: whoever starts from it or merges it by name (a new worktree, a worker's own `git merge develop`) never
//! gets a merge that may be undone. The branch moves only when the gate passes. Everything here runs git: off the actor.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::git;

/// The branch each held checkout goes back to, for whoever asks what is checked out meanwhile ([`checked_out`]).
fn held() -> std::sync::MutexGuard<'static, HashMap<PathBuf, String>> {
    static HELD: OnceLock<Mutex<HashMap<PathBuf, String>>> = OnceLock::new();
    HELD.get_or_init(Default::default).lock().unwrap_or_else(PoisonError::into_inner)
}

fn key(project: &Path) -> PathBuf {
    std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf())
}

/// The branch HEAD is on; None when it is detached.
pub fn attached(project: &Path) -> Option<String> {
    git(project, &["symbolic-ref", "--short", "-q", "HEAD"]).ok().filter(|b| !b.is_empty())
}

/// The branch the checkout is on, or the one it goes back to when the running integrate ends.
pub fn checked_out(project: &Path) -> Option<String> {
    attached(project).or_else(|| held().get(&key(project)).cloned())
}

/// Puts the checkout back on `branch`. Refuses, like `git switch`, when a local edit would be lost. No hooks: Moe only undoes its own step.
pub fn switch_back(project: &Path, branch: &str) -> Result<(), String> {
    git(project, &["-c", "core.hooksPath=/dev/null", "switch", "-q", "--ignore-other-worktrees", branch]).map(|_| ())
}

/// Why a merge whose gate passed is not in the branch.
#[derive(Debug, PartialEq, Eq)]
pub enum NotLanded {
    /// The branch moved during the gate: nothing was overwritten, and the checkout is on the branch again.
    Moved,
    /// A person looks: this is what happened.
    Stuck(String),
}

/// The checkout of `project` taken off `branch`. However the integrate ends, dropping it puts the checkout back when nobody else touched it.
pub struct Held {
    project: PathBuf,
    branch: String,
    base: String,
    /// The commit Moe left HEAD at.
    tip: String,
}

impl Held {
    /// Detaches HEAD at `base`, the commit `branch` is at. No file changes.
    pub fn take(project: &Path, branch: &str, base: &str) -> Result<Self, String> {
        held().insert(key(project), branch.into());
        let me = Self { project: project.into(), branch: branch.into(), base: base.into(), tip: base.into() };
        git(project, &["-c", "core.hooksPath=/dev/null", "switch", "-q", "--detach", base])?;
        Ok(me)
    }

    /// Merges `target` on the detached HEAD, with the message it would have on the branch.
    pub fn merge(&mut self, target: &str) -> Result<(), String> {
        git(&self.project, &["merge", "--no-ff", "--no-edit", "--into-name", &self.branch, target])?;
        self.tip = git(&self.project, &["rev-parse", "HEAD"])?;
        Ok(())
    }

    /// Whether HEAD is still as Moe left it.
    fn untouched(&self) -> bool {
        attached(&self.project).is_none() && git(&self.project, &["rev-parse", "HEAD"]).is_ok_and(|h| h == self.tip)
    }

    fn touched(&self) -> String {
        let Self { branch, tip, .. } = self;
        format!("the checkout changed meanwhile, so Moe left it as it is; {branch} does not have the merge {tip}. To go back by hand, keep what was committed there (git branch <name>), then git switch {branch}")
    }

    /// The gate failed or there is nothing to test: the checkout goes back to the branch, without the merges.
    pub fn undo(self) -> Result<(), String> {
        if !self.untouched() {
            return Err(self.touched());
        }
        switch_back(&self.project, &self.branch).map_err(|e| format!("{} ({e})", self.touched()))
    }

    /// The gate passed: the branch moves to the merge, only if it is still where the integrate found it, and HEAD goes back on it.
    pub fn land(self) -> Result<(), NotLanded> {
        if !self.untouched() {
            return Err(NotLanded::Stuck(self.touched()));
        }
        let name = format!("refs/heads/{}", self.branch);
        if let Err(e) = git(&self.project, &["update-ref", "-m", "moe: integrate", &name, &self.tip, &self.base]) {
            let moved = git(&self.project, &["rev-parse", "--verify", "-q", &name]).map_or(true, |now| now != self.base);
            tracing::warn!(project = %self.project.display(), branch = %self.branch, moved, error = %e, "the tested merge did not land");
            let why = format!("{} could not move to the tested merge {}: {e}", self.branch, self.tip);
            self.undo().map_err(NotLanded::Stuck)?;
            return Err(if moved { NotLanded::Moved } else { NotLanded::Stuck(why) });
        }
        // The files are already the branch's. If this fails the merge landed all the same, and the next integrate says where the checkout is.
        if let Err(e) = git(&self.project, &["symbolic-ref", "-m", "moe: integrate", "HEAD", &name]) {
            tracing::warn!(project = %self.project.display(), error = %e, "the checkout stayed detached at the landed merge");
        }
        Ok(())
    }
}

impl Drop for Held {
    /// Also the way back of an error or a panic halfway.
    fn drop(&mut self) {
        if self.untouched()
            && let Err(e) = switch_back(&self.project, &self.branch)
        {
            tracing::warn!(project = %self.project.display(), error = %e, "the checkout did not go back to its branch");
        }
        held().remove(&key(&self.project));
    }
}
