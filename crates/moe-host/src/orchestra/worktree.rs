use std::path::{Path, PathBuf};

use moe_core::resources::{BuildFolder, BuildKind};

use super::short;

/// Where a card's worker gets its own checkout, outside the repo.
pub fn worktree_dir(project: &Path, card: i64) -> PathBuf {
    crate::settings::data_dir().join("worktrees").join(project_slug(project)).join(format!("card-{card}"))
}

pub(crate) fn project_slug(project: &Path) -> String {
    let name = project.file_name().map_or_else(|| "project".into(), |n| n.to_string_lossy().into_owned());
    let h = project.display().to_string().bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    format!("{name}-{h:08x}")
}

/// The Moe-private cargo target of a project's integrate gates (ADR 0041). Outside the checkout and outside
/// `worktrees/`, so neither git, bundle.sh, the user's cargo nor `clean_target` ever touch it.
pub fn integrate_target_dir(project: &Path) -> PathBuf {
    crate::settings::data_dir().join("integrate-targets").join(project_slug(project))
}

/// Deletes the project's private integrate target (ADR 0041); the next integrate builds cold. Blocking.
pub fn clean_integrate_target(project: &Path) -> bool {
    let dir = integrate_target_dir(project);
    if !dir.is_dir() {
        return false;
    }
    let r = std::fs::remove_dir_all(&dir);
    tracing::info!(dir = %dir.display(), ok = r.is_ok(), "integrate target cleaned");
    r.is_ok()
}

/// A folder inside Moe's worker worktrees root: it belongs to its origin project, so it is never
/// a project of its own nor gets an orchestrator. The user's own git worktrees live elsewhere.
pub fn is_worker_worktree(p: &Path) -> bool {
    p.starts_with(crate::settings::data_dir().join("worktrees"))
}

pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new("git").arg("-C").arg(dir).args(args).env("GIT_OPTIONAL_LOCKS", "0").output().map_err(|e| format!("git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Whether a git failure is a lock collision (`index.lock`, `HEAD.lock`, ...) worth retrying.
pub fn is_lock_error(e: &str) -> bool {
    e.contains(".lock")
}

/// Whether a failed attempt (1-based) is retried: only lock collisions, up to `max` attempts.
pub fn should_retry(e: &str, attempt: u32, max: u32) -> bool {
    attempt < max && is_lock_error(e)
}

const WORKTREE_ATTEMPTS: u32 = 3;
const WORKTREE_BACKOFF: std::time::Duration = std::time::Duration::from_millis(200);

/// One lock per project: parallel `git worktree add/remove` collide on `.git/worktrees/*/index.lock`.
/// Held only around the git call itself, never across gates or other long work.
fn project_lock(project: &Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    static LOCKS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<PathBuf, std::sync::Arc<std::sync::Mutex<()>>>>> = std::sync::OnceLock::new();
    let mut m = LOCKS.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    m.entry(project.to_path_buf()).or_default().clone()
}

/// Runs a `git worktree` command serialised per project, retrying on lock collisions.
pub(crate) fn git_worktree(project: &Path, args: &[&str]) -> Result<String, String> {
    let lock = project_lock(project);
    let _held = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut attempt = 1;
    loop {
        match git(project, args) {
            Err(e) if should_retry(&e, attempt, WORKTREE_ATTEMPTS) => {
                tracing::warn!(attempt, error = %e, "git worktree hit a lock; retrying");
                std::thread::sleep(WORKTREE_BACKOFF);
                attempt += 1;
            }
            r => return r,
        }
    }
}

/// The card's branch: the one it already has, whatever its name, or `moe/MOE-1099` for its first worker (card #1123). The worktree's folder
/// stays `card-<id>`.
pub fn card_branch(card: &moe_db::Card) -> String {
    card.branch.clone().unwrap_or_else(|| format!("moe/{}", card.code()))
}

/// [`card_branch`] of the card with this id. Blocking.
fn branch_by_id(card: i64) -> Result<String, String> {
    crate::store::read("card", |db| db.card(card)).map(|c| card_branch(&c)).ok_or_else(|| "no such card".into())
}

/// A worktree on `branch` for the card (reused on a retry); the bool says it was just created.
pub fn ensure_worktree(project: &Path, card: i64, branch: &str, base: &str) -> Result<(PathBuf, bool), String> {
    let dir = worktree_dir(project, card);
    if dir.join(".git").exists() {
        link_sibling_deps(project, &dir);
        return Ok((dir, false));
    }
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let d = dir.display().to_string();
    let made = if git(project, &["rev-parse", "--verify", "--quiet", branch]).is_ok() {
        git_worktree(project, &["worktree", "add", &d, branch])
    } else {
        git_worktree(project, &["worktree", "add", "-b", branch, &d, base])
    };
    made?;
    link_sibling_deps(project, &dir);
    tracing::info!(card, dir = %dir.display(), %branch, "worker worktree created");
    Ok((dir, true))
}

/// What [`sync_with_base`] found; both parts are optional.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct BaseSync {
    /// For the card's log: the branch moved (old → new SHA), or was left alone and why.
    pub note: Option<String>,
    /// For the worker's brief: the base moved on past a branch that has its own commits.
    pub brief_line: Option<String>,
}

/// A reused worktree whose branch has no commits of its own sits on the base it was cut from, however old (card #539). At spawn
/// time, before the worker reads anything: such a branch moves to the current `base` (a fast-forward, `git reset --hard` on a clean
/// checkout; the old SHA stays in the reflog). A dirty checkout, a build running in it, or a different branch checked out is left
/// untouched and noted. A branch with its own commits is never touched: the brief says how far the base went since the merge-base
/// (the same merge-base, so the count matches). Live leases and sessions are not checked here: `spawn_refusal` refuses them before every
/// `spawn_worker`, and this runs after the spawn's own lease, so a check here would refuse the worker being started (council, card #539).
/// Blocking; every failure is logged and leaves the worktree as it was.
pub fn sync_with_base(dir: &Path, branch: &str, base: &str, card: i64) -> BaseSync {
    sync_with_base_using(dir, branch, base, card, &super::target_sweep::cargo_lock_held)
}

/// [`sync_with_base`] with the "is a build running here" check supplied by the caller.
pub fn sync_with_base_using(dir: &Path, branch: &str, base: &str, card: i64, busy: &dyn Fn(&Path) -> bool) -> BaseSync {
    let rev = |r: &str| git(dir, &["rev-parse", "--verify", "--quiet", &format!("{r}^{{commit}}")]);
    let (Ok(base_sha), Ok(old)) = (rev(base), rev(branch)) else {
        tracing::warn!(card, branch, base, "base sync skipped: a ref did not resolve");
        return BaseSync::default();
    };
    let count = |range: &str| git(dir, &["rev-list", "--count", range]).ok().and_then(|n| n.parse::<u64>().ok());
    if old == base_sha {
        return BaseSync::default();
    }
    match count(&format!("{base_sha}..{old}")) {
        Some(0) => {
            let skip = |why: &str| {
                tracing::warn!(card, branch, %old, %base_sha, why, "branch without own commits not moved to the base");
                BaseSync { note: Some(format!("branch {branch} has no commits of its own and sits behind {base} ({}), but was not moved: {why}", &old[..old.len().min(9)])), brief_line: None }
            };
            if git(dir, &["symbolic-ref", "--short", "HEAD"]).as_deref() != Ok(branch) {
                return skip("the worktree is not on that branch");
            }
            match git(dir, &["status", "--porcelain"]) {
                Ok(s) if s.is_empty() => {}
                Ok(_) => return skip("the worktree has uncommitted changes"),
                Err(e) => return skip(&e),
            }
            if busy(dir) {
                return skip("a build is running in it");
            }
            if let Err(e) = git(dir, &["reset", "--hard", "-q", &base_sha]) {
                return skip(&e);
            }
            tracing::info!(card, branch, %old, new = %base_sha, "branch without own commits moved to the current base");
            BaseSync { note: Some(format!("branch {branch} had no commits of its own: moved {} → {} (current {base}); the old head stays in the reflog", &old[..old.len().min(9)], &base_sha[..base_sha.len().min(9)])), brief_line: None }
        }
        Some(own) => {
            let Some(mb) = git(dir, &["merge-base", &base_sha, &old]).ok() else { return BaseSync::default() };
            let behind = count(&format!("{mb}..{base_sha}")).unwrap_or(0);
            tracing::info!(card, branch, own, behind, "branch has its own commits; left as it is");
            let brief_line = (behind > 0).then(|| format!("\n\nNote: `{base}` has moved {behind} commit(s) since this branch's merge-base ({}); this branch has {own} commit(s) of its own. Merge or rebase `{base}` before you rely on what the code looks like here.", &mb[..mb.len().min(9)]));
            BaseSync { note: None, brief_line }
        }
        None => BaseSync::default(),
    }
}

/// A saved worker can outlive its checkout after integration. Recreate that exact checkout on reconnect.
pub fn restore_session_worktree(project: &Path, card: i64, cwd: &Path) -> Result<(), String> {
    if cwd.is_dir() {
        return Ok(());
    }
    if cwd != worktree_dir(project, card) {
        return Err(format!("working directory is unavailable: {}", cwd.display()));
    }
    let base = super::base_branch(project).ok_or("project base branch is not set")?;
    ensure_worktree(project, card, &branch_by_id(card)?, &base).map(|_| ())
}

/// A card reopened after its integrate lost its worktree (the landing swept it, card #631): recreate it from the card's branch, which
/// keeps every commit, and warm it like a fresh one. `Ok(true)` when it was created now, `Ok(false)` when it was already there (or `dir`
/// is the project root, a card without a worktree). Blocking; safe to call from two places at once (the loser finds the checkout made).
pub fn recreate_worktree(project: &Path, card: i64, dir: &Path) -> Result<bool, String> {
    if dir.join(".git").exists() || dir == project {
        return Ok(false);
    }
    if dir != worktree_dir(project, card) {
        return Err(format!("working directory is unavailable: {}", dir.display()));
    }
    let base = super::base_branch(project).ok_or("project base branch is not set")?;
    let branch = branch_by_id(card)?;
    match ensure_worktree(project, card, &branch, &base) {
        Ok((d, created)) => {
            tracing::info!(card, dir = %d.display(), created, "reopened card: worktree recreated from its branch");
            if created && let Some(e) = setup_worktree(project, &d, &branch, card, true) {
                crate::store::log_card("setup note", card, "note", &e);
            }
            Ok(created)
        }
        Err(_) if dir.join(".git").exists() => Ok(false),
        Err(e) => Err(e),
    }
}

/// Symlinks sibling dependencies (such as `../lib.core`) next to the worker's worktree
/// so relative path dependencies resolve identically to the main checkout (card #18).
fn link_sibling_deps(project: &Path, worktree: &Path) {
    let (Some(proj_parent), Some(wt_parent)) = (project.parent(), worktree.parent()) else { return };
    let own_name = project.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let mut manifests: Vec<(usize, PathBuf)> = vec![(0, project.join("Cargo.toml")), (0, project.join("package.json"))];
    if let Ok(rd) = std::fs::read_dir(project) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_dir() || entry.file_name().to_str().is_some_and(|n| n.starts_with('.') || n == "target" || n == "node_modules") {
                continue;
            }
            manifests.push((1, p.join("Cargo.toml")));
            manifests.push((1, p.join("package.json")));
            if let Ok(sub) = std::fs::read_dir(&p) {
                for s in sub.flatten() {
                    let sp = s.path();
                    if sp.is_dir() {
                        manifests.push((2, sp.join("Cargo.toml")));
                        manifests.push((2, sp.join("package.json")));
                    }
                }
            }
        }
    }
    let mut siblings = std::collections::BTreeSet::new();
    for (depth, path) in manifests {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let needle = "../".repeat(depth + 1);
        for token in text.split(['"', '\'']) {
            let raw = token.strip_prefix("file:").unwrap_or(token);
            if let Some(rest) = raw.strip_prefix(&needle)
                && !rest.starts_with("../")
                && let Some(sib) = rest.split(['/', '\\']).next()
                && !sib.is_empty()
                && sib != "."
                && sib != ".."
                && sib != own_name
                && !sib.starts_with("card-")
            {
                siblings.insert(sib.to_string());
            }
        }
    }
    for sib in siblings {
        let src = proj_parent.join(&sib);
        let dst = wt_parent.join(&sib);
        if src.is_dir() && !dst.exists() && dst.symlink_metadata().is_err() {
            match crate::platform::link_dir(&src, &dst) {
                Ok(()) => tracing::info!(sibling = %sib, src = %src.display(), dst = %dst.display(), "linked sibling dependency for worker worktree"),
                Err(e) => tracing::warn!(sibling = %sib, error = %e, "could not symlink sibling dependency"),
            }
        }
    }
}

