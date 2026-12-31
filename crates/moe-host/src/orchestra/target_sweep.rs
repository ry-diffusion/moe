//! Sweeps build targets of finished cards and of idle projects (card #495, ADR 0056).
//!
//! The exit paths (`frees_target`) clean a worktree's `target/` when a card lands in ready/done/inbox/wontdo, but a
//! path can be missed or its clean skipped because a build was alive; this sweep is the safety net. It removes
//! (1) the `target/` of every worktree, in any project, whose card has been in done/wontdo for longer than
//! [`DONE_AFTER_SECS`], and (2) the Moe-private integrate targets (ADR 0041) of projects that have not integrated
//! for longer than [`INTEGRATE_IDLE_SECS`]. Nothing with a live build is ever deleted: a held cargo lock, a process
//! with its cwd or an open file inside, or an unreadable `lsof` all keep it. Every
//! deletion is logged with its path and bytes; the sweep logs its total.

use std::path::{Path, PathBuf};

use super::tmp_sweep::{dir_size, newest_mtime, open_paths, secs, used_by};
use super::worktree::{Cleaned, clean_target_with};

/// X: a done/wontdo card keeps its worktree target this long. The exit paths already clean it at once, so this only
/// catches misses; 6 h is long enough for the "one more look" after a merge (a card sent back to building re-warms
/// through `setup` anyway) and short enough that a 47 GB target never outlives a working day.
pub const DONE_AFTER_SECS: u64 = 6 * 3600;
/// N: an integrate target of a project with no integrate for 7 days is deleted. A target that cold gives little
/// warmth (a week of dependency and toolchain drift), while it is 5 to 6 GB per project that integrated once.
pub const INTEGRATE_IDLE_SECS: u64 = 7 * 24 * 3600;
/// A `needs_you` card with no worker activity keeps its target this long (ADR 0065): the user may answer within a day and
/// the card returns to building; after that it is a parked card holding gigabytes.
pub const NEEDS_YOU_AFTER_SECS: u64 = 24 * 3600;

/// How old things must be to go. The low-disk sweep uses [`Policy::URGENT`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub done_after: u64,
    /// How long a `needs_you` card with no worker activity keeps its target.
    pub needs_you_after: u64,
    pub integrate_idle: u64,
    /// Age of an extra unit hash that may be pruned (ADR 0072).
    pub prune_after: u64,
}

impl Policy {
    pub const ROUTINE: Policy = Policy { done_after: DONE_AFTER_SECS, needs_you_after: NEEDS_YOU_AFTER_SECS, integrate_idle: INTEGRATE_IDLE_SECS, prune_after: super::unit_prune::PRUNE_AFTER_SECS };
    /// Disk almost full: finished cards at once, integrate targets idle for a day (they are never taken while in use).
    pub const URGENT: Policy = Policy { done_after: 0, needs_you_after: 0, integrate_idle: 24 * 3600, prune_after: super::unit_prune::PRUNE_AFTER_URGENT_SECS };
}

/// The part of a card the sweep needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardRef {
    pub id: i64,
    pub lane: String,
    pub worktree: Option<PathBuf>,
    pub updated_at: i64,
    /// The last sign of life of its worker: the later of the card's `updated_at` and the worker session's last
    /// activity (an active worker keeps touching it). The clock of the `needs_you` rule (ADR 0065).
    pub worker_idle_since: i64,
}

/// What one sweep freed, per path.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub freed: Vec<(PathBuf, u64)>,
    /// Candidates kept because a build was alive.
    pub kept_live: Vec<PathBuf>,
}

impl Report {
    pub fn bytes(&self) -> u64 {
        self.freed.iter().map(|(_, b)| b).sum()
    }
}

/// Whether a finished card's worktree target is due: the card is done/wontdo and has been for more than `after`
/// (a future `updated_at` counts as fresh).
pub fn card_target_due(lane: &str, updated_at: i64, now: u64, after: u64) -> bool {
    let at = u64::try_from(updated_at).unwrap_or(u64::MAX);
    matches!(lane, "done" | "wontdo") && at <= now && now - at >= after
}

/// Whether a card's worktree target is due under `policy` (ADR 0065). ready and inbox: always (the exit clean again,
/// the next pass after a build ended); done/wontdo: after `done_after`; `needs_you`: when it has been idle for
/// at least `needs_you_after`. building and validating: never.
pub fn lane_target_due(c: &CardRef, now: u64, policy: Policy) -> bool {
    match c.lane.as_str() {
        "ready" | "inbox" | "paused" => true,
        "done" | "wontdo" => card_target_due(&c.lane, c.updated_at, now, policy.done_after),
        "needs_you" => {
            let at = u64::try_from(c.worker_idle_since).unwrap_or(u64::MAX);
            at <= now && now - at >= policy.needs_you_after
        }
        _ => false,
    }
}

