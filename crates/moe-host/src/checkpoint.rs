//! Hidden git checkpoints for time-travel rewind (ADR 0020, card #67).
//!
//! Captures the working tree into `refs/moe/checkpoints/<session>/<idx>` using a temporary
//! `GIT_INDEX_FILE` so neither `HEAD`, the active branch, nor `.git/index` is ever modified.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Result of restoring a checkpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewindReport {
    pub backup_ref: String,
    pub removed_files: usize,
}

fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

/// Hidden ref name for a user turn checkpoint (`refs/moe/checkpoints/<key>/<idx>`).
pub fn ref_name(session_key: &str, item_idx: usize) -> String {
    format!("refs/moe/checkpoints/{}/{item_idx}", sanitize(session_key))
}

/// Hidden ref name for a pre-rewind safety backup.
pub fn backup_ref_name(session_key: &str, ts: u64) -> String {
    format!("refs/moe/checkpoints/{}/pre-rewind-{ts}", sanitize(session_key))
}

fn git_out(dir: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(dir);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let out = cmd.output().map_err(|e| format!("git {}: {e}", args.first().copied().unwrap_or_default()))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// True when `dir` is inside a git worktree.
pub fn is_git_worktree(dir: &Path) -> bool {
    git_out(dir, &["rev-parse", "--is-inside-work-tree"], &[]).is_ok_and(|s| s == "true")
}

/// True when `ref_name` already exists in `dir`'s repository.
pub fn exists(dir: &Path, ref_name: &str) -> bool {
    git_out(dir, &["rev-parse", "--verify", "--quiet", ref_name], &[]).is_ok()
}

/// The indexes of the messages of this session that have a checkpoint in `dir`'s repository; none when it is no git folder.
pub fn indexes(dir: &Path, session_key: &str) -> std::collections::HashSet<usize> {
    if !dir.is_dir() {
        return Default::default();
    }
    let prefix = format!("refs/moe/checkpoints/{}/", sanitize(session_key));
    let out = git_out(dir, &["for-each-ref", "--format=%(refname)", &prefix], &[]).unwrap_or_default();
    out.lines().filter_map(|l| l.strip_prefix(&prefix)?.parse().ok()).collect()
}

/// A path for an index of our own, with nothing there yet.
fn temp_index() -> std::path::PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("moe-ckpt-idx-{}-{seq}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

/// An index of our own is no news for the hooks of the project. They may also be files of a folder that came from outside (MOE-1610).
const NO_HOOKS: &str = "core.hooksPath=/dev/null";

/// How git takes in all of a folder. Only with something to leave out does it name a path: git refuses to be given a folder it ignores, where
/// a conversation may well be, and `beside` is only ever of a top folder.
fn add_args(beside: &[String]) -> Vec<String> {
    let mut args = vec!["add".to_string(), "-A".into()];
    if !beside.is_empty() {
        args.extend(["--".into(), ".".into()]);
        args.extend(beside.iter().map(|b| format!(":(exclude,literal){}", b.trim_end_matches('/'))));
    }
    args
}

/// The tree of `dir` as it is now: what `seed` has of it, with every change and every new file that git does not ignore.
pub(crate) fn tree(dir: &Path, seed: Option<&str>) -> Result<String, String> {
    tree_without(dir, seed, &[], &[])
}

/// [`tree`], with the files `out` no longer known to git, so the ones it ignores stay out, and the folders `beside` not looked into.
fn tree_without(dir: &Path, seed: Option<&str>, out: &[String], beside: &[String]) -> Result<String, String> {
    let tmp_idx = temp_index();
    let idx_str = tmp_idx.display().to_string();
    let env = [("GIT_INDEX_FILE", idx_str.as_str())];
    let res = (|| {
        if let Some(seed) = seed {
            let _ = git_out(dir, &["-c", NO_HOOKS, "read-tree", seed], &env);
        }
        for some in out.chunks(200) {
            let names = some.iter().map(String::as_str);
            let args: Vec<&str> = ["-c", NO_HOOKS, "update-index", "--force-remove", "--"].into_iter().chain(names).collect();
            git_out(dir, &args, &env)?;
        }
        let add = add_args(beside);
        git_out(dir, &[["-c", NO_HOOKS].as_slice(), &add.iter().map(String::as_str).collect::<Vec<_>>()].concat(), &env)?;
        git_out(dir, &["-c", NO_HOOKS, "write-tree"], &env)
    })();
    let _ = std::fs::remove_file(&tmp_idx);
    res
}

/// Captures the current working tree (tracked + untracked non-ignored files) into `ref_name`
/// without touching `HEAD`, the active branch, or `.git/index`.
pub fn capture(dir: &Path, ref_name: &str) -> Result<String, String> {
    capture_without(dir, ref_name, &[], &[])
}

/// [`capture`] of the top folder `dir`, but for `out`, files of the last commit that git was told to let go of, and the folders `beside`.
pub(crate) fn capture_without(dir: &Path, ref_name: &str, out: &[String], beside: &[String]) -> Result<String, String> {
    if !is_git_worktree(dir) {
        return Err("not a git worktree".into());
    }
    let head = git_out(dir, &["rev-parse", "--verify", "--quiet", "HEAD"], &[]).ok();
    let tree = tree_without(dir, head.as_deref(), out, beside)?;
    // Nobody's commit, and it is made where git does not know who the person is too.
    let mut commit_args = vec!["-c", "user.name=Moe", "-c", "user.email=moe@localhost", "commit-tree", tree.as_str()];
    if let Some(ref h) = head {
        commit_args.push("-p");
        commit_args.push(h.as_str());
    }
    commit_args.push("-m");
    commit_args.push("moe checkpoint");
    let commit = git_out(dir, &commit_args, &[])?;
    git_out(dir, &["update-ref", ref_name, &commit], &[])?;
    Ok(commit)
}

/// Restores `dir`'s working tree to `target_ref`, saving the current state to `backup_ref` first
/// so nothing is ever lost irreversibly. Ignored files (e.g. `target/`, `node_modules/`) are kept.
/// All or an error: when one file does not go back, the ones that did return to what they were.
pub fn restore(dir: &Path, target_ref: &str, backup_ref: &str) -> Result<RewindReport, String> {
    if !exists(dir, target_ref) {
        return Err(format!("checkpoint {target_ref} not found"));
    }
    // 1. Always capture a safety backup before modifying any files.
    capture(dir, backup_ref)?;
    // shortcut: the way back is a plain checkout of the backup, so a file only the checkpoint had stays in the folder; nothing is lost
    // (the backup ref has everything), upgrade when a half-restored folder is seen in practice.
    replace_files(dir, target_ref, backup_ref).map(|removed_files| RewindReport { backup_ref: backup_ref.to_string(), removed_files }).inspect_err(|_| {
        // In an index of its own: a lock on the folder's is one way the restore fails, and it must not stop the way back too.
        let tmp_idx = temp_index();
        if let Err(e) = git_out(dir, &["checkout", backup_ref, "--", "."], &[("GIT_INDEX_FILE", &tmp_idx.display().to_string())]) {
            tracing::warn!(backup_ref, error = %e, "files not all returned after a failed restore");
        }
        let _ = std::fs::remove_file(&tmp_idx);
    })
}

/// Removes the files of `dir` that only `backup_ref` has, then makes the others those of `target_ref` (without moving HEAD); how many it
/// removed. In this order: where names ignore case, `foo.txt` renamed from `Foo.txt` is an added file and the one the checkout writes.
fn replace_files(dir: &Path, target_ref: &str, backup_ref: &str) -> Result<usize, String> {
    // `-z`: names come as they are, not quoted. `--relative`: `dir` may be a folder inside the repository.
    let added = git_out(dir, &["diff", "-z", "--name-only", "--no-renames", "--relative", "--diff-filter=A", target_ref, backup_ref], &[])?;
    let mut removed = 0;
    for rel in added.split('\0').filter(|l| !l.is_empty()) {
        let path = dir.join(rel);
        if path.is_file() || path.is_symlink() {
            std::fs::remove_file(&path).map_err(|e| format!("{rel}: {e}"))?;
            removed += 1;
        }
    }
    // Git refuses to check out a folder that had no file then: there is nothing to put back.
    if !git_out(dir, &["ls-tree", "-r", "--name-only", target_ref, "--", "."], &[])?.is_empty() {
        git_out(dir, &["checkout", target_ref, "--", "."], &[])?;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let st = Command::new("git").args(args).current_dir(dir).status().unwrap();
        assert!(st.success(), "git {args:?} failed");
    }

    #[test]
    fn capture_and_restore_preserves_head_ignored_files_and_backup() {
        let dir = moe_tmp::TempPath::new("moe-ckpt-test", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        git(&dir, &["config", "user.email", "test@example.com"]);
        git(&dir, &["config", "user.name", "Test"]);
        git(&dir, &["config", "core.autocrlf", "false"]);
        git(&dir, &["config", "commit.gpgsign", "false"]);
        std::fs::write(dir.join(".gitignore"), "ignored.log\n").unwrap();
        std::fs::write(dir.join("a.txt"), "v1\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-qm", "init"]);

        let head_before = git_out(&dir, &["rev-parse", "HEAD"], &[]).unwrap();
        // Modify a.txt without committing, plus create an ignored file.
        std::fs::write(dir.join("a.txt"), "v2-uncommitted\n").unwrap();
        std::fs::write(dir.join("ignored.log"), "keep-me\n").unwrap();

        let ckpt = ref_name("sess-1", 0);
        capture(&dir, &ckpt).unwrap();
        assert_eq!(git_out(&dir, &["rev-parse", "HEAD"], &[]).unwrap(), head_before, "HEAD untouched");
        assert!(exists(&dir, &ckpt));

        // Agent makes bad edits and adds a new file.
        std::fs::write(dir.join("a.txt"), "v3-broken\n").unwrap();
        std::fs::write(dir.join("extra.txt"), "oops\n").unwrap();

        let backup = backup_ref_name("sess-1", 12345);
        let rep = restore(&dir, &ckpt, &backup).unwrap();
        assert_eq!(rep.removed_files, 1);
        assert!(exists(&dir, &backup), "safety backup ref created");
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "v2-uncommitted\n");
        assert!(!dir.join("extra.txt").exists(), "post-checkpoint file removed");
        assert_eq!(std::fs::read_to_string(dir.join("ignored.log")).unwrap(), "keep-me\n", "ignored file kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Card #1150: a message sent while the folder had no file goes back to that, in a new repository and in a folder of one with files.
    #[test]
    fn a_folder_that_had_no_file_goes_back_to_none() {
        let dir = moe_tmp::TempPath::dir("moe-ckpt-empty");
        git(&dir, &["init", "-q"]);
        for (k, v) in [("user.email", "test@example.com"), ("user.name", "Test"), ("commit.gpgsign", "false")] {
            git(&dir, &["config", k, v]);
        }
        capture(&dir, "refs/moe/t1").unwrap();
        std::fs::write(dir.join("a.txt"), "x\n").unwrap();
        assert_eq!(restore(&dir, "refs/moe/t1", "refs/moe/b1").unwrap().removed_files, 1);
        assert!(!dir.join("a.txt").exists());

        std::fs::write(dir.join("a.txt"), "x\n").unwrap();
        let sub = dir.join("sub");
        std::fs::create_dir(&sub).unwrap();
        capture(&sub, "refs/moe/t2").unwrap();
        std::fs::write(sub.join("b.txt"), "y\n").unwrap();
        assert_eq!(restore(&sub, "refs/moe/t2", "refs/moe/b2").unwrap().removed_files, 1);
        assert!(!sub.join("b.txt").exists());
        assert!(dir.join("a.txt").exists(), "outside the folder nothing changes");
    }

    #[test]
    fn a_plain_checkpoint_names_no_path_to_git() {
        assert_eq!(add_args(&[]), ["add", "-A"]);
        assert_eq!(add_args(&["inner/".into()]), ["add", "-A", "--", ".", ":(exclude,literal)inner"]);
    }

    /// MOE-1610: a conversation in a folder git ignores, with a file it was made to keep.
    #[test]
    fn a_folder_git_ignores_has_checkpoints_too() {
        let dir = moe_tmp::TempPath::dir("moe-ckpt-ignored");
        git(&dir, &["init", "-q"]);
        for (k, v) in [("user.email", "test@example.com"), ("user.name", "Test"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
            git(&dir, &["config", k, v]);
        }
        let sub = dir.join("scratch");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(dir.join(".gitignore"), "scratch/\n").unwrap();
        std::fs::write(sub.join("kept.txt"), "v1\n").unwrap();
        std::fs::write(sub.join("loose.txt"), "ignored\n").unwrap();
        git(&dir, &["add", ".gitignore"]);
        git(&dir, &["add", "-f", "scratch/kept.txt"]);
        git(&dir, &["commit", "-qm", "init"]);
        std::fs::write(sub.join("kept.txt"), "v2\n").unwrap();
        capture(&sub, "refs/moe/t").unwrap();
        std::fs::write(sub.join("kept.txt"), "v3\n").unwrap();
        restore(&sub, "refs/moe/t", "refs/moe/b").unwrap();
        assert_eq!(std::fs::read_to_string(sub.join("kept.txt")).unwrap(), "v2\n");
        assert_eq!(std::fs::read_to_string(sub.join("loose.txt")).unwrap(), "ignored\n");
    }

    /// Card #1150: a file renamed only in its case comes back. The hook sees the folder as the checkout leaves it, so the order is checked
    /// also where names do not ignore case.
    #[cfg(unix)]
    #[test]
    fn a_file_renamed_only_in_its_case_comes_back() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = moe_tmp::TempPath::dir("moe-ckpt-case");
        git(&dir, &["init", "-q"]);
        for (k, v) in [("user.email", "test@example.com"), ("user.name", "Test"), ("commit.gpgsign", "false")] {
            git(&dir, &["config", k, v]);
        }
        let hook = dir.join(".git/hooks/post-checkout");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\nls > .git/at-checkout\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dir.join("Foo.txt"), "old\n").unwrap();
        capture(&dir, "refs/moe/t").unwrap();
        std::fs::rename(dir.join("Foo.txt"), dir.join("foo.txt")).unwrap();
        std::fs::write(dir.join("foo.txt"), "new\n").unwrap();
        restore(&dir, "refs/moe/t", "refs/moe/b").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("Foo.txt")).unwrap(), "old\n");
        assert_eq!(std::fs::read_to_string(dir.join(".git/at-checkout")).unwrap(), "Foo.txt\n", "the renamed file went before the checkout");
    }

    /// Card #1150: a restore that cannot remove one file is an error, and the files it had changed are what they were. Odd names count too.
    #[cfg(unix)]
    #[test]
    fn a_restore_that_fails_puts_the_files_back() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = moe_tmp::TempPath::dir("moe-ckpt-fail");
        git(&dir, &["init", "-q"]);
        for (k, v) in [("user.email", "test@example.com"), ("user.name", "Test"), ("commit.gpgsign", "false")] {
            git(&dir, &["config", k, v]);
        }
        std::fs::create_dir(dir.join("ro")).unwrap();
        std::fs::write(dir.join("a.txt"), "old\n").unwrap();
        std::fs::write(dir.join("ro/keep.txt"), "k\n").unwrap();
        capture(&dir, "refs/moe/t").unwrap();
        std::fs::write(dir.join("a.txt"), "new\n").unwrap();
        std::fs::write(dir.join("ro/é \"x\".txt"), "extra\n").unwrap();
        std::fs::set_permissions(dir.join("ro"), std::fs::Permissions::from_mode(0o555)).unwrap();
        // Root writes anywhere: nothing to see there.
        let root = std::fs::write(dir.join("ro/probe"), "").is_ok();
        let r = restore(&dir, "refs/moe/t", "refs/moe/b1");
        std::fs::set_permissions(dir.join("ro"), std::fs::Permissions::from_mode(0o755)).unwrap();
        if !root {
            assert!(r.is_err(), "{r:?}");
            assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "new\n");
            restore(&dir, "refs/moe/t", "refs/moe/b2").unwrap();
        }
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "old\n");
        assert!(!dir.join("ro/é \"x\".txt").exists());
    }
}