/// A project's worktree scripts, from the `.moe/worktree.toml` it commits (ADR 0013).
#[derive(Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorktreeScripts {
    /// Runs once when a worker worktree is created.
    pub setup: Option<String>,
    /// Optional command the worker/user can start (a dev server).
    pub run: Option<String>,
    /// Runs before the worktree is removed.
    pub archive: Option<String>,
    /// The project's gates, replacing the command guessed from its build files.
    pub gates: Option<String>,
    /// Seconds each script may take (default 600).
    pub timeout: Option<u64>,
    /// Seconds the gates command may take (default 1200).
    pub gates_timeout: Option<u64>,
    /// A card waiting for a gate slot longer than `gates_timeout` × this raises a coordinator notice (default 1.5).
    pub gate_slot_wait_factor: Option<f64>,
    /// Maximum consecutive auto-heal rounds on failed gates before escalating to `needs_you` (default 3, max 10).
    pub max_heal_attempts: Option<u32>,
    /// Free GB below which Autopilot starts no worker and integrates nothing (default: a cold worker build plus 2 GB; ADR 0036).
    pub min_free_gb: Option<u64>,
    /// Gates wait for disk (estimate + `min_free_gb`) instead of failing, run one at a time when it is tight, and go back to the
    /// queue on ENOSPC (ADR 0088). Default false: the earlier behaviour.
    pub gate_disk_queue: Option<bool>,
    /// `false` keeps gates and workers off sccache; `true` forces it on. Beats the global cargo config (ADR 0089).
    pub sccache: Option<bool>,
    /// The gate as named steps in groups (`["name: cmd", "name@dir: cmd"]`), timed per step, a group's steps run together when the
    /// disk allows. Used only with `gate_steps_on = true` (ADR 0093); otherwise `gates` runs as before.
    pub gate_steps: Option<Vec<Vec<String>>>,
    /// The staged plan of the integrate gate (ADR 0105, card #736), same shape as `gate_steps`. Absent: the integrate uses `gate_steps`,
    /// with `MOE_GATE_PHASE=integrate` in its environment so a phase-aware step runs the whole suite.
    pub integrate_gate_steps: Option<Vec<Vec<String>>>,
    /// Turns the staged plan on (default false: the single `gates` command).
    pub gate_steps_on: Option<bool>,
    /// `false` turns off the integrate's per-binary test result cache (ADR 0117, card #838): every test binary runs. Default true.
    pub gate_test_cache: Option<bool>,
    /// `true` lets a small, low-risk diff skip the clean-context reviewer and run only the card plan at integrate (ADR 0119, card #839).
    /// Default false.
    pub fast_lane: Option<bool>,
    /// Up to this many ready cards integrate as one batch with one gate (ADR 0126, card #971), at most 5. Default 1: one at a time.
    pub integrate_batch: Option<u32>,
    /// `true` lets the target sweep remove old builds of the project's own crates where the unit prune already may (card #1087).
    /// Default false.
    pub prune_own_units: Option<bool>,
    /// GB of disk each worker's heavy cargo task reserves before it takes a machine slot, on top of `min_free_gb` (card #1087).
    /// Default: no reservation.
    pub task_disk_gb: Option<u64>,
    /// `true` lets the members of the council an issue is marked with, and an adversary when it weighs, review beside the common reviewer
    /// (ADR 0236, MOE-1591). Default false.
    pub review_council: Option<bool>,
}

/// Every key `WorktreeScripts` reads. Keep in step with the struct (a test checks it).
const SCRIPT_KEYS: &[&str] = &[
    "setup", "run", "archive", "gates", "timeout", "gates_timeout", "gate_slot_wait_factor", "max_heal_attempts", "min_free_gb", "gate_disk_queue", "sccache", "gate_steps", "gate_steps_on", "integrate_gate_steps", "gate_test_cache", "fast_lane", "integrate_batch", "prune_own_units", "task_disk_gb", "review_council",
];

/// Parses a `.moe/worktree.toml`. A key this build does not know (a file written for a newer Moe) is dropped with a warning
/// and the rest is kept; a wrong type or broken TOML is still an error.
pub fn parse_worktree_scripts(text: &str) -> Result<WorktreeScripts, toml::de::Error> {
    let mut table: toml::Table = toml::from_str(text)?;
    table.retain(|k, _| {
        let known = SCRIPT_KEYS.contains(&k);
        if !known {
            tracing::warn!(key = %k, ".moe/worktree.toml has an unknown key; ignoring it and keeping the rest");
        }
        known
    });
    table.try_into()
}

/// The scripts of the worktree `dir`; None when there is no file, or when it does not parse (logged).
pub fn worktree_scripts(dir: &Path) -> Option<WorktreeScripts> {
    let text = std::fs::read_to_string(dir.join(".moe/worktree.toml")).ok()?;
    match parse_worktree_scripts(&text) {
        Ok(s) => Some(s),
        Err(e) => {
            tracing::warn!(dir = %dir.display(), error = %e, ".moe/worktree.toml is invalid; using the defaults");
            None
        }
    }
}

/// The project's cargo build-dir, when it is set apart from its target/ and one of the project's own crates was built in it
/// (card #1087): with a shared `build.build-dir` the checkout's target/ has only the finished programs, and the shared folder
/// may hold only other projects' units.
pub(super) fn shared_build_dir(project: &Path) -> Option<PathBuf> {
    if !project.join("Cargo.toml").is_file() {
        return None;
    }
    // The integrate gate exports these to point cargo elsewhere; here the question is what the project itself configures.
    let out = std::process::Command::new("cargo").args(["metadata", "--no-deps", "--offline", "--format-version", "1"]).current_dir(project).env_remove("CARGO_BUILD_BUILD_DIR").env_remove("CARGO_TARGET_DIR").output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let build = PathBuf::from(v["build_directory"].as_str()?);
    let built = v["packages"].as_array()?.iter().filter_map(|p| p["name"].as_str()).any(|n| build.join("debug/build").join(n).is_dir());
    (built && Some(build.as_path()) != v["target_directory"].as_str().map(Path::new)).then_some(build)
}

