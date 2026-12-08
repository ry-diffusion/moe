use std::path::Path;

use gpui::Context;

use crate::app::Moe;
use crate::store;
use super::consequences::DiffRevision;
use super::{base_branch, git, run_integrate_gates, GateConfig, short, clean_integrate_target, remove_worktree, NO_SPACE};

const REFRESH_CONSEQUENCES: &str = "the base or card branch changed; recomputing the pre-integrate consequences report";

/// Merges the assessed commit and runs the gates on the result. Refuses a dirty
/// checkout or a changed revision.
pub(super) fn integrate_branch(project: &Path, branch: &str, worktree: Option<&Path>, revision: &DiffRevision) -> Result<String, String> {
    let base = base_branch(project);
    // Read the gate config from the base checkout now: after the merge the toml is the card's.
    let config = GateConfig::read(project, project);
    let r = integrate_with(project, branch, base.clone(), Some(revision), |p| run_integrate_gates(p, &config));
    // Resolve trivial conflicts as before, then assess the updated branch before retrying.
    match (&r, worktree, base) {
        (Err(e), Some(wt), Some(base)) if e.starts_with("merge conflict") && wt.is_dir() => match update_branch(wt, &base) {
            Ok(()) => {
                tracing::info!(branch, base, "merge conflict resolved; refreshing the consequences report before retrying");
                Err(REFRESH_CONSEQUENCES.into())
            }
            Err(e2) => {
                tracing::info!(branch, error = %e2, "merge conflict is not trivial; the card goes back to building");
                Err(e2)
            }
        },
        _ => r,
    }
}

/// What to do with a conflicted merge of the base into a card branch.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ConflictAction {
    /// Nothing is left that a person must resolve: commit and retry the integrate.
    Retry,
    /// These files conflict for real: back to building with the list.
    SendBack(Vec<String>),
}

/// `unmerged` is (file, has `merge=union` in .gitattributes). Union files never need a person.
pub(crate) fn conflict_action(merged_cleanly: bool, unmerged: &[(String, bool)]) -> ConflictAction {
    let real: Vec<String> = unmerged.iter().filter(|(_, union)| !union).map(|(f, _)| f.clone()).collect();
    if merged_cleanly || real.is_empty() { ConflictAction::Retry } else { ConflictAction::SendBack(real) }
}

