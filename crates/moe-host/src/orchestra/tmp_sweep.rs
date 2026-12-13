//! Sweeps stale Cargo targets that workers and reviewers leave in the temp dir (ADR 0039).
//! Only `moe-*` directories directly under a temp root, only their Cargo `target/` (or the directory
//! itself when it is a target), only when untouched for 24 h and no live process uses them.
//! The decision is the pure `should_sweep`; the rest is I/O around it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// A target untouched for this long is stale.
pub const STALE_SECS: u64 = 24 * 3600;
/// At most one sweep per hour, however often the autopilot ticks.
const EVERY_SECS: u64 = 3600;
static LAST_RUN: AtomicU64 = AtomicU64::new(0);

/// Whether a candidate (a `moe-*` entry's Cargo target) is swept: named like Moe's, strictly older
/// than 24 h (exactly 24 h is kept; an mtime in the future counts as fresh), and not in use.
pub fn should_sweep(path: &Path, mtime_secs: u64, now_secs: u64, in_use: bool) -> bool {
    let moe_named = path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with("moe-"))
        && path.parent().is_some_and(|p| p.parent().is_some());
    moe_named
        && !in_use
        && now_secs.saturating_sub(mtime_secs) > STALE_SECS
        && mtime_secs <= now_secs
}

/// Whether `dir` is itself a Cargo target dir (`CARGO_TARGET_DIR` pointed at it).
fn is_target_dir(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("CACHEDIR.TAG")).is_ok_and(|t| t.contains("cargo"))
        || (dir.join("debug").is_dir() && dir.join(".rustc_info.json").exists())
}

/// What to delete for a `moe-*` entry: its `target/` when that is a Cargo target, else itself when it is one.
pub fn target_of(entry: &Path) -> Option<PathBuf> {
    let t = entry.join("target");
    if t.is_dir() && is_target_dir(&t) || t.join("debug").is_dir() || t.join("release").is_dir() {
        Some(t)
    } else if is_target_dir(entry) {
        Some(entry.to_path_buf())
    } else {
        None
    }
}

pub(super) fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Newest mtime in the top two directory levels of `dir` (builds touch `debug/`, `.fingerprint/`...).
pub(super) fn newest_mtime(dir: &Path, depth: u8) -> u64 {
    let mut newest = std::fs::symlink_metadata(dir)
        .and_then(|m| m.modified())
        .map_or(0, secs);
    if depth > 0
        && let Ok(rd) = std::fs::read_dir(dir)
    {
        for e in rd.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                newest = newest.max(newest_mtime(&e.path(), depth - 1));
            } else if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                newest = newest.max(secs(m));
            }
        }
    }
    newest
}

pub fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => total += dir_size(&e.path()),
                Ok(_) => total += e.metadata().map_or(0, |m| m.len()),
                Err(_) => {}
            }
        }
    }
    total
}

/// Paths of every process's cwd and open files (`lsof`); None when it cannot be read, which
/// makes the sweep refuse everything.
pub(super) fn open_paths() -> Option<Vec<PathBuf>> {
    let out = std::process::Command::new("lsof")
        .args(["-nP", "-Fn"])
        .output()
        .ok()?;
    // lsof exits 1 when some entries were unreadable; no output at all is the failure.
    if out.stdout.is_empty() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| l.strip_prefix('n'))
            .filter(|p| p.starts_with('/'))
            .map(PathBuf::from)
            .collect(),
    )
}

pub(super) fn used_by(entry: &Path, open: &[PathBuf]) -> bool {
    let real = entry.canonicalize().unwrap_or_else(|_| entry.to_path_buf());
    open.iter()
        .any(|p| p.starts_with(entry) || p.starts_with(&real))
}

/// The temp roots to look in: `/tmp` (where agents write) and the platform temp dir.
fn roots() -> Vec<PathBuf> {
    let mut r: Vec<PathBuf> = Vec::new();
    for p in [PathBuf::from("/tmp"), std::env::temp_dir()] {
        if let Ok(c) = p.canonicalize()
            && !r.contains(&c)
        {
            r.push(c);
        }
    }
    r
}

/// The first sweep on a machine only logs (dry run); `MOE_TMP_SWEEP=dry` keeps it that way, `off` disables it.
fn dry_run() -> Option<bool> {
    match std::env::var("MOE_TMP_SWEEP").as_deref() {
        Ok("off") => return None,
        Ok("dry") => return Some(true),
        _ => {}
    }
    let marker = crate::settings::data_dir().join("tmp-sweep-ran");
    if marker.exists() {
        Some(false)
    } else {
        let _ = std::fs::create_dir_all(crate::settings::data_dir());
        let _ = std::fs::write(&marker, "");
        Some(true)
    }
}