/// Every build folder on disk of `projects`: each one's `target/`, its integrate target, its worktrees' targets and the
/// cargo build-dir when set apart (card #1095). Blocking (reads the disk, asks cargo).
pub fn build_folders(projects: &[PathBuf]) -> Vec<BuildFolder> {
    build_folders_in(&crate::settings::data_dir(), projects)
}

pub(super) fn build_folders_in(data: &Path, projects: &[PathBuf]) -> Vec<BuildFolder> {
    let mut out: Vec<BuildFolder> = vec![];
    let mut add = |dir: PathBuf, project: &Path, kind| {
        if dir.is_dir() && !out.iter().any(|f| f.dir == dir) {
            out.push(BuildFolder { dir, project: project.to_path_buf(), kind });
        }
    };
    for project in projects {
        add(project.join("target"), project, BuildKind::Project);
        add(data.join("integrate-targets").join(project_slug(project)), project, BuildKind::Integrate);
        for e in std::fs::read_dir(data.join("worktrees").join(project_slug(project))).into_iter().flatten().flatten() {
            if let Some(card) = e.file_name().to_str().and_then(|n| n.strip_prefix("card-")?.parse().ok()) {
                add(e.path().join("target"), project, BuildKind::Worktree(card));
            }
        }
        if let Some(dir) = shared_build_dir(project) {
            add(dir, project, BuildKind::Shared);
        }
    }
    out
}

/// Where a new worktree copies compiled dependencies from: the integrate's own target (card #978), the only one every integrate
/// keeps fresh, built with the environment and the targets (wasm32, Linux) the gates use; while it holds no build, the configured
/// [`shared_build_dir`] (card #1087); else the checkout's `target/`. A target with only finished programs in it holds no build.
pub(super) fn warm_target(project: &Path) -> PathBuf {
    let built = |d: &PathBuf| d.join("debug/build").is_dir() || d.join("debug/deps").is_dir();
    Some(integrate_target_dir(project)).filter(built).or_else(|| shared_build_dir(project)).unwrap_or_else(|| project.join("target"))
}

/// Shell command in the worktree, with the `MOE_*` variables.
fn script_command(script: &str, project: &Path, dir: &Path, branch: &str, card: i64) -> std::process::Command {
    let mut c = crate::platform::shell_command(script, false);
    c.current_dir(dir).env("MOE_PROJECT", project).env("MOE_WORKTREE", dir).env("MOE_BRANCH", branch).env("MOE_CARD", card.to_string()).env("MOE_WARM_TARGET", warm_target(project));
    c
}

/// Spawns `command` in its own process group, drains stdout/stderr, and kills the whole group at
/// `timeout` (grandchildren such as cargo or cp would otherwise keep the pipes open forever).
/// Err says why it did not finish; Ok is (exit status, stdout, stderr). Blocking.
pub fn run_process(command: std::process::Command, label: &str, timeout: std::time::Duration) -> Result<(std::process::ExitStatus, String, String), String> {
    crate::platform::run_in_process_group(command, label, timeout)
}

/// Runs one script and logs its output; Err says why it failed (non-zero exit, timeout). Blocking.
fn run_script(kind: &str, script: &str, timeout: Option<u64>, project: &Path, dir: &Path, branch: &str, card: i64) -> Result<(), String> {
    let (status, out, err) = run_process(script_command(script, project, dir, branch, card), &format!("{kind} script"), std::time::Duration::from_secs(timeout.unwrap_or(600)))?;
    tracing::info!(card, kind, stdout = %out.trim(), stderr = %err.trim(), "worktree script output");
    if status.success() { Ok(()) } else { Err(format!("{kind} script failed ({status}): {}", short(err.trim(), 400))) }
}

/// Prepares a new worker worktree by running the project's `setup` script from `.moe/worktree.toml`
/// (ADR 0013). Blocking, off the UI thread. A failure is returned as a note for the card; the worker
/// starts anyway. The script runs only on a freshly `created` worktree: on a reused one (a respawn)
/// it could overwrite the worker's own build state.
pub fn setup_worktree(project: &Path, dir: &Path, branch: &str, card: i64, created: bool) -> Option<String> {
    let Some(WorktreeScripts { setup: Some(script), timeout, .. }) = worktree_scripts(dir) else {
        return None;
    };
    // A worktree whose target clean_target removed (ADR 0036) is warmed again; any other reused one is left alone,
    // because a setup script may not be idempotent.
    let marker = cleaned_marker(dir);
    let target_cleaned = marker.exists() && !dir.join("target").exists();
    let _ = std::fs::remove_file(&marker);
    if !created && !target_cleaned {
        tracing::info!(card, "worktree reused: setup script not run again");
        return None;
    }
    run_script("setup", &script, timeout, project, dir, branch, card).err().inspect(|e| tracing::warn!(card, error = %e, "worktree setup failed; the worker starts anyway"))
}

/// Left next to the worktree (outside the checkout, so git never sees it) by `clean_target`.
fn cleaned_marker(dir: &Path) -> PathBuf {
    dir.parent().unwrap_or(dir).join(format!(".cleaned-{}", dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())))
}

/// What `clean_target_with` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cleaned {
    /// Removed; the bytes that were in it.
    Removed(u64),
    /// A build may be running in it (cargo lock held, a process in the worktree, or written moments ago): kept.
    Live,
    /// Not a Moe worker worktree, no Cargo.toml, no `target/`, or the delete failed.
    Nothing,
}

/// Deletes a worker worktree's cargo `target/` once the card leaves building/validating (ADR 0036).
/// Only inside Moe's worker worktrees root, never a project checkout, and never one a build is using (card #495).
/// Blocking; returns whether it was removed.
pub fn clean_target(dir: &Path) -> bool {
    let open = super::tmp_sweep::open_paths();
    matches!(clean_target_with(dir, &|d| super::target_sweep::build_alive(d, open.as_deref())), Cleaned::Removed(_))
}