/// Merges `base` into the card branch checked out in `wt`; Err names the files left in conflict.
fn update_branch(wt: &Path, base: &str) -> Result<(), String> {
    let r = git(wt, &["merge", "--no-edit", base]);
    let merged = r.is_ok();
    // Failing without a merge in progress is not a conflict (local or untracked files in the way): never commit then.
    if let Err(e) = &r
        && git(wt, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).is_err()
    {
        return Err(format!("could not merge {base} into the card branch: {e}"));
    }
    let files = if merged { String::new() } else { git(wt, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default() };
    let unmerged: Vec<(String, bool)> = files.lines().map(|f| (f.to_string(), git(wt, &["check-attr", "merge", "--", f]).is_ok_and(|o| o.ends_with(": union")))).collect();
    match conflict_action(merged, &unmerged) {
        ConflictAction::Retry if merged => Ok(()),
        ConflictAction::Retry => git(wt, &["add", "-A"]).and_then(|_| git(wt, &["commit", "--no-edit"])).map(|_| ()).inspect_err(|_| {
            let _ = git(wt, &["merge", "--abort"]);
        }),
        ConflictAction::SendBack(real) => {
            let _ = git(wt, &["merge", "--abort"]);
            Err(format!("merge conflict with {base} in: {}", real.join(", ")))
        }
    }
}

fn integrate_with(project: &Path, branch: &str, base: Option<String>, revision: Option<&DiffRevision>, gates: impl FnOnce(&Path) -> (bool, String)) -> Result<String, String> {
    let current = git(project, &["symbolic-ref", "--short", "HEAD"]).unwrap_or_default();
    if let Some(base) = base
        && current != base
    {
        return Err(format!("the project checkout is on {current}, not on the base branch {base}; Moe will not merge elsewhere or switch your checkout. Ask the user to switch to {base} (or change the base branch)"));
    }
    if !git(project, &["status", "--porcelain"])?.is_empty() {
        return Err("the project checkout has uncommitted changes; commit or stash them first, Moe will not merge over them".into());
    }
    let head = git(project, &["rev-parse", "HEAD"])?;
    let target = if let Some(revision) = revision {
        let current_tip = git(project, &["rev-parse", "--verify", &format!("refs/heads/{branch}^{{commit}}")]).ok();
        if revision.base != head || current_tip.as_deref() != Some(revision.head.as_str()) {
            return Err(REFRESH_CONSEQUENCES.into());
        }
        revision.head.as_str()
    } else {
        branch
    };
    // A restart mid-integrate leaves the merge in without its gates having been checked.
    if git(project, &["merge-base", "--is-ancestor", target, "HEAD"]).is_ok() {
        return Err(format!("{branch} is already merged into {current}; gates not verified, check by hand"));
    }
    if let Err(e) = git(project, &["merge", "--no-ff", "--no-edit", target]) {
        let _ = git(project, &["merge", "--abort"]);
        return Err(format!("merge conflict: {e}"));
    }
    let merged = git(project, &["rev-parse", "HEAD"])?;
    let (ok, out) = gates(project);
    if !ok {
        // Gates run for minutes: undo only if the checkout is still exactly as the merge left
        // it, and with --keep, which refuses to overwrite local edits.
        let untouched = git(project, &["symbolic-ref", "--short", "HEAD"]).is_ok_and(|c| c == current) && git(project, &["rev-parse", "HEAD"]).is_ok_and(|h| h == merged);
        return Err(match untouched.then(|| git(project, &["reset", "--keep", &head])) {
            Some(Ok(_)) => format!("gates failed after the merge (merge undone):\n{out}"),
            _ => format!("gates failed after the merge, but the checkout changed meanwhile so the merge {merged} was left in; undo it by hand (git reset --keep {head}):\n{out}"),
        });
    }
    Ok(out)
}

/// An integrate that hit a full disk and whose merge was undone: the card stays ready.
fn is_no_space_undone(e: &str) -> bool {
    e.starts_with("gates failed after the merge (merge undone)") && e.contains(NO_SPACE)
}

impl Moe {
    pub(super) fn integrated(&mut self, id: i64, project: &Path, r: Result<String, String>, cx: &mut Context<Self>) {
        self.integrating = None;
        store::with("gate log", |db| db.log(id, "gate", super::resume::INTEGRATE_FINISHED));
        // Success or failure, the checkout is free again: commit the ADRs that waited.
        for (p, card, commit) in std::mem::take(&mut self.adr_deferred) {
            super::spawn_adr_commit(p, card, commit, cx);
        }
        match r {
            Ok(out) => {
                self.autopilot.nospace_free = None;
                store::with("gate log", |db| db.log(id, "gate", &format!("integrated: {}", short(&out, 1500))));
                self.autopilot_landed(id, project);
                let _ = self.move_card(id, "done", None, Some("merged and gates pass on the whole"), cx);
                if let Some(c) = store::read("card", |db| db.card(id)) {
                    store::with("release", |db| db.release(id));
                    if let Some(w) = c.worktree {
                        let (p, br) = (project.to_path_buf(), c.branch.clone().unwrap_or_default());
                        cx.background_executor().spawn(async move {
                            let _ = remove_worktree(&p, Path::new(&w), &br, id);
                        }).detach();
                    }
                }
            }
            Err(e) if e == REFRESH_CONSEQUENCES => {
                if let Some(card) = store::read("card", |db| db.card(id)) {
                    self.consequences_before_integrate(&card, false, cx);
                }
                store::with("gate log", |db| db.log(id, "gate", &e));
            }
            Err(e) => {
                store::with("gate log", |db| db.log(id, "gate", &format!("integration failed: {}", short(&e, 1500))));
                // A full disk is not a code error: only when the merge was undone (a left-in merge goes the normal way), the card stays ready and Autopilot retries once there is room.
                if is_no_space_undone(&e) {
                    // The private target is the biggest thing Moe owns here: drop it so the room comes back (ADR 0041).
                    let p = project.to_path_buf();
                    cx.background_executor().spawn(async move { clean_integrate_target(&p) }).detach();
                    // Retry only once free space has grown past what it was at the failure.
                    self.autopilot.nospace_free = super::autopilot::integrate_free_bytes(project);
                    tracing::warn!(card = id, "integrate stopped: {}", short(&e, 200));
                    let note = format!("{NO_SPACE}: integrate of card #{id} stopped (merge undone, card stays ready); free disk and integrate again. {}", short(e.lines().find(|l| l.starts_with(NO_SPACE)).unwrap_or(&e), 300));
                    store::with("no space note", |db| db.log(id, "note", &note));
                    self.notify_coordinator(project, format!("[moe] {note}"), false, cx);
                    cx.notify();
                    return;
                }
                let _ = self.move_card(id, "building", None, Some(&format!("integration failed: {}", short(&e, 800))), cx);
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn enospc_stops_integrate_only_when_the_merge_was_undone() {
        let full = format!("{NO_SPACE}: 1.0 GB livres (gates: x)");
        assert!(super::is_no_space_undone(&format!("gates failed after the merge (merge undone):\n{full}")));
        assert!(!super::is_no_space_undone(&format!("gates failed after the merge, but the checkout changed meanwhile so the merge abc was left in:\n{full}")));
        assert!(!super::is_no_space_undone("gates failed after the merge (merge undone):\nerror[E0308]"));
    }

    use super::*;

    fn sh(d: &Path, args: &[&str]) -> String {
        git(d, &[&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"], args].concat()).unwrap()
    }

    /// main with a file, and a `feat` branch with one more commit.
    fn repo(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moe-integrate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        sh(&d, &["init", "-q", "-b", "main"]);
        sh(&d, &["config", "user.name", "Test"]);
        sh(&d, &["config", "user.email", "test@example.invalid"]);
        sh(&d, &["config", "commit.gpgsign", "false"]);
        std::fs::write(d.join("a"), "a").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "a"]);
        sh(&d, &["checkout", "-qb", "feat"]);
        std::fs::write(d.join("b"), "b").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "b"]);
        sh(&d, &["checkout", "-q", "main"]);
        d
    }

    #[test]
    fn conflict_retry_decision() {
        let f = |n: &str, u: bool| (n.to_string(), u);
        assert_eq!(conflict_action(true, &[]), ConflictAction::Retry);
        assert_eq!(conflict_action(false, &[f("a.ftl", true)]), ConflictAction::Retry, "union only");
        assert_eq!(conflict_action(false, &[f("a.ftl", true), f("b.rs", false)]), ConflictAction::SendBack(vec!["b.rs".into()]));
        assert_eq!(conflict_action(false, &[]), ConflictAction::Retry, "git resolved it on its own");
    }

    #[test]
    fn updating_a_branch_names_real_conflicts_and_merges_the_rest() {
        let d = repo("update");
        // main and feat both change `a`: a real conflict.
        std::fs::write(d.join("a"), "main side").unwrap();
        sh(&d, &["commit", "-qam", "main a"]);
        sh(&d, &["checkout", "-q", "feat"]);
        std::fs::write(d.join("a"), "feat side").unwrap();
        sh(&d, &["commit", "-qam", "feat a"]);
        let e = update_branch(&d, "main").unwrap_err();
        assert!(e.contains("in: a"), "{e}");
        assert!(git(&d, &["status", "--porcelain"]).unwrap().is_empty(), "merge aborted");
        // A non-overlapping change merges cleanly.
        sh(&d, &["reset", "-q", "--hard", "HEAD~1"]);
        std::fs::write(d.join("c"), "c").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "feat c"]);
        update_branch(&d, "main").unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a")).unwrap(), "main side");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_merge_blocked_by_untracked_files_commits_nothing() {
        let d = repo("untracked");
        sh(&d, &["checkout", "-q", "main"]);
        std::fs::write(d.join("n"), "from main").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "main n"]);
        sh(&d, &["checkout", "-q", "feat"]);
        std::fs::write(d.join("n"), "stray").unwrap();
        let head = sh(&d, &["rev-parse", "HEAD"]);
        let e = update_branch(&d, "main").unwrap_err();
        assert!(e.contains("could not merge"), "{e}");
        assert_eq!(sh(&d, &["rev-parse", "HEAD"]), head, "no commit");
        assert_eq!(std::fs::read_to_string(d.join("n")).unwrap(), "stray");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn assessed_diff_cannot_merge_against_a_new_base() {
        let d = repo("assessed-base");
        let revision = DiffRevision::for_branches(&d, "main", "feat").unwrap();
        sh(&d, &["commit", "--allow-empty", "-qm", "new base"]);
        let head = sh(&d, &["rev-parse", "HEAD"]);
        let result = integrate_with(&d, "feat", Some("main".into()), Some(&revision), |_| panic!("stale assessment reached the gates"));
        assert_eq!(result.unwrap_err(), REFRESH_CONSEQUENCES);
        assert_eq!(sh(&d, &["rev-parse", "HEAD"]), head);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn assessed_diff_cannot_merge_a_new_card_tip() {
        let d = repo("assessed-tip");
        let revision = DiffRevision::for_branches(&d, "main", "feat").unwrap();
        sh(&d, &["checkout", "-q", "feat"]);
        sh(&d, &["commit", "--allow-empty", "-qm", "new tip"]);
        sh(&d, &["checkout", "-q", "main"]);
        let result = integrate_with(&d, "feat", Some("main".into()), Some(&revision), |_| panic!("stale assessment reached the gates"));
        assert_eq!(result.unwrap_err(), REFRESH_CONSEQUENCES);
        assert_eq!(sh(&d, &["rev-parse", "HEAD"]), revision.base);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn failed_gates_undo_the_merge_when_nothing_else_happened() {
        let d = repo("undo");
        let before = sh(&d, &["rev-parse", "HEAD"]);
        let e = integrate_with(&d, "feat", Some("main".into()), None, |_| (false, "red".into())).unwrap_err();
        assert!(e.contains("merge undone"), "{e}");
        assert_eq!(sh(&d, &["rev-parse", "HEAD"]), before);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn failed_gates_keep_a_commit_made_after_the_merge() {
        let d = repo("keep");
        let e = integrate_with(&d, "feat", Some("main".into()), None, |p| {
            std::fs::write(p.join("adr"), "adr").unwrap();
            sh(p, &["add", "."]);
            sh(p, &["commit", "-qm", "adr"]);
            (false, "red".into())
        })
        .unwrap_err();
        assert!(e.contains("by hand"), "{e}");
        assert_eq!(sh(&d, &["log", "-1", "--format=%s"]), "adr", "the commit survives");
        assert!(d.join("b").exists(), "the merge was left in");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn failed_gates_never_overwrite_local_edits() {
        let d = repo("edits");
        let e = integrate_with(&d, "feat", Some("main".into()), None, |p| {
            std::fs::write(p.join("a"), "edited").unwrap();
            (false, "red".into())
        })
        .unwrap_err();
        assert!(e.contains("by hand") || e.contains("merge undone"), "{e}");
        assert_eq!(std::fs::read_to_string(d.join("a")).unwrap(), "edited", "--keep leaves the edit");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_already_merged_branch_is_refused() {
        let d = repo("merged");
        sh(&d, &["merge", "-q", "--no-ff", "--no-edit", "feat"]);
        let e = integrate_with(&d, "feat", Some("main".into()), None, |_| panic!("gates must not run")).unwrap_err();
        assert!(e.contains("already merged"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