/// One sweep. Blocking (walks and `lsof`); run it off the UI thread. Returns the bytes freed (or that would be).
pub fn sweep(now_secs: u64) -> u64 {
    let Some(dry) = dry_run() else { return 0 };
    let Some(open) = open_paths() else {
        tracing::warn!("tmp sweep: lsof unavailable, nothing deleted");
        return 0;
    };
    let mut freed = 0;
    for root in roots() {
        let Ok(rd) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            // a real directory, never a symlink out of the temp dir
            if !entry.file_type().is_ok_and(|t| t.is_dir())
                || !path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("moe-"))
            {
                continue;
            }
            let Some(target) = target_of(&path) else {
                continue;
            };
            let mtime = newest_mtime(&target, 2);
            if !should_sweep(&path, mtime, now_secs, used_by(&path, &open)) {
                continue;
            }
            let size = dir_size(&target);
            let r = if dry {
                Ok(())
            } else {
                std::fs::remove_dir_all(&target)
            };
            tracing::info!(path = %target.display(), size_bytes = size, mtime, age_hours = now_secs.saturating_sub(mtime) / 3600, dry_run = dry, ok = r.is_ok(), "tmp sweep: stale cargo target {}", if dry { "would be deleted" } else { "deleted" });
            if r.is_ok() {
                freed += size;
            }
        }
    }
    freed
}

/// Sweeps if an hour has passed since the last one in this process. Cheap to call on every tick.
pub fn sweep_if_due(integrate_busy: bool) {
    let now = secs(SystemTime::now());
    let last = LAST_RUN.load(Ordering::Relaxed);
    if now.saturating_sub(last) < EVERY_SECS
        || LAST_RUN
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
    {
        return;
    }
    std::thread::Builder::new()
        .name("moe-tmp-sweep".into())
        .spawn(move || {
            let trash = super::worktree::sweep_worktree_leftovers(
                &crate::settings::data_dir().join("worktrees"),
            );
            tracing::info!(freed_bytes = trash, "worktree sweep finished");
            let targets = super::target_sweep::sweep_stale_targets(
                now,
                super::target_sweep::Policy::ROUTINE,
                integrate_busy,
            );
            tracing::info!(freed_bytes = targets, "stale target sweep finished");
            let freed = sweep(now);
            tracing::info!(freed_bytes = freed, "tmp sweep finished");
        })
        .expect("thread spawn");
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 10_000_000;
    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn the_24h_boundary() {
        let d = p("/tmp/moe-pr-1-review");
        assert!(
            !should_sweep(&d, NOW - STALE_SECS, NOW, false),
            "exactly 24 h is kept"
        );
        assert!(
            should_sweep(&d, NOW - STALE_SECS - 1, NOW, false),
            "just past 24 h goes"
        );
        assert!(
            !should_sweep(&d, NOW - STALE_SECS + 1, NOW, false),
            "just under 24 h is kept"
        );
        assert!(
            !should_sweep(&d, NOW + 5, NOW, false),
            "a future mtime is fresh"
        );
        assert!(should_sweep(&d, 0, NOW, false));
    }

    #[test]
    fn in_use_and_names() {
        assert!(
            !should_sweep(&p("/tmp/moe-163"), 0, NOW, true),
            "a live process keeps it"
        );
        assert!(
            !should_sweep(&p("/tmp/other"), 0, NOW, false),
            "not moe-named"
        );
        assert!(!should_sweep(&p("/tmp/xmoe-1"), 0, NOW, false));
        assert!(
            !should_sweep(&p("/moe-1"), 0, NOW, false),
            "never directly at the root"
        );
        assert!(should_sweep(
            &p("/tmp/moe-card162-build-target"),
            0,
            NOW,
            false
        ));
    }

    #[test]
    fn target_of_requires_a_cargo_target() {
        let root = moe_tmp::TempPath::new("moe-sweep-test", "");
        let _ = std::fs::remove_dir_all(&root);
        let (a, b, c) = (root.join("a"), root.join("b"), root.join("c"));
        std::fs::create_dir_all(a.join("target/debug")).unwrap();
        std::fs::create_dir_all(b.join("src")).unwrap();
        std::fs::create_dir_all(c.join("debug")).unwrap();
        std::fs::write(
            c.join("CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55\n# created by cargo",
        )
        .unwrap();
        assert_eq!(target_of(&a), Some(a.join("target")));
        assert_eq!(
            target_of(&b),
            None,
            "a checkout without a target is never touched"
        );
        assert_eq!(target_of(&c), Some(c.clone()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn open_files_and_cwds_block() {
        let e = p("/tmp/moe-x");
        assert!(used_by(&e, &[p("/tmp/moe-x/src")]));
        assert!(
            !used_by(&e, &[p("/tmp/moe-xy"), p("/tmp/other")]),
            "a sibling with the same prefix is not inside"
        );
    }
}