/// [`clean_target`] with the "is a build alive here" check supplied by the caller (the sweep reads `lsof` once for
/// all its candidates).
pub fn clean_target_with(dir: &Path, alive: &dyn Fn(&Path) -> bool) -> Cleaned {
    let target = dir.join("target");
    if !is_worker_worktree(dir) || !dir.join("Cargo.toml").exists() || !target.is_dir() {
        return Cleaned::Nothing;
    }
    if alive(dir) {
        tracing::info!(dir = %dir.display(), "worker target kept: a build is alive in it");
        return Cleaned::Live;
    }
    let size = super::tmp_sweep::dir_size(&target);
    // Rename first (atomic, outside the checkout so git never sees it): a quick return to building must not
    // find a half-deleted target/ and skip the warm-up.
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let trash = dir.parent().unwrap_or(dir).join(format!(".trash-{}-{nanos}", dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())));
    let r = std::fs::rename(&target, &trash).and_then(|()| std::fs::remove_dir_all(&trash));
    tracing::info!(dir = %dir.display(), ok = r.is_ok(), freed_bytes = size, "worker target cleaned");
    if let Err(e) = &r {
        // The half-deleted trash stays behind; `sweep_worktree_leftovers` retries it later.
        tracing::warn!(dir = %dir.display(), trash = %trash.display(), error = %e, "worker target removal failed; the trash is left for the sweep");
        return Cleaned::Nothing;
    }
    let _ = std::fs::write(cleaned_marker(dir), "");
    Cleaned::Removed(size)
}

/// `.trash-*` (a target whose delete failed) or `.cleaned-card-N` (a marker): the only names the sweep may touch.
fn leftover_kind(name: &str) -> Option<bool> {
    if name.starts_with(".trash-") {
        return Some(true);
    }
    let n = name.strip_prefix(".cleaned-card-")?;
    (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some(false)
}

/// Sweeps what `clean_target` leaves behind (ADR 0036) in the worktrees root `root`: `.trash-*` dirs (never in
/// use, the rename is atomic) and `.cleaned-card-N` markers whose `card-N` worktree is gone. Looks only at direct
/// children of `root` and of its project folders, and never follows symlinks. Blocking: run it off the UI
/// thread. Returns the bytes freed.
pub fn sweep_worktree_leftovers(root: &Path) -> u64 {
    let mut dirs = vec![root.to_path_buf()];
    if let Ok(rd) = std::fs::read_dir(root) {
        dirs.extend(rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()));
    }
    let mut freed = 0;
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(is_trash) = leftover_kind(&name) else { continue };
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
            if is_trash && meta.is_dir() {
                let size = super::tmp_sweep::dir_size(&path);
                let r = std::fs::remove_dir_all(&path);
                tracing::info!(path = %path.display(), size_bytes = size, ok = r.is_ok(), "worktree sweep: trash");
                if let Err(e) = r {
                    tracing::warn!(path = %path.display(), error = %e, "worktree sweep: trash not removed; retried on the next sweep");
                } else {
                    freed += size;
                }
            } else if !is_trash && meta.is_file() {
                let card = name.trim_start_matches(".cleaned-");
                if std::fs::symlink_metadata(dir.join(card)).is_err() {
                    let r = std::fs::remove_file(&path);
                    tracing::info!(path = %path.display(), ok = r.is_ok(), "worktree sweep: stale marker");
                }
            }
        }
    }
    freed
}

/// Runs the project's archive script, if any, before the worktree is removed. Blocking.
pub fn archive_worktree(project: &Path, dir: &Path, branch: &str, card: i64) {
    if let Some(WorktreeScripts { archive: Some(script), timeout, .. }) = worktree_scripts(dir)
        && let Err(e) = run_script("archive", &script, timeout, project, dir, branch, card)
    {
        tracing::warn!(card, error = %e, "worktree archive failed; removing the worktree anyway");
    }
}