/// Whether an integrate target is due: untouched for more than `idle` and no integrate is running.
pub fn integrate_target_due(mtime: u64, now: u64, idle: u64, integrate_busy: bool) -> bool {
    !integrate_busy && mtime <= now && now - mtime > idle
}

/// Whether a build may be running in `dir` (a worktree, or an integrate target). `open` is every process's cwd and open
/// files from `lsof`; None (lsof failed) counts as alive, so nothing is deleted blind.
pub fn build_alive(dir: &Path, open: Option<&[PathBuf]>) -> bool {
    let Some(open) = open else { return true };
    used_by(dir, open) || cargo_lock_held(dir)
}

/// The lock files cargo holds (exclusive `flock`) in a profile directory while it builds; which ones depends on the version
/// and on a separate build-dir.
const CARGO_LOCKS: [&str; 3] = [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"];

/// Every cargo lock of `dir` (a worktree or a target), taken without waiting and held until dropped, so no build starts while
/// files are removed. None when one is held or unreadable: a build is running.
pub(super) struct TargetLocks(#[allow(dead_code)] Vec<std::fs::File>);

impl TargetLocks {
    pub(super) fn take(dir: &Path) -> Option<Self> {
        // `<dir>`, `<dir>/target`, and two levels under them (`<profile>`, `<triple>/<profile>`).
        let mut level = vec![dir.to_path_buf(), dir.join("target")];
        let mut roots = level.clone();
        for _ in 0..2 {
            level = level.iter().filter_map(|r| std::fs::read_dir(r).ok()).flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
            roots.extend(level.iter().cloned());
        }
        roots.sort();
        roots.dedup();
        let mut held = vec![];
        for lock in roots.iter().flat_map(|r| CARGO_LOCKS.map(|n| r.join(n))).filter(|l| l.is_file()) {
            let f = std::fs::File::open(&lock).ok()?;
            f.try_lock().ok()?;
            held.push(f);
        }
        Some(Self(held))
    }
}

/// Whether a cargo build holds a lock in `dir`.
pub(super) fn cargo_lock_held(dir: &Path) -> bool {
    TargetLocks::take(dir).is_none()
}

/// The pure-ish core: sweeps the finished cards' worktree targets and the integrate targets under `integrate_root`.
/// `alive` says whether a build is running in a directory. Blocking; run it off the UI thread.
pub fn sweep(cards: &[CardRef], integrate_root: &Path, now: u64, policy: Policy, integrate_busy: bool, alive: &dyn Fn(&Path) -> bool) -> Report {
    let mut report = Report::default();
    for c in cards {
        let Some(wt) = &c.worktree else { continue };
        if !lane_target_due(c, now, policy) {
            continue;
        }
        match clean_target_with(wt, alive) {
            Cleaned::Removed(bytes) => {
                tracing::info!(card = c.id, lane = %c.lane, path = %wt.join("target").display(), freed_bytes = bytes, "target sweep: card's target removed");
                report.freed.push((wt.join("target"), bytes));
            }
            Cleaned::Live => report.kept_live.push(wt.clone()),
            Cleaned::Nothing => {}
        }
    }
    if integrate_busy {
        tracing::info!("target sweep: an integrate is running, integrate targets are left alone");
    } else if let Ok(rd) = std::fs::read_dir(integrate_root) {
        for e in rd.flatten() {
            let path = e.path();
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let mtime = newest_mtime(&path, 2);
            if !integrate_target_due(mtime, now, policy.integrate_idle, integrate_busy) {
                continue;
            }
            if alive(&path) {
                tracing::info!(path = %path.display(), "target sweep: integrate target kept, a build is alive in it");
                report.kept_live.push(path);
                continue;
            }
            let bytes = dir_size(&path);
            let r = std::fs::remove_dir_all(&path);
            tracing::info!(path = %path.display(), freed_bytes = bytes, idle_days = now.saturating_sub(mtime) / 86400, ok = r.is_ok(), "target sweep: idle integrate target removed");
            if r.is_ok() {
                report.freed.push((path, bytes));
            }
        }
    }
    tracing::info!(freed_bytes = report.bytes(), paths = report.freed.len(), kept_live = report.kept_live.len(), done_after_secs = policy.done_after, integrate_idle_secs = policy.integrate_idle, "target sweep finished");
    report
}

/// Lanes whose worktree target the unit prune may touch (card #717): only a parked `needs_you` card. building and
/// validating (a gate in the queue or running is validating) are never pruned: a target cloned with `cp -cRp` keeps the
/// source's mtimes, so units the next build step still needs look old, and `alive()` is false between two steps.
/// ready/inbox/done/wontdo belong to the sweep, which removes the whole target.
pub fn prune_lane(lane: &str) -> bool {
    lane == "needs_you"
}

/// ADR 0072: old unit hashes inside the targets the sweep keeps: worker worktrees of parked `needs_you` cards (see
/// [`prune_lane`]) and integrate targets, when no build is alive and no integrate is running. The user's checkout target/ is never here.
/// With `apply` false (`MOE_PRUNE_UNITS=0`) it only logs what it would remove. Returns the candidates' bytes (freed when `apply`).
pub fn prune_pass(cards: &[CardRef], integrate_root: &Path, now: u64, policy: Policy, integrate_busy: bool, alive: &dyn Fn(&Path) -> bool, apply: bool) -> u64 {
    use super::unit_prune::{prune, prune_candidates};
    let mut targets: Vec<(PathBuf, PathBuf)> = cards
        .iter()
        .filter(|c| prune_lane(&c.lane))
        .filter_map(|c| c.worktree.as_ref().filter(|w| super::worktree::is_worker_worktree(w)).map(|w| (w.clone(), w.join("target"))))
        .collect();
    if !integrate_busy && let Ok(rd) = std::fs::read_dir(integrate_root) {
        targets.extend(rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| (e.path(), e.path())));
    }
    let mut total = 0;
    for (guard, target) in targets {
        if !target.is_dir() || alive(&guard) {
            continue;
        }
        let Some(_locks) = TargetLocks::take(&target) else { continue };
        let cands = prune_candidates(&target, now, policy.prune_after);
        let bytes: u64 = cands.iter().map(|c| c.bytes).sum();
        if cands.is_empty() {
            continue;
        }
        if apply {
            total += prune(&cands);
            tracing::info!(target = %target.display(), hashes = cands.len(), freed_bytes = bytes, "unit prune: target pruned");
        } else {
            total += bytes;
            tracing::info!(target = %target.display(), hashes = cands.len(), would_free_bytes = bytes, "unit prune (dry run: MOE_PRUNE_UNITS=0)");
        }
    }
    total
}

/// Card #1087: removes old builds of the project's own crates (`members`) from `targets`, (guard, target) pairs that the unit
/// prune may touch. A live or locked target is skipped. Returns the bytes really freed on disk (blocks no listed target shares).
pub fn own_units_pass(targets: &[(PathBuf, PathBuf)], members: &std::collections::HashSet<String>, now: u64, alive: &dyn Fn(&Path) -> bool) -> u64 {
    use super::unit_prune::{own_unit_candidates, prune};
    let mut total = 0;
    for (guard, target) in targets {
        if !target.is_dir() || alive(guard) {
            continue;
        }
        let Some(_locks) = TargetLocks::take(target) else { continue };
        let cands = own_unit_candidates(target, members, now);
        if cands.is_empty() {
            continue;
        }
        let doomed: Vec<PathBuf> = cands.iter().flat_map(|c| c.paths.clone()).collect();
        let others: Vec<PathBuf> = targets.iter().map(|t| t.1.clone()).collect();
        let real = super::real_disk::freed_bytes(&doomed, &others);
        let apparent = prune(&cands);
        tracing::info!(target = %target.display(), hashes = cands.len(), apparent_bytes = apparent, freed_bytes = real, "own-crate prune: target pruned");
        total += real;
    }
    total
}

/// The targets [`own_units_pass`] may touch for `project`: the same ones as [`prune_pass`], and with the disk almost full the build folder
/// that its copies share (card MOE-1327). That one has the person's own builds too, so what goes is only what is worth more than building it again.
fn own_unit_targets(project: &Path, cards: &[(String, CardRef)], integrate_busy: bool, urgent: bool) -> Vec<(PathBuf, PathBuf)> {
    let mut targets: Vec<(PathBuf, PathBuf)> = cards
        .iter()
        .filter(|(p, c)| Path::new(p) == project && prune_lane(&c.lane))
        .filter_map(|(_, c)| c.worktree.as_ref().filter(|w| super::worktree::is_worker_worktree(w)).map(|w| (w.clone(), w.join("target"))))
        .collect();
    let integrate = super::worktree::integrate_target_dir(project);
    if !integrate_busy && integrate.is_dir() {
        targets.push((integrate.clone(), integrate));
    }
    if let Some(shared) = urgent.then(|| super::worktree::shared_build_dir(project)).flatten() {
        targets.push((shared.clone(), shared));
    }
    targets
}

/// [`own_units_pass`] for every project of the board that sets `prune_own_units = true`.
fn prune_own_units(cards: &[(String, CardRef)], now: u64, integrate_busy: bool, urgent: bool) -> u64 {
    let projects: std::collections::BTreeSet<&str> = cards.iter().map(|c| c.0.as_str()).collect();
    let mut total = 0;
    for project in projects.into_iter().map(Path::new) {
        if !super::worktree::worktree_scripts(project).and_then(|s| s.prune_own_units).unwrap_or(false) {
            continue;
        }
        let targets = own_unit_targets(project, cards, integrate_busy, urgent);
        if targets.is_empty() {
            continue;
        }
        let Some(members) = super::unit_prune::workspace_members(project) else {
            tracing::warn!(project = %project.display(), "own-crate prune: cargo metadata failed, nothing deleted");
            continue;
        };
        // lsof again for each project: a program may have started since the sweep began.
        let open = open_paths();
        total += own_units_pass(&targets, &members, now, &|d| build_alive(d, open.as_deref()));
    }
    total
}

/// The sweep over the real board and data dir. Blocking (database read, `lsof`, deletes); returns the bytes freed.
pub fn sweep_stale_targets(now: u64, policy: Policy, integrate_busy: bool) -> u64 {
    let by_project: Vec<(String, CardRef)> = crate::store::read("target sweep: cards", |db| {
        let sessions = db.session_rows()?;
        Ok(db
            .cards(None)?
            .into_iter()
            .map(|c| {
                let s = c.session_key.as_ref().and_then(|k| sessions.iter().find(|s| &s.key == k));
                let card = CardRef {
                    id: c.id,
                    lane: c.lane,
                    worktree: c.worktree.map(PathBuf::from),
                    updated_at: c.updated_at,
                    worker_idle_since: c.updated_at.max(s.map_or(0, |s| s.last_activity)),
                };
                (c.project, card)
            })
            .collect())
    })
    .unwrap_or_default();
    let cards: Vec<CardRef> = by_project.iter().map(|c| c.1.clone()).collect();
    let open = open_paths();
    if open.is_none() {
        tracing::warn!("target sweep: lsof unavailable, nothing deleted");
    }
    let root = crate::settings::data_dir().join("integrate-targets");
    let alive = |d: &Path| build_alive(d, open.as_deref());
    let freed = sweep(&cards, &root, now, policy, integrate_busy, &alive).bytes();
    let pruned = prune_pass(&cards, &root, now, policy, integrate_busy, &alive, super::unit_prune::prune_enabled());
    freed + pruned + prune_own_units(&by_project, now, integrate_busy, policy == Policy::URGENT)
}

/// For the low-disk notice: the urgent sweep, now, whatever the hourly schedule says.
pub fn sweep_now(integrate_busy: bool) -> u64 {
    sweep_stale_targets(secs(std::time::SystemTime::now()), Policy::URGENT, integrate_busy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_pass_is_a_dry_run_by_default_and_never_touches_a_live_or_finished_target() {
        use std::time::{Duration, SystemTime};
        let root = crate::settings::data_dir().join("worktrees").join(format!("moe-test-prune-pass-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mk = |wt: &Path| {
            for (i, h) in ["1111111111111111", "2222222222222222", "3333333333333333", "4444444444444444"].iter().enumerate() {
                let p = wt.join(format!("target/debug/deps/libfoo-{h}.rlib"));
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, vec![b'x'; 100]).unwrap();
                std::fs::create_dir_all(wt.join(format!("target/debug/.fingerprint/foo-{h}"))).unwrap();
                std::fs::File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() - Duration::from_secs((10 + i as u64 * 10) * 86400)).unwrap();
            }
            std::fs::write(wt.join("Cargo.toml"), "").unwrap();
        };
        let (b, r) = (root.join("card-1"), root.join("card-2"));
        mk(&b);
        mk(&r);
        let cards = [card(1, "needs_you", &b, 0), card(2, "ready", &r, 0)];
        let none = root.join("no-integrate");
        let now = unit_prune_now();
        let oldest = b.join("target/debug/deps/libfoo-4444444444444444.rlib");
        assert_eq!(prune_pass(&cards, &none, now, Policy::ROUTINE, false, &|_| false, false), 100, "dry run counts only the parked card's old hash");
        assert!(oldest.exists(), "a dry run deletes nothing");
        assert_eq!(prune_pass(&cards, &none, now, Policy::ROUTINE, false, &|_| true, true), 0, "a live build keeps everything");
        assert!(oldest.exists());
        assert_eq!(prune_pass(&cards, &none, now, Policy::ROUTINE, false, &|_| false, true), 100);
        assert!(!oldest.exists(), "applied");
        assert!(r.join("target/debug/deps/libfoo-4444444444444444.rlib").exists(), "ready is the sweep's, not the prune's");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A worktree with old, cp -cRp-like units (mtimes weeks old) and a fresh fingerprint; returns the oldest unit file.
    fn old_units(wt: &Path) -> Vec<PathBuf> {
        use std::time::{Duration, SystemTime};
        let mut files = vec![];
        for (i, h) in ["1111111111111111", "2222222222222222", "3333333333333333", "4444444444444444"].iter().enumerate() {
            let p = wt.join(format!("target/debug/deps/libfoo-{h}.rlib"));
            file(&p, 100);
            std::fs::create_dir_all(wt.join(format!("target/debug/.fingerprint/foo-{h}"))).unwrap();
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() - Duration::from_secs((30 + i as u64 * 10) * 86400)).unwrap();
            files.push(p);
        }
        file(&wt.join("Cargo.toml"), 1);
        files
    }

    #[test]
    fn prune_pass_ignores_building_and_validating_even_with_no_live_build_and_old_mtimes() {
        let root = crate::settings::data_dir().join("worktrees").join(format!("moe-test-prune-lanes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let lanes = ["building", "validating", "needs_you"];
        let wts: Vec<PathBuf> = (0..3).map(|i| root.join(format!("card-{}", 40 + i))).collect();
        let files: Vec<Vec<PathBuf>> = wts.iter().map(|w| old_units(w)).collect();
        let cards: Vec<CardRef> = lanes.iter().zip(&wts).enumerate().map(|(i, (l, w))| card(40 + i as i64, l, w, 0)).collect();
        let none = root.join("no-integrate");
        for policy in [Policy::ROUTINE, Policy::URGENT] {
            prune_pass(&cards, &none, unit_prune_now(), policy, false, &|_| false, true);
            for i in 0..2 {
                assert!(files[i].iter().all(|f| f.exists()), "{}: every unit stays ({policy:?})", lanes[i]);
            }
        }
        assert!(files[2].iter().any(|f| !f.exists()), "a parked needs_you card is still pruned");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_cloned_target_with_old_mtimes_of_a_validating_card_loses_no_unit() {
        let root = crate::settings::data_dir().join("worktrees").join(format!("moe-test-prune-clone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (src, dst) = (root.join("source"), root.join("card-50"));
        let files = old_units(&src);
        std::fs::create_dir_all(&dst).unwrap();
        // the clone of ADR 0072: cp -cRp keeps the source's mtimes
        let st = std::process::Command::new("cp").arg("-Rp").arg(src.join("target")).arg(dst.join("target")).status().unwrap();
        assert!(st.success());
        file(&dst.join("Cargo.toml"), 1);
        let cards = [card(50, "validating", &dst, 0)];
        let none = root.join("no-integrate");
        let freed = prune_pass(&cards, &none, unit_prune_now(), Policy::URGENT, false, &|_| false, true);
        assert_eq!(freed, 0);
        for f in &files {
            let c = dst.join("target").join(f.strip_prefix(src.join("target")).unwrap());
            assert!(c.exists(), "{} survives", c.display());
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sweep_never_takes_the_target_of_a_validating_card_even_under_urgent_and_idle() {
        let w = worktree("validating-urgent", 60);
        let cards = [card(60, "validating", &w, 1000 * HOUR), card(61, "building", &w, 1000 * HOUR)];
        let none = std::env::temp_dir().join("moe-test-no-integrate-root");
        assert_eq!(sweep(&cards, &none, NOW, Policy::URGENT, false, &never).bytes(), 0);
        assert!(w.join("target/debug/deps/x").exists());
        cleanup(&w);
    }

    fn unit_prune_now() -> u64 {
        super::super::unit_prune::now_secs()
    }

    const NOW: u64 = 10_000_000;
    const HOUR: u64 = 3600;

    fn file(p: &Path, bytes: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![b'x'; bytes]).unwrap();
    }

    /// A fake cargo worktree with a 1000-byte target under Moe's (test) worktrees root.
    fn worktree(tag: &str, card: i64) -> PathBuf {
        let root = crate::settings::data_dir().join("worktrees").join(format!("moe-test-sweep-{tag}-{}", std::process::id()));
        let wt = root.join(format!("card-{card}"));
        file(&wt.join("Cargo.toml"), 1);
        file(&wt.join("target/debug/deps/x"), 1000);
        wt
    }

    fn cleanup(wt: &Path) {
        let _ = std::fs::remove_dir_all(wt.parent().unwrap());
    }

    fn card(id: i64, lane: &str, wt: &Path, age: u64) -> CardRef {
        CardRef { id, lane: lane.into(), worktree: Some(wt.to_path_buf()), updated_at: (NOW - age) as i64, worker_idle_since: (NOW - age) as i64 }
    }

    fn never(_: &Path) -> bool {
        false
    }

    #[test]
    fn the_age_rule_for_finished_cards() {
        let x = DONE_AFTER_SECS;
        assert!(!card_target_due("done", (NOW - x + 1) as i64, NOW, x), "just under X is kept");
        assert!(card_target_due("done", (NOW - x) as i64, NOW, x), "X hours is due");
        assert!(card_target_due("wontdo", 0, NOW, x));
        assert!(!card_target_due("ready", 0, NOW, x), "only done and wontdo");
        assert!(!card_target_due("building", 0, NOW, x));
        assert!(!card_target_due("done", (NOW + 5) as i64, NOW, x), "a future timestamp is fresh");
        assert!(card_target_due("done", NOW as i64, NOW, 0), "the urgent sweep takes a card finished this second");
    }

    #[test]
    fn ready_and_inbox_lose_the_target_on_the_next_pass_and_building_validating_never() {
        let none = std::env::temp_dir().join("moe-test-no-integrate-root");
        let ws: Vec<PathBuf> = (0..4).map(|i| worktree("lanes", 20 + i)).collect();
        let cards = [card(20, "ready", &ws[0], 0), card(21, "inbox", &ws[1], 0), card(22, "building", &ws[2], 100 * HOUR), card(23, "validating", &ws[3], 100 * HOUR)];
        for policy in [Policy::ROUTINE, Policy::URGENT] {
            let r = sweep(&cards, &none, NOW, policy, false, &|_| true);
            assert_eq!((r.bytes(), r.kept_live.len()), (0, 2), "a live build keeps ready and inbox too");
            assert!(ws.iter().all(|w| w.join("target/debug/deps/x").exists()));
        }
        let r = sweep(&cards, &none, NOW, Policy::ROUTINE, false, &never);
        eprintln!("freed {} bytes in {} paths", r.bytes(), r.freed.len());
        assert!(!ws[0].join("target").exists() && !ws[1].join("target").exists(), "ready and inbox are cleaned");
        assert!(ws[2].join("target").exists() && ws[3].join("target").exists(), "building and validating are untouched");
        assert_eq!(r.bytes(), 2000);
        for w in &ws {
            cleanup(w);
        }
    }

    #[test]
    fn needs_you_is_swept_after_24h_idle_or_at_once_when_urgent_and_a_live_build_is_kept() {
        let none = std::env::temp_dir().join("moe-test-no-integrate-root");
        let ws: Vec<PathBuf> = (0..3).map(|i| worktree("needs", 30 + i)).collect();
        // closed but not archived, idle for more than 24 h (the #494 case): due
        let idle = card(30, "needs_you", &ws[0], NEEDS_YOU_AFTER_SECS + HOUR);
        // a worker that is active (or was an hour ago) moves the clock: kept
        let mut active = card(31, "needs_you", &ws[1], 100 * HOUR);
        active.worker_idle_since = (NOW - HOUR) as i64;
        let fresh = card(32, "needs_you", &ws[2], HOUR);
        let cards = [idle, active, fresh];
        let r = sweep(&cards, &none, NOW, Policy::ROUTINE, false, &|_| true);
        assert_eq!((r.bytes(), r.kept_live.len()), (0, 1), "a live build is kept");
        let r = sweep(&cards, &none, NOW, Policy::ROUTINE, false, &never);
        eprintln!("freed {} bytes in {} paths", r.bytes(), r.freed.len());
        assert!(!ws[0].join("target").exists(), "idle 24 h or more: gone");
        assert!(ws[1].join("target").exists() && ws[2].join("target").exists(), "recent activity: kept");
        assert_eq!(r.bytes(), 1000);
        // urgent: at once, a live build still kept
        let r = sweep(&cards, &none, NOW, Policy::URGENT, false, &|d| d == ws[1]);
        assert!(ws[1].join("target").exists() && !ws[2].join("target").exists());
        assert_eq!((r.bytes(), r.kept_live.len()), (1000, 1));
        let r = sweep(&cards, &none, NOW, Policy::URGENT, false, &never);
        assert!(!ws[1].join("target").exists());
        assert_eq!(r.bytes(), 1000);
        for w in &ws {
            cleanup(w);
        }
    }

    #[test]
    fn the_lane_rule() {
        let c = |lane: &str| CardRef { id: 1, lane: lane.into(), worktree: None, updated_at: 0, worker_idle_since: 0 };
        for lane in ["ready", "inbox", "paused", "done", "wontdo"] {
            assert!(lane_target_due(&c(lane), NOW, Policy::ROUTINE), "{lane}");
        }
        assert!(lane_target_due(&c("needs_you"), NOW, Policy::URGENT));
        for lane in ["building", "validating"] {
            assert!(!lane_target_due(&c(lane), NOW, Policy::URGENT), "{lane}");
        }
    }

    #[test]
    fn the_idle_rule_for_integrate_targets() {
        let n = INTEGRATE_IDLE_SECS;
        assert!(!integrate_target_due(NOW - n, NOW, n, false), "exactly N days is kept");
        assert!(integrate_target_due(NOW - n - 1, NOW, n, false));
        assert!(!integrate_target_due(NOW - n - 1, NOW, n, true), "never while an integrate runs");
        assert!(!integrate_target_due(NOW + 1, NOW, n, false));
    }

    #[test]
    fn sweep_takes_old_done_and_wontdo_cards_and_reports_bytes_per_path() {
        let (a, b, c, d) = (worktree("age", 1), worktree("age2", 2), worktree("age3", 3), worktree("age4", 4));
        let cards = [card(1, "done", &a, DONE_AFTER_SECS + HOUR), card(2, "wontdo", &b, DONE_AFTER_SECS + 1), card(3, "done", &c, HOUR), card(4, "building", &d, 100 * HOUR)];
        let none = std::env::temp_dir().join("moe-test-no-integrate-root");
        let r = sweep(&cards, &none, NOW, Policy::ROUTINE, false, &never);
        assert!(!a.join("target").exists() && !b.join("target").exists(), "old finished cards lose their target");
        assert!(a.join("Cargo.toml").exists(), "the worktree stays");
        assert!(c.join("target").exists(), "done an hour ago: kept");
        assert!(d.join("target").exists(), "a building card is never swept, however old");
        assert_eq!(r.freed.len(), 2);
        assert!(r.freed.iter().all(|(_, bytes)| *bytes == 1000));
        assert_eq!(r.bytes(), 2000);
        // the urgent policy takes the fresh done card too, still not the building one
        let r = sweep(&cards, &none, NOW, Policy::URGENT, false, &never);
        assert!(!c.join("target").exists() && d.join("target").exists());
        assert_eq!(r.bytes(), 1000);
        for w in [a, b, c, d] {
            cleanup(&w);
        }
    }

    #[test]
    fn a_live_build_is_never_swept_even_for_a_done_card() {
        let w = worktree("live", 5);
        let cards = [card(5, "done", &w, 100 * HOUR)];
        let none = std::env::temp_dir().join("moe-test-no-integrate-root");
        let r = sweep(&cards, &none, NOW, Policy::ROUTINE, false, &|_| true);
        assert!(w.join("target/debug/deps/x").exists());
        assert_eq!((r.bytes(), r.kept_live.clone()), (0, vec![w.clone()]));
        // without a live build it goes
        assert_eq!(sweep(&cards, &none, NOW, Policy::ROUTINE, false, &never).bytes(), 1000);
        cleanup(&w);
    }

    #[test]
    fn a_process_inside_the_worktree_keeps_its_target() {
        // a real process with its cwd in the fake worktree, seen through the real lsof
        let w = worktree("proc", 6);
        let mut child = std::process::Command::new("sleep").arg("30").current_dir(&w).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let open = open_paths();
        let alive = build_alive(&w, open.as_deref());
        // make the target old so only the process can be what keeps it
        let cards = [card(6, "done", &w, 100 * HOUR)];
        let none = std::env::temp_dir().join("moe-test-no-integrate-root");
        let r = sweep(&cards, &none, NOW, Policy::ROUTINE, false, &|d| build_alive(d, open.as_deref()));
        let _ = child.kill();
        let _ = child.wait();
        assert!(alive, "lsof sees the process cwd");
        assert!(w.join("target/debug/deps/x").exists(), "kept while the process runs");
        assert_eq!(r.bytes(), 0);
        cleanup(&w);
    }

    #[cfg(unix)]
    #[allow(unsafe_code)]
    #[test]
    fn a_held_cargo_lock_is_a_live_build() {
        use std::os::fd::AsRawFd;
        let w = worktree("lock", 7);
        let lock = w.join("target/debug/.cargo-lock");
        file(&lock, 0);
        assert!(!cargo_lock_held(&w), "an unlocked lock file is not a build");
        let f = std::fs::File::open(&lock).unwrap();
        // SAFETY: flock on a descriptor we own, released when `f` drops.
        assert_eq!(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
        assert!(cargo_lock_held(&w), "cargo holds it for the whole build");
        let cards = [card(7, "done", &w, 100 * HOUR)];
        let none = std::env::temp_dir().join("moe-test-no-integrate-root");
        // lsof says nothing; the lock alone keeps it
        let r = sweep(&cards, &none, NOW, Policy::ROUTINE, false, &|d| cargo_lock_held(d));
        assert_eq!(r.bytes(), 0);
        assert!(w.join("target/debug/deps/x").exists());
        drop(f);
        // A sibling test may be mid-`fork` with a copy of our descriptor (the lock lives until the child's exec): wait it out.
        let free = (0..50).any(|_| {
            let free = !cargo_lock_held(&w);
            if !free {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            free
        });
        assert!(free, "released once the descriptor is closed");
        cleanup(&w);
    }

    #[test]
    fn unreadable_lsof_counts_as_alive_and_a_quiet_worktree_does_not() {
        let w = worktree("quiet", 8);
        assert!(build_alive(&w, None), "no lsof: nothing is deleted blind");
        assert!(!build_alive(&w, Some(&[])), "no process, no lock: free to clean, even right after a build");
        cleanup(&w);
    }

    #[test]
    fn idle_integrate_targets_go_but_not_while_an_integrate_runs_or_a_build_is_alive() {
        let root = moe_tmp::TempPath::dir("moe-test-integrate-targets");
        let (idle, live, young) = (root.join("proj-a-1"), root.join("proj-b-2"), root.join("proj-c-3"));
        for d in [&idle, &live, &young] {
            file(&d.join("debug/deps/x"), 500);
        }
        // `young` was just built (real mtime); the others are judged against a `now` a month ahead
        let later = secs(std::time::SystemTime::now()) + 30 * 24 * 3600;
        let only_young_touched = |d: &Path| d == live;
        // an integrate is running: nothing in integrate-targets is touched
        let r = sweep(&[], &root, later, Policy::ROUTINE, true, &never);
        assert_eq!(r.bytes(), 0);
        assert!(idle.exists() && live.exists() && young.exists());
        // not running, `live` has a build in it
        let r = sweep(&[], &root, later, Policy::ROUTINE, false, &only_young_touched);
        assert!(!idle.exists() && !young.exists(), "idle for more than N days: gone");
        assert!(live.join("debug/deps/x").exists(), "a build in it: kept");
        assert_eq!(r.kept_live, vec![live.clone()]);
        assert_eq!(r.freed.len(), 2);
        assert_eq!(r.bytes(), 1000);
        // a project that integrated recently keeps its warm target
        file(&young.join("debug/deps/x"), 500);
        let r = sweep(&[], &root, secs(std::time::SystemTime::now()) + 2 * 24 * 3600, Policy::ROUTINE, false, &never);
        assert!(young.exists(), "2 days idle < N");
        assert_eq!(r.bytes(), 0);
    }

    #[test]
    fn every_cargo_lock_is_checked_and_held_while_deleting() {
        let root = moe_tmp::TempPath::dir("moe-sweep-locks");
        for (dir, name) in [("target/debug", ".cargo-build-lock"), ("target/wasm32/debug", ".cargo-artifact-lock"), ("target/debug", ".cargo-lock")] {
            let wt = root.join(name);
            let lock = wt.join(dir).join(name);
            std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
            std::fs::write(&lock, "").unwrap();
            let ours = TargetLocks::take(&wt).expect("nobody builds");
            assert!(cargo_lock_held(&wt), "{name}: held by us while we delete");
            drop(ours);
            assert!(!cargo_lock_held(&wt), "{name}: released");
        }
    }

    #[test]
    fn the_shared_build_folder_is_swept_only_when_the_disk_is_almost_full() {
        let d = moe_tmp::TempPath::dir("moe-sweep-shared");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join(".cargo")).unwrap();
        std::fs::write(d.join("Cargo.toml"), "[package]\nname = \"mine\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n").unwrap();
        std::fs::write(d.join("src/lib.rs"), "").unwrap();
        std::fs::write(d.join(".cargo/config.toml"), "[build]\nbuild-dir = \"{workspace-root}/shared\"\n").unwrap();
        std::fs::create_dir_all(d.join("shared/debug/build/mine")).unwrap();
        assert_eq!(own_unit_targets(&d, &[], true, false), []);
        let urgent = own_unit_targets(&d, &[], true, true);
        assert_eq!(urgent.len(), 1);
        assert_eq!(urgent[0].1.canonicalize().unwrap(), d.join("shared").canonicalize().unwrap());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_own_crate_pass_skips_a_live_or_locked_target_and_counts_real_bytes() {
        let root = moe_tmp::TempPath::dir("moe-sweep-own");
        let target = root.join("target");
        let mut units = vec![];
        for (i, h) in ["1111111111111111", "2222222222222222"].iter().enumerate() {
            let p = target.join(format!("debug/deps/libmine-{h}.rlib"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, vec![b'x'; 8192]).unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs((2 + i as u64) * 3600)).unwrap();
            f.sync_all().unwrap();
            units.push(p);
        }
        std::fs::create_dir_all(target.join("debug/.fingerprint")).unwrap();
        std::fs::write(target.join("debug/.cargo-build-lock"), "").unwrap();
        let members = ["mine".to_string()].into();
        let targets = [(target.clone(), target.clone())];
        let now = super::super::unit_prune::now_secs();
        assert_eq!(own_units_pass(&targets, &members, now, &|_| true), 0);
        let held = TargetLocks::take(&target).unwrap();
        assert_eq!(own_units_pass(&targets, &members, now, &|_| false), 0);
        assert!(units[1].exists(), "a locked target is skipped");
        drop(held);
        assert_eq!(own_units_pass(&targets, &members, now, &|_| false), 8192);
        assert!(units[0].exists() && !units[1].exists());
    }
}