/// Runs the archive script and removes the worktree (git refuses when it has local changes).
/// Blocking, off the UI thread; shared by integration and the Task Manager.
pub fn remove_worktree(project: &Path, dir: &Path, branch: &str, card: i64) -> Result<(), String> {
    archive_worktree(project, dir, branch, card);
    let r = git_worktree(project, &["worktree", "remove", &dir.display().to_string()]).map(|_| ());
    if r.is_ok() {
        // Only once the worktree is really gone: a live card's marker is never dropped.
        let _ = std::fs::remove_file(cleaned_marker(dir));
    }
    tracing::info!(card, dir = %dir.display(), ok = r.is_ok(), "worktree removed");
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_errors_retry_up_to_the_cap_and_others_never() {
        let lock = "git worktree add: fatal: Unable to create '/r/.git/worktrees/card-1/index.lock': File exists.";
        assert!(should_retry(lock, 1, 3) && should_retry(lock, 2, 3));
        assert!(!should_retry(lock, 3, 3), "third attempt is the last");
        assert!(!should_retry("fatal: invalid reference: moe/card-1", 1, 3));
    }

    #[test]
    fn worktree_toml_parses_and_rejects_typos() {
        let s: WorktreeScripts = toml::from_str("setup = 'cp -cRp \"$MOE_PROJECT/target\" .'\narchive = 'true'\ntimeout = 5\nmax_heal_attempts = 4").unwrap();
        assert_eq!((s.setup.as_deref(), s.run, s.timeout, s.max_heal_attempts), (Some("cp -cRp \"$MOE_PROJECT/target\" ."), None, Some(5), Some(4)));
        assert_eq!(toml::from_str::<WorktreeScripts>("").unwrap(), WorktreeScripts::default());
        assert!(toml::from_str::<WorktreeScripts>("setpu = 'x'").is_err());
    }

    #[test]
    fn an_unknown_key_is_ignored_and_the_rest_of_the_file_is_kept() {
        let s = parse_worktree_scripts("gates = 'make'\nmin_free_gb = 6\nfuture_key = true\ngates_timeout = 2400").unwrap();
        assert_eq!((s.gates.as_deref(), s.min_free_gb, s.gates_timeout), (Some("make"), Some(6), Some(2400)));
        assert!(parse_worktree_scripts("timeout = 'soon'\nfuture_key = 1").is_err(), "a wrong type is still an error");
        assert!(parse_worktree_scripts("gates = ").is_err(), "broken TOML is still an error");
    }

    #[test]
    fn script_keys_match_the_struct() {
        // deny_unknown_fields makes the strict parse reject any key the struct lacks, so every listed key must pass it.
        for k in SCRIPT_KEYS {
            let v = match *k {
                "timeout" | "gates_timeout" | "max_heal_attempts" | "min_free_gb" | "integrate_batch" | "task_disk_gb" => "1",
                "gate_slot_wait_factor" => "1.5",
                "gate_disk_queue" | "sccache" | "gate_steps_on" | "gate_test_cache" | "fast_lane" | "prune_own_units" | "review_council" => "true",
                "gate_steps" | "integrate_gate_steps" => "[['a: b']]",
                _ => "'x'",
            };
            toml::from_str::<WorktreeScripts>(&format!("{k} = {v}")).unwrap_or_else(|e| panic!("{k}: {e}"));
        }
        assert_eq!(SCRIPT_KEYS.len(), 20, "a new field needs a SCRIPT_KEYS entry");
    }

    #[test]
    fn integrate_target_is_private_per_project_and_outside_worktrees() {
        let a = integrate_target_dir(Path::new("/x/proj"));
        assert_ne!(a, integrate_target_dir(Path::new("/y/proj")));
        assert!(!is_worker_worktree(&a), "clean_target must never see it");
        assert!(!a.starts_with("/x/proj"));
        assert!(!clean_integrate_target(Path::new("/nonexistent/never-built")));
    }

    #[test]
    fn clean_target_removes_only_a_worker_targets_and_marks_it() {
        let root = crate::settings::data_dir().join("worktrees").join(format!("moe-test-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mk = |d: &Path, cargo: bool| {
            std::fs::create_dir_all(d.join("target/debug")).unwrap();
            std::fs::write(d.join("target/debug/x"), "x").unwrap();
            if cargo {
                std::fs::write(d.join("Cargo.toml"), "").unwrap();
            }
        };
        let (w, no_cargo) = (root.join("card-1"), root.join("card-2"));
        mk(&w, true);
        mk(&no_cargo, false);
        assert_eq!(clean_target_with(&w, &|_| true), Cleaned::Live, "a live build keeps it");
        assert!(w.join("target/debug/x").exists());
        assert_eq!(clean_target_with(&w, &|_| false), Cleaned::Removed(1));
        assert!(!w.join("target").exists() && w.join("Cargo.toml").exists());
        assert!(!std::fs::read_dir(&root).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".trash-")), "no trash left");
        assert!(cleaned_marker(&w).exists(), "marker so setup warms it again");
        assert_eq!(clean_target_with(&w, &|_| false), Cleaned::Nothing, "nothing left to clean");
        assert!(!clean_target(&no_cargo) && no_cargo.join("target/debug/x").exists(), "no Cargo.toml: untouched");
        let _ = std::fs::remove_dir_all(&root);
        // outside the worktrees root (the project checkout, a temp dir): untouched
        let out = moe_tmp::TempPath::new("moe-clean-out", "");
        let _ = std::fs::remove_dir_all(&out);
        mk(&out, true);
        assert!(!clean_target(&out) && out.join("target/debug/x").exists());
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn sweep_removes_trash_and_stale_markers_only() {
        let root = moe_tmp::TempPath::new("moe-wt-sweep", "");
        let _ = std::fs::remove_dir_all(&root);
        let proj = root.join("proj-1");
        std::fs::create_dir_all(proj.join(".trash-card-1-5/debug")).unwrap();
        std::fs::write(proj.join(".trash-card-1-5/debug/x"), "xxxx").unwrap();
        std::fs::create_dir_all(proj.join("card-2/target")).unwrap();
        std::fs::create_dir_all(proj.join("card-2/.trash-inside")).unwrap();
        std::fs::write(proj.join(".cleaned-card-1"), "").unwrap(); // card-1 is gone: stale
        std::fs::write(proj.join(".cleaned-card-2"), "").unwrap(); // card-2 is live
        std::fs::write(proj.join(".cleaned-other"), "").unwrap();
        std::fs::create_dir_all(proj.join("keep/.trash-deep")).unwrap();
        let freed = sweep_worktree_leftovers(&root);
        assert!(freed >= 4);
        assert!(!proj.join(".trash-card-1-5").exists() && !proj.join(".cleaned-card-1").exists());
        assert!(proj.join(".cleaned-card-2").exists(), "a live card's marker stays");
        assert!(proj.join("card-2/target").exists() && proj.join("card-2/.trash-inside").exists(), "live card dirs untouched");
        assert!(proj.join(".cleaned-other").exists() && proj.join("keep/.trash-deep").exists(), "other names and depths refused");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn script_command_runs_in_the_worktree_with_moe_env() {
        let c = script_command("echo hi", Path::new("/p"), Path::new("/w"), "moe/card-3", 3);
        #[cfg(unix)]
        {
            assert_eq!(c.get_program(), "/bin/sh");
            assert_eq!(c.get_args().collect::<Vec<_>>(), ["-c", "echo hi"]);
        }
        #[cfg(windows)]
        {
            assert_eq!(c.get_program(), "cmd.exe");
            assert_eq!(c.get_args().collect::<Vec<_>>(), ["/D", "/S", "/C", "\"echo hi\""]);
        }
        assert_eq!(c.get_current_dir(), Some(Path::new("/w")));
        let env: std::collections::HashMap<_, _> = c.get_envs().map(|(k, v)| (k.to_string_lossy().into_owned(), v.unwrap().to_string_lossy().into_owned())).collect();
        assert_eq!((env["MOE_PROJECT"].as_str(), env["MOE_WORKTREE"].as_str(), env["MOE_BRANCH"].as_str(), env["MOE_CARD"].as_str()), ("/p", "/w", "moe/card-3", "3"));
        assert_eq!(Path::new(&env["MOE_WARM_TARGET"]), Path::new("/p/target"));
    }

    #[test]
    fn build_folders_lists_what_exists_of_each_project_once() {
        let d = moe_tmp::TempPath::dir("moe-build-folders");
        let (data, project) = (d.join("data"), d.join("proj"));
        let slug = project_slug(&project);
        let worktrees = data.join("worktrees").join(&slug);
        for p in [project.join("target"), data.join("integrate-targets").join(&slug), worktrees.join("card-7/target"), worktrees.join("card-8"), worktrees.join("other/target")] {
            std::fs::create_dir_all(p).unwrap();
        }
        let found = build_folders_in(&data, &[project.clone(), project.clone()]);
        assert_eq!(found.iter().map(|f| f.kind).collect::<Vec<_>>(), [BuildKind::Project, BuildKind::Integrate, BuildKind::Worktree(7)]);
    }

    #[test]
    fn a_new_worktree_is_warmed_from_the_integrate_target_once_there_is_one() {
        let d = moe_tmp::TempPath::dir("moe-warm-978");
        assert_eq!(warm_target(&d), d.join("target"));
        let integrate = integrate_target_dir(&d);
        std::fs::create_dir_all(integrate.join("debug")).unwrap();
        assert_eq!(warm_target(&d), d.join("target"), "finished programs alone are no warm start");
        std::fs::create_dir_all(integrate.join("debug/deps")).unwrap();
        assert_eq!(warm_target(&d), integrate);
        let _ = std::fs::remove_dir_all(integrate);
    }

    #[test]
    fn setup_and_archive_scripts_run_end_to_end_and_failures_are_reported() {
        let d = moe_tmp::TempPath::new("moe-wt", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        #[cfg(unix)]
        let ok_toml = "setup = 'echo \"$MOE_CARD $MOE_BRANCH\" > setup.marker'\narchive = 'touch archive.marker'";
        #[cfg(windows)]
        let ok_toml = "setup = 'echo %MOE_CARD% %MOE_BRANCH%> setup.marker & if \"ok\"==\"ok\" echo quoted> quoted.marker'\narchive = 'type nul > archive.marker'";
        std::fs::write(d.join(".moe/worktree.toml"), ok_toml).unwrap();
        assert_eq!(setup_worktree(Path::new("/nonexistent"), &d, "moe/card-7", 7, true), None);
        assert_eq!(std::fs::read_to_string(d.join("setup.marker")).unwrap().trim(), "7 moe/card-7");
        #[cfg(windows)]
        assert_eq!(std::fs::read_to_string(d.join("quoted.marker")).unwrap().trim(), "quoted");
        std::fs::remove_file(d.join("setup.marker")).unwrap();
        assert_eq!(setup_worktree(Path::new("/nonexistent"), &d, "moe/card-7", 7, false), None);
        assert!(!d.join("setup.marker").exists(), "a reused worktree does not run setup again");
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        assert_eq!(setup_worktree(Path::new("/nonexistent"), &d, "moe/card-7", 7, false), None);
        assert!(!d.join("setup.marker").exists(), "no target/ alone is not enough: the script may not be idempotent");
        std::fs::write(cleaned_marker(&d), "").unwrap();
        assert_eq!(setup_worktree(Path::new("/nonexistent"), &d, "moe/card-7", 7, false), None);
        assert!(d.join("setup.marker").exists(), "a worktree whose target clean_target removed is warmed again");
        assert!(!cleaned_marker(&d).exists(), "once");
        std::fs::remove_file(d.join("setup.marker")).unwrap();
        std::fs::remove_file(d.join("Cargo.toml")).unwrap();
        archive_worktree(Path::new("/nonexistent"), &d, "moe/card-7", 7);
        assert!(d.join("archive.marker").exists());
        #[cfg(unix)]
        let fail_toml = "setup = 'echo boom >&2; exit 3'";
        #[cfg(windows)]
        let fail_toml = "setup = 'echo boom 1>&2 & exit /b 3'";
        std::fs::write(d.join(".moe/worktree.toml"), fail_toml).unwrap();
        assert!(setup_worktree(Path::new("/x"), &d, "b", 1, true).unwrap().contains("boom"));
        #[cfg(unix)]
        let slow_toml = "setup = 'sleep 5'\ntimeout = 1";
        #[cfg(windows)]
        let slow_toml = "setup = 'ping -n 6 127.0.0.1 >NUL'\ntimeout = 1";
        std::fs::write(d.join(".moe/worktree.toml"), slow_toml).unwrap();
        let t = std::time::Instant::now();
        assert!(setup_worktree(Path::new("/x"), &d, "b", 1, true).unwrap().contains("timed out"));
        assert!(t.elapsed().as_secs() < 3, "the grandchild sleep must die with the script");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn remove_worktree_deletes_a_clean_checkout_and_refuses_a_dirty_one() {
        let root = moe_tmp::TempPath::new("moe-rm", "");
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let sh = |args: &[&str]| git(&repo, &[&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"], args].concat()).unwrap();
        sh(&["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("f"), "x").unwrap();
        sh(&["add", "."]);
        sh(&["commit", "-qm", "init"]);
        let (clean, dirty) = (root.join("clean"), root.join("dirty"));
        for (dir, br) in [(&clean, "moe/card-1"), (&dirty, "moe/card-2")] {
            sh(&["worktree", "add", "-q", "-b", br, &dir.display().to_string()]);
        }
        std::fs::write(dirty.join("f"), "edited").unwrap();

        assert!(remove_worktree(&repo, &clean, "moe/card-1", 1).is_ok());
        assert!(!clean.exists());
        assert!(!sh(&["worktree", "list"]).contains("clean"));

        assert!(remove_worktree(&repo, &dirty, "moe/card-2", 2).is_err());
        assert_eq!(std::fs::read_to_string(dirty.join("f")).unwrap(), "edited");
        assert!(sh(&["worktree", "list"]).contains("dirty"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A repo on `main` with card 5's worktree cut from it; returns (root, repo, worktree, git runner).
    fn synced_repo(tag: &str) -> (moe_tmp::TempPath, PathBuf, PathBuf) {
        let root = moe_tmp::TempPath::new(tag, "");
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let sh = |d: &Path, args: &[&str]| git(d, &[&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"], args].concat()).unwrap();
        sh(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("f"), "x").unwrap();
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-qm", "init"]);
        let wt = root.join("wt");
        sh(&repo, &["worktree", "add", "-q", "-b", "moe/card-5", &wt.display().to_string()]);
        (root, repo, wt)
    }

    fn commit(d: &Path, file: &str) {
        std::fs::write(d.join(file), file).unwrap();
        git(d, &["add", "."]).unwrap();
        git(d, &["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-qm", file]).unwrap();
    }

    #[test]
    fn a_branch_without_own_commits_moves_to_the_new_base() {
        let (root, repo, wt) = synced_repo("moe-sync-a");
        commit(&repo, "g");
        commit(&repo, "h");
        let new = git(&repo, &["rev-parse", "main"]).unwrap();
        let old = git(&wt, &["rev-parse", "HEAD"]).unwrap();
        let s = sync_with_base_using(&wt, "moe/card-5", "main", 5, &|_| false);
        assert_eq!(git(&wt, &["rev-parse", "HEAD"]).unwrap(), new);
        assert_eq!(git(&repo, &["rev-parse", "moe/card-5"]).unwrap(), new);
        assert!(wt.join("h").exists());
        let note = s.note.unwrap();
        assert!(note.contains(&old[..9]) && note.contains(&new[..9]), "{note}");
        assert!(s.brief_line.is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_branch_with_own_commits_stays_and_the_brief_says_how_far_the_base_went() {
        let (root, repo, wt) = synced_repo("moe-sync-b");
        commit(&wt, "mine");
        commit(&repo, "g");
        commit(&repo, "h");
        let head = git(&wt, &["rev-parse", "HEAD"]).unwrap();
        let s = sync_with_base_using(&wt, "moe/card-5", "main", 5, &|_| false);
        assert_eq!(git(&wt, &["rev-parse", "HEAD"]).unwrap(), head);
        assert!(s.note.is_none());
        let line = s.brief_line.unwrap();
        assert!(line.contains("moved 2 commit(s)") && line.contains("1 commit(s) of its own"), "{line}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_dirty_or_busy_worktree_is_not_touched() {
        let (root, repo, wt) = synced_repo("moe-sync-c");
        commit(&repo, "g");
        let old = git(&wt, &["rev-parse", "HEAD"]).unwrap();
        std::fs::write(wt.join("f"), "edited").unwrap();
        let s = sync_with_base_using(&wt, "moe/card-5", "main", 5, &|_| false);
        assert!(s.note.unwrap().contains("uncommitted"));
        assert_eq!((git(&wt, &["rev-parse", "HEAD"]).unwrap(), std::fs::read_to_string(wt.join("f")).unwrap()), (old.clone(), "edited".into()));
        std::fs::write(wt.join("f"), "x").unwrap();
        std::fs::write(wt.join("untracked"), "u").unwrap();
        assert!(sync_with_base_using(&wt, "moe/card-5", "main", 5, &|_| false).note.unwrap().contains("uncommitted"));
        std::fs::remove_file(wt.join("untracked")).unwrap();
        assert!(sync_with_base_using(&wt, "moe/card-5", "main", 5, &|_| true).note.unwrap().contains("build is running"));
        assert_eq!(git(&wt, &["rev-parse", "HEAD"]).unwrap(), old);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn worktrees_live_outside_the_repo_per_card() {
        let a = worktree_dir(Path::new("/x/moe"), 3);
        assert!(a.ends_with("card-3"));
        assert!(!a.starts_with("/x/moe"));
        assert_ne!(a, worktree_dir(Path::new("/y/moe"), 3));
    }

    #[test]
    fn only_folders_in_the_worktrees_root_are_worker_worktrees() {
        assert!(is_worker_worktree(&worktree_dir(Path::new("/x/moe"), 2)));
        assert!(is_worker_worktree(&worktree_dir(Path::new("/x/moe"), 2).join("crates")));
        assert!(!is_worker_worktree(Path::new("/Users/me/git/moe")));
        // The user's own git worktree, and a look-alike name next to the root.
        assert!(!is_worker_worktree(Path::new("/Users/me/git/moe-wt/card-2")));
        assert!(!is_worker_worktree(&crate::settings::data_dir().join("worktrees-old/card-2")));
    }

    #[test]
    fn link_sibling_deps_symlinks_referenced_siblings() {
        let root = moe_tmp::TempPath::new("moe-sib", "");
        let _ = std::fs::remove_dir_all(&root);
        let proj = root.join("repos/app.web");
        let sib1 = root.join("repos/lib.core");
        let sib2 = root.join("repos/shared-ui");
        let wt = root.join("worktrees/app.web-1234/card-18");
        std::fs::create_dir_all(proj.join("crates/cli")).unwrap();
        std::fs::create_dir_all(&sib1).unwrap();
        std::fs::create_dir_all(&sib2).unwrap();
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::write(proj.join("Cargo.toml"), "[dependencies]\nlib-core = { path = \"../lib.core\" }\n").unwrap();
        std::fs::write(proj.join("crates/cli/Cargo.toml"), "[dependencies]\nshared = { path = \"../../../shared-ui/pkg\" }\n").unwrap();

        link_sibling_deps(&proj, &wt);

        assert_eq!(std::fs::canonicalize(wt.parent().unwrap().join("lib.core")).unwrap(), std::fs::canonicalize(&sib1).unwrap());
        assert_eq!(std::fs::canonicalize(wt.parent().unwrap().join("shared-ui")).unwrap(), std::fs::canonicalize(&sib2).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn worktree_setup_script_takes_nothing_of_another_project() {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/worktree-setup.test.sh");
        let out = std::process::Command::new("sh").arg(script).env("CARGO", env!("CARGO")).output().expect("sh runs");
        assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn a_configured_build_dir_with_a_build_is_the_warm_source() {
        let d = moe_tmp::TempPath::dir("moe-warm-build-dir");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join(".cargo")).unwrap();
        std::fs::write(d.join("Cargo.toml"), "[package]\nname = \"warm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n").unwrap();
        std::fs::write(d.join("src/lib.rs"), "").unwrap();
        std::fs::write(d.join(".cargo/config.toml"), "[build]\nbuild-dir = \"{workspace-root}/shared\"\n").unwrap();
        std::fs::create_dir_all(d.join("shared/debug/build/someone-else")).unwrap();
        assert_eq!(warm_target(&d), d.join("target"), "a build-dir holding only other projects is not used");
        std::fs::create_dir_all(d.join("shared/debug/build/warm")).unwrap();
        assert_eq!(warm_target(&d).canonicalize().unwrap(), d.join("shared").canonicalize().unwrap());
        let integrate = integrate_target_dir(&d);
        std::fs::create_dir_all(integrate.join("debug/build")).unwrap();
        assert_eq!(warm_target(&d), integrate, "the integrate's own target goes before the build-dir");
        let _ = std::fs::remove_dir_all(integrate);
    }
}
