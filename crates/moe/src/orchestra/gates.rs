use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::{run_process, worktree_scripts};

/// The project's own checks, guessed from what it is built with.
#[cfg(test)]
pub fn gates_cmd(dir: &Path) -> Option<String> {
    gates_cmd_from(dir, dir)
}

/// The gates command: the `gates` key of `root`'s `.moe/worktree.toml` (the base branch's file, which a worker cannot
/// edit to weaken its own gate), else the guess from what `dir` is built with.
pub fn gates_cmd_from(root: &Path, dir: &Path) -> Option<String> {
    if let Some(g) = worktree_scripts(root).and_then(|s| s.gates) {
        return Some(g);
    }
    detect_gates(dir)
}

fn detect_gates(dir: &Path) -> Option<String> {
    if dir.join("Cargo.toml").exists() {
        return Some("cargo build --workspace --quiet && cargo test --workspace --quiet".into());
    }
    if let Ok(pkg) = std::fs::read_to_string(dir.join("package.json"))
        && serde_json::from_str::<Value>(&pkg).is_ok_and(|v| v["scripts"]["test"].is_string())
    {
        let pm = if dir.join("bun.lockb").exists() || dir.join("bun.lock").exists() { "bun" } else if dir.join("pnpm-lock.yaml").exists() { "pnpm" } else { "npm" };
        return Some(format!("{pm} test"));
    }
    if dir.join("go.mod").exists() {
        return Some("go build ./... && go test ./...".into());
    }
    if dir.join("mix.exs").exists() {
        return Some("mix test".into());
    }
    None
}

/// Worktrees of one workspace must not share a target dir: cargo gives same-named path
/// crates the same artifact hash, so checkouts overwrite each other's builds. Each keeps
/// its own target and shares compiled crates through sccache when it is installed.
pub(super) fn sccache() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        ["/opt/homebrew/bin/sccache", "/usr/local/bin/sccache"]
            .iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
            .or_else(|| moe_acp::which("sccache"))
    }
    #[cfg(windows)]
    {
        moe_acp::which("sccache")
    }
}

/// Default maximum consecutive auto-heal attempts when gates fail.
pub const DEFAULT_MAX_HEAL_ATTEMPTS: u32 = 3;

/// Maximum consecutive auto-heal attempts allowed for `dir`, a project root (`.moe/worktree.toml`, clamped `0..=10`).
pub fn max_heal_attempts(dir: &Path) -> u32 {
    worktree_scripts(dir).and_then(|s| s.max_heal_attempts).unwrap_or(DEFAULT_MAX_HEAL_ATTEMPTS).min(10)
}

fn is_signal_line(line: &str) -> bool {
    let l = line.trim();
    if l.is_empty() {
        return false;
    }
    let low = l.to_ascii_lowercase();
    l.starts_with("error[")
        || l.starts_with("error:")
        || l.contains("panicked at")
        || l.contains("assertion ")
        || l.contains("--- FAIL:")
        || l.starts_with("FAIL ")
        || l.starts_with("FAILED ")
        || l.contains(": error TS")
        || low.starts_with("typeerror:")
        || low.starts_with("syntaxerror:")
        || low.starts_with("referenceerror:")
        || low.starts_with("assertionerror")
        || low.starts_with("fatal:")
        || low.starts_with("caused by:")
        || low.contains("test failed")
        || low.starts_with("traceback (most recent call last)")
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let keep: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{keep}…")
}

/// Strips ANSI escapes and extracts concise high-signal failure blocks from gate output,
/// falling back to the trailing 40 non-empty lines when no known failure markers appear.
pub fn extract_gate_failure(raw: &str, max_chars: usize) -> String {
    let clean = crate::ansi::strip_ansi(raw).replace('\r', "");
    let lines: Vec<&str> = clean.lines().collect();
    if lines.is_empty() {
        return String::new();
    }
    let mut ranges: Vec<(usize, usize)> = vec![];
    for (i, line) in lines.iter().enumerate() {
        if is_signal_line(line) {
            let start = i.saturating_sub(1);
            let end = (i + 3).min(lines.len() - 1);
            if let Some(last) = ranges.last_mut()
                && start <= last.1 + 1
            {
                last.1 = last.1.max(end);
            } else {
                ranges.push((start, end));
            }
        }
    }
    let body = if ranges.is_empty() {
        lines
            .iter()
            .copied()
            .filter(|l| !l.trim().is_empty())
            .rev()
            .take(40)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        let mut blocks: Vec<String> = vec![];
        for (start, end) in ranges {
            let block = lines[start..=end].join("\n").trim().to_string();
            if !block.is_empty() && blocks.last().is_none_or(|prev| prev != &block) {
                blocks.push(block);
            }
        }
        blocks.join("\n...\n")
    };
    truncate_chars(&body, max_chars)
}

/// Timeout for the gates command (from `gates_timeout` in `.moe/worktree.toml`, default 20 min).
pub fn gates_timeout(dir: &Path) -> Duration {
    Duration::from_secs(worktree_scripts(dir).and_then(|s| s.gates_timeout).unwrap_or(20 * 60))
}

/// The gate command and timeout as the base branch declares them, read once from the project checkout. An integrate
/// takes it before the merge so the merged `.moe/worktree.toml` cannot weaken the gate that checks the merge.
#[derive(Clone, Debug)]
pub struct GateConfig {
    pub cmd: Option<String>,
    pub timeout: Duration,
}

impl GateConfig {
    /// `root` is the project checkout; `dir` is where the gates will run (the guess uses its manifests).
    pub fn read(root: &Path, dir: &Path) -> Self {
        Self { cmd: gates_cmd_from(root, dir), timeout: gates_timeout(root) }
    }
}

/// How many gate runs (cargo builds) may run at once. Others wait their turn in validating.
pub const MAX_CONCURRENT_GATES: usize = 2;

/// FIFO admission to a fixed number of gate slots. Pure bookkeeping (no I/O), so it is tested alone.
#[derive(Debug)]
pub struct GateQueue {
    cap: usize,
    running: usize,
    next_ticket: u64,
    serving: u64,
}

impl GateQueue {
    pub const fn new(cap: usize) -> Self {
        Self { cap: if cap == 0 { 1 } else { cap }, running: 0, next_ticket: 0, serving: 0 }
    }

    /// Joins the line; the ticket is that of the caller.
    pub fn enqueue(&mut self) -> u64 {
        self.next_ticket += 1;
        self.next_ticket
    }

    /// Whether a new arrival would have to wait right now.
    pub fn would_wait(&self) -> bool {
        self.running >= self.cap || self.serving < self.next_ticket
    }

    /// Takes a slot if it is this ticket's turn and one is free.
    pub fn try_start(&mut self, ticket: u64) -> bool {
        if ticket == self.serving + 1 && self.running < self.cap {
            self.serving = ticket;
            self.running += 1;
            true
        } else {
            false
        }
    }

    pub fn finish(&mut self) {
        self.running = self.running.saturating_sub(1);
    }

    pub fn running(&self) -> usize {
        self.running
    }

    pub fn waiting(&self) -> usize {
        (self.next_ticket - self.serving) as usize
    }
}

static GATE_QUEUE: (std::sync::Mutex<GateQueue>, std::sync::Condvar) = (std::sync::Mutex::new(GateQueue::new(MAX_CONCURRENT_GATES)), std::sync::Condvar::new());

fn gate_queue() -> std::sync::MutexGuard<'static, GateQueue> {
    GATE_QUEUE.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A held gate slot; released on drop (also on panic).
struct GateSlot;

impl Drop for GateSlot {
    fn drop(&mut self) {
        gate_queue().finish();
        GATE_QUEUE.1.notify_all();
    }
}

/// Blocks (on the calling dedicated thread) until it is this caller's turn. `on_wait` runs once, before blocking,
/// when no slot is free.
fn acquire_gate_slot(on_wait: impl FnOnce()) -> GateSlot {
    let mut q = gate_queue();
    let waits = q.would_wait();
    let ticket = q.enqueue();
    if waits {
        let (running, waiting) = (q.running(), q.waiting());
        drop(q);
        tracing::info!(running, waiting, "gates waiting for a gate slot");
        // A panicking notice must not leave this ticket unserved (every later gate would block forever).
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(on_wait));
        q = gate_queue();
    }
    while !q.try_start(ticket) {
        q = GATE_QUEUE.1.wait(q).unwrap_or_else(std::sync::PoisonError::into_inner);
    }
    GateSlot
}

/// Gate runs (and integrates) holding a gate slot right now. They are heavy cargo processes, so a worker
/// spawn counts them as busy next to the WIP cards. The slots are machine-wide, so this is too.
pub fn gates_running() -> usize {
    gate_queue().running()
}

/// The note a queued card shows while it waits for a gate slot.
pub fn waiting_for_slot_note() -> String {
    format!("waiting for a gate slot (other gates are running; at most {MAX_CONCURRENT_GATES} at once)")
}

/// Runs `job` on a dedicated std thread, never on the shared background executor (a gate can run for 20
/// minutes). At most `MAX_CONCURRENT_GATES` jobs run at once, FIFO; `on_wait` is called once if this one has to
/// queue. The gate timeout only starts when the gate process starts, so queue time is not counted.
pub fn run_in_gate_slot<T: Send + 'static>(on_wait: impl FnOnce() + Send + 'static, job: impl FnOnce() -> T + Send + 'static) -> futures::channel::oneshot::Receiver<T> {
    let (tx, rx) = futures::channel::oneshot::channel();
    let spawned = std::thread::Builder::new().name("moe-gates".into()).spawn(move || {
        let _slot = acquire_gate_slot(on_wait);
        let _ = tx.send(job());
    });
    if let Err(e) = spawned {
        tracing::error!(error = %e, "could not start the gates thread");
    }
    rx
}

/// Runs the gates (blocking; call off the UI thread, and through `run_in_gate_slot` to respect the cap).
/// (passed, last lines of output)
/// The command and timeout come from the project root `root`; the run happens in `dir` (the card's worktree).
pub fn run_gates(root: &Path, dir: &Path) -> (bool, String) {
    run_gates_within(dir, &GateConfig::read(root, dir))
}

/// Lightweight Cargo env for disposable worker worktrees and gates: disables incremental
/// caches (saves GBs per worktree and allows sccache hits), drops debuginfo (ADR 0036),
/// and caps sccache size when not overridden by the user.
pub(super) fn cargo_worker_env(dir: &Path) -> Vec<(&'static str, String)> {
    if !dir.join("Cargo.toml").exists() {
        return vec![];
    }
    let mut env = vec![
        ("CARGO_INCREMENTAL", "0".into()),
        ("CARGO_PROFILE_DEV_DEBUG", "0".into()),
    ];
    if let Some(s) = sccache() {
        env.push(("RUSTC_WRAPPER", s.display().to_string()));
        if std::env::var_os("SCCACHE_CACHE_SIZE").is_none() {
            env.push(("SCCACHE_CACHE_SIZE", "4G".into()));
        }
    }
    env
}

/// Start of the note a gate run leaves when the disk filled up: not a code failure (ADR 0036).
pub const NO_SPACE: &str = "sem espaço em disco";

/// Gate output that stopped for a full disk: not the code's fault (no heal round, no attempt counted).
pub fn is_no_space(out: &str) -> bool {
    out.starts_with(NO_SPACE)
}

fn ran_out_of_space(output: &str) -> bool {
    output.contains("No space left on device") || output.contains("os error 28")
}

/// The gates of an integrate: run in the project checkout, but with a Moe-private `CARGO_TARGET_DIR` so they never
/// block on (or block) bundle.sh and the user's own cargo sharing `target/` (ADR 0041).
/// `config` was read before the merge (see `GateConfig`).
pub fn run_integrate_gates(project: &Path, config: &GateConfig) -> (bool, String) {
    run_gates_with(project, config, integrate_env(project))
}

/// Worker env plus `CARGO_TARGET_DIR` pointing at the project's private integrate target. Cargo projects only.
pub(super) fn integrate_env(project: &Path) -> Vec<(&'static str, String)> {
    let mut env = cargo_worker_env(project);
    if project.join("Cargo.toml").exists() {
        let target = super::integrate_target_dir(project);
        warm_integrate_target(&project.join("target"), &target);
        let _ = std::fs::create_dir_all(&target);
        env.push(("CARGO_TARGET_DIR", target.display().to_string()));
    }
    env
}

/// A new integrate target starts as a copy-on-write clone of the checkout's own `target/` (same sources, same
/// paths, so every fingerprint holds): a cold build of the workspace under load ran past the 20-minute gate timeout.
fn warm_integrate_target(from: &Path, to: &Path) {
    if to.exists() || !from.is_dir() || !cfg!(target_os = "macos") {
        return;
    }
    if let Some(parent) = to.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let started = std::time::Instant::now();
    match std::process::Command::new("/bin/cp").arg("-c").arg("-R").arg(from).arg(to).status() {
        Ok(s) if s.success() => tracing::info!(to = %to.display(), secs = started.elapsed().as_secs(), "integrate target cloned from the checkout's target/"),
        r => {
            tracing::warn!(to = %to.display(), ?r, "could not clone the integrate target; it builds cold");
            let _ = std::fs::remove_dir_all(to);
        }
    }
}

/// How the gates shell ended (a plain exit code where signals do not exist).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GateExit {
    Code(i32),
    Signal(i32),
    Unknown,
}

impl GateExit {
    fn of(s: std::process::ExitStatus) -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            if let Some(sig) = s.signal() {
                return Self::Signal(sig);
            }
        }
        s.code().map_or(Self::Unknown, Self::Code)
    }
}

impl std::fmt::Display for GateExit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(c) => write!(f, "exit code {c}"),
            Self::Signal(s) => write!(f, "killed by signal {s}{}", signal_name(*s).map_or_else(String::new, |n| format!(" ({n})"))),
            Self::Unknown => write!(f, "unknown exit status"),
        }
    }
}

fn signal_name(sig: i32) -> Option<&'static str> {
    Some(match sig {
        1 => "SIGHUP",
        2 => "SIGINT",
        6 => "SIGABRT",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        15 => "SIGTERM",
        _ => return None,
    })
}

/// Summary of a failed gate run. The extracted failure comes first (existing format), then the raw status line.
/// With no output, says so and hints at the likely cause; `resources` (free RAM GB, load) is only called then.
fn failure_summary(out: &str, exit: GateExit, resources: impl FnOnce() -> (f64, f64)) -> String {
    if crate::ansi::strip_ansi(out).trim().is_empty() {
        let (free, load) = resources();
        let hint = match exit {
            GateExit::Signal(_) => "likely killed (memory/OOM?)",
            _ => "it may have exited before printing anything (killed?)",
        };
        return format!("gates failed with no output: {exit}; {hint} — free RAM {free:.1} GB, load {load:.1}");
    }
    format!("{}\n[gates status: {exit}]", extract_gate_failure(out, 4_000))
}

fn run_gates_within(dir: &Path, config: &GateConfig) -> (bool, String) {
    run_gates_with(dir, config, cargo_worker_env(dir))
}

fn run_gates_with(dir: &Path, config: &GateConfig, env: Vec<(&'static str, String)>) -> (bool, String) {
    let timeout = config.timeout;
    let Some(cmd) = config.cmd.clone() else { return (true, "no gates detected for this project (no Cargo.toml / package.json test / go.mod / mix.exs)".into()) };
    tracing::info!(dir = %dir.display(), %cmd, "gates running");
    let started = std::time::Instant::now();
    let mut command = crate::platform::shell_command(&format!("({cmd}) 2>&1"), true);
    command.current_dir(dir).env("PATH", moe_acp::search_path());
    for (k, v) in env {
        command.env(k, v);
    }
    // `({cmd}) 2>&1` groups the chain: unparenthesised, `2>&1` binds to the last command only, so an earlier
    // step's stderr (cargo's compile errors) used to land in `err` and be dropped. Anything still on stderr is
    // appended to the output as a safety net.
    let r = run_process(command, "gates", timeout).map(|(s, out, err)| {
        let out = if err.trim().is_empty() { out } else if out.is_empty() { err } else { format!("{out}\n{err}") };
        (s, out, String::new())
    });
    let tail = |text: &str| text.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
    let ok = r.as_ref().is_ok_and(|(s, ..)| s.success());
    let exit = r.as_ref().ok().map(|(s, ..)| GateExit::of(*s));
    tracing::info!(dir = %dir.display(), ok, secs = started.elapsed().as_secs(), status = %exit.map_or_else(|| "none (timeout or did not start)".to_string(), |e| e.to_string()), "gates finished");
    // Gate output goes to moe.log so a failure is visible there (the card note only keeps a summary).
    if let Ok((_, out, _)) = &r {
        let out = tail(out);
        if ok { tracing::info!(dir = %dir.display(), %out, "gate output") } else { tracing::warn!(dir = %dir.display(), %out, "gate output (failed)") }
    }
    match r {
        Ok((_, out, _)) if !ok && ran_out_of_space(&out) => {
            let free = super::autopilot::free_bytes(dir).map_or_else(|| "?".into(), |f| format!("{:.1}", f as f64 / (1u64 << 30) as f64));
            (false, format!("{NO_SPACE}: {free} GB livres (gates: {cmd})"))
        }
        Ok((_, out, _)) if ok => (true, format!("$ {cmd}\n{}", tail(&out))),
        Ok((_, out, _)) => {
            // Failure path only: sysinfo is sampled here so successful runs pay nothing.
            let exit = exit.unwrap_or(GateExit::Unknown);
            let summary = failure_summary(&out, exit, || {
                let mut sys = sysinfo::System::new();
                sys.refresh_memory();
                (sys.available_memory() as f64 / (1u64 << 30) as f64, sysinfo::System::load_average().one)
            });
            (false, format!("$ {cmd}\n{summary}"))
        }
        Err(e) => (false, format!("gates timed out or failed to run: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_first_step_reports_its_stderr() {
        let dir = std::env::temp_dir();
        let config = GateConfig { cmd: Some("sh -c 'echo boom >&2; exit 1' && true".into()), timeout: Duration::from_secs(30) };
        let (ok, summary) = run_gates_with(&dir, &config, vec![]);
        assert!(!ok);
        assert!(summary.contains("boom"), "{summary}");
        assert!(!summary.contains("no output"), "{summary}");
    }

    #[test]
    fn empty_output_failure_names_the_status() {
        let sig = failure_summary("  \n", GateExit::Signal(9), || (1.5, 7.0));
        assert_eq!(sig, "gates failed with no output: killed by signal 9 (SIGKILL); likely killed (memory/OOM?) — free RAM 1.5 GB, load 7.0");
        let code = failure_summary("", GateExit::Code(101), || (2.0, 0.5));
        assert!(code.starts_with("gates failed with no output: exit code 101;"), "{code}");
        assert!(code.contains("free RAM 2.0 GB, load 0.5"), "{code}");
    }

    #[test]
    fn output_failure_keeps_the_extract_and_appends_status() {
        let s = failure_summary("error[E0308]: mismatched types\n", GateExit::Code(101), || unreachable!("no sysinfo when there is output"));
        assert!(s.starts_with("error[E0308]"), "{s}");
        assert!(s.ends_with("[gates status: exit code 101]"), "{s}");
    }

    #[cfg(unix)]
    #[test]
    fn exit_status_maps_signal_and_code() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(GateExit::of(std::process::ExitStatus::from_raw(9)), GateExit::Signal(9));
        assert_eq!(GateExit::of(std::process::ExitStatus::from_raw(101 << 8)), GateExit::Code(101));
    }

    #[test]
    fn queue_admits_in_order_up_to_the_cap() {
        let mut q = GateQueue::new(2);
        assert!(!q.would_wait());
        let (a, b, c, d) = (q.enqueue(), q.enqueue(), q.enqueue(), q.enqueue());
        assert!(q.try_start(a) && q.try_start(b));
        assert!(!q.try_start(c), "cap reached");
        assert!(q.would_wait());
        assert_eq!((q.running(), q.waiting()), (2, 2));
        q.finish();
        assert!(!q.try_start(d), "d must not jump ahead of c");
        assert!(q.try_start(c));
        assert!(!q.try_start(d));
        q.finish();
        assert!(q.try_start(d));
        q.finish();
        q.finish();
        assert_eq!((q.running(), q.waiting()), (0, 0));
        assert!(!q.would_wait());
    }

    #[test]
    fn queue_cap_zero_still_runs_one() {
        let mut q = GateQueue::new(0);
        let (a, b) = (q.enqueue(), q.enqueue());
        assert!(q.try_start(a) && !q.try_start(b));
    }

    #[test]
    fn three_gates_run_two_at_a_time_off_the_executor() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        use std::sync::Arc;
        let (now, peak, waited) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let rxs: Vec<_> = (0..3)
            .map(|_| {
                let (now, peak, waited) = (now.clone(), peak.clone(), waited.clone());
                let w = waited.clone();
                run_in_gate_slot(
                    move || {
                        w.fetch_add(1, SeqCst);
                    },
                    move || {
                        let n = now.fetch_add(1, SeqCst) + 1;
                        peak.fetch_max(n, SeqCst);
                        std::thread::sleep(Duration::from_millis(300));
                        now.fetch_sub(1, SeqCst);
                    },
                )
            })
            .collect();
        for rx in rxs {
            futures::executor::block_on(rx).unwrap();
        }
        assert_eq!(peak.load(SeqCst), MAX_CONCURRENT_GATES, "never more than the cap, and it did overlap");
        assert!(waited.load(SeqCst) >= 1, "the third one was told it queued");
    }

    #[test]
    fn gates_follow_the_build_tool() {
        let d = std::env::temp_dir().join(format!("moe-gates-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(gates_cmd(&d), None);
        std::fs::write(d.join("package.json"), r#"{"scripts":{"test":"vitest"}}"#).unwrap();
        assert_eq!(gates_cmd(&d).as_deref(), Some("npm test"));
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        assert!(gates_cmd(&d).unwrap().starts_with("cargo build"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn project_gates_override_the_guess() {
        let d = std::env::temp_dir().join(format!("moe-gates-override-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        assert!(gates_cmd(&d).unwrap().starts_with("cargo build"), "the guess without a gates key");
        std::fs::write(d.join(".moe/worktree.toml"), "gates = 'make check'").unwrap();
        assert_eq!(gates_cmd(&d).as_deref(), Some("make check"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn gates_timeout_kills_the_whole_process_group() {
        let d = std::env::temp_dir().join(format!("moe-gates-timeout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        // A grandchild keeps the pipe open, like cargo does when only the shell is killed.
        #[cfg(unix)]
        let cfg = "gates = 'sleep 30 & sleep 30'";
        #[cfg(windows)]
        let cfg = "gates = 'start /B ping.exe -n 30 127.0.0.1 & ping.exe -n 30 127.0.0.1'";
        std::fs::write(d.join(".moe/worktree.toml"), cfg).unwrap();
        let t = std::time::Instant::now();
        let (ok, out) = run_gates_within(&d, &GateConfig { cmd: gates_cmd(&d), timeout: Duration::from_secs(1) });
        assert!(!ok && out.contains("timed out"), "{out}");
        assert!(t.elapsed() < Duration::from_secs(10), "the join must not wait for the grandchild");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn gates_timeout_is_independent_of_script_timeout() {
        let d = std::env::temp_dir().join(format!("moe-gates-to-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join(".moe/worktree.toml"), "timeout = 5\n").unwrap();
        assert_eq!(gates_timeout(&d), Duration::from_secs(20 * 60), "script timeout must not shrink gates");
        std::fs::write(d.join(".moe/worktree.toml"), "timeout = 5\ngates_timeout = 90\n").unwrap();
        assert_eq!(gates_timeout(&d), Duration::from_secs(90));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn integrate_target_is_cloned_once_from_the_checkout_target() {
        let d = std::env::temp_dir().join(format!("moe-warm-int-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("target/debug")).unwrap();
        std::fs::write(d.join("target/debug/built"), "x").unwrap();
        let to = d.join("int/target");
        warm_integrate_target(&d.join("target"), &to);
        assert!(to.join("debug/built").is_file(), "cloned");
        std::fs::write(d.join("target/debug/later"), "y").unwrap();
        warm_integrate_target(&d.join("target"), &to);
        assert!(!to.join("debug/later").exists(), "an existing integrate target is left alone");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cargo_worker_env_applies_only_to_cargo_dirs() {
        let d = std::env::temp_dir().join(format!("moe-cargo-env-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(cargo_worker_env(&d), vec![]);
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        let env = cargo_worker_env(&d);
        assert!(env.iter().any(|(k, v)| *k == "CARGO_INCREMENTAL" && v == "0"));
        assert!(env.iter().any(|(k, v)| *k == "CARGO_PROFILE_DEV_DEBUG" && v == "0"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn integrate_gates_get_a_private_target_dir_only_for_cargo_projects() {
        let d = std::env::temp_dir().join(format!("moe-integrate-env-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(integrate_env(&d).iter().all(|(k, _)| *k != "CARGO_TARGET_DIR"));
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        let env = integrate_env(&d);
        let target = env.iter().find(|(k, _)| *k == "CARGO_TARGET_DIR").map(|(_, v)| PathBuf::from(v)).unwrap();
        assert_eq!(target, crate::orchestra::integrate_target_dir(&d));
        assert!(!target.starts_with(&d), "never inside the checkout: bundle.sh and user cargo keep target/");
        assert!(env.iter().any(|(k, v)| *k == "CARGO_PROFILE_DEV_DEBUG" && v == "0"), "debug=0 as in ADR 0036");
        assert!(cargo_worker_env(&d).iter().all(|(k, _)| *k != "CARGO_TARGET_DIR"), "worker/validating gates keep their own target/");
        let _ = std::fs::remove_dir_all(&target);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_full_disk_is_told_apart_from_a_code_failure() {
        assert!(ran_out_of_space("error: failed to write: No space left on device (os error 28)"));
        assert!(!ran_out_of_space("error[E0308]: mismatched types"));
        let d = std::env::temp_dir().join(format!("moe-gates-enospc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join(".moe/worktree.toml"), "gates = 'echo No space left on device; exit 1'").unwrap();
        let (ok, out) = run_gates_within(&d, &GateConfig { cmd: gates_cmd(&d), timeout: Duration::from_secs(10) });
        assert!(!ok && out.starts_with(NO_SPACE) && out.contains("GB livres"), "{out}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn extract_gate_failure_filters_ansi_and_cargo_noise() {
        let raw = "\x1b[32m   Compiling\x1b[0m foo v0.1.0\r\n   Compiling bar v0.1.0\r\n   Compiling baz v0.1.0\r\n\x1b[1;31merror[E0308]\x1b[0m: mismatched types\r\n  --> src/lib.rs:12:5\r\n   |\r\n12 |     42\r\n";
        let out = extract_gate_failure(raw, 2_000);
        assert!(!out.contains('\x1b'));
        assert!(!out.contains("Compiling foo"));
        assert!(out.contains("error[E0308]: mismatched types"), "{out}");
        assert!(out.contains("src/lib.rs:12:5"), "{out}");
    }

    #[test]
    fn extract_gate_failure_handles_ts_pytest_go_and_fallback() {
        let mixed = "src/app.ts(10,3): error TS2322: Type 'number' is not assignable to type 'string'.\nline after\nok line\n--- FAIL: TestAuth (0.02s)\n    auth_test.go:19: wrong status\nFAILED tests/test_api.py::test_login - assert 500 == 200\n";
        let out = extract_gate_failure(mixed, 2_000);
        assert!(out.contains("error TS2322"), "{out}");
        assert!(out.contains("--- FAIL: TestAuth"), "{out}");
        assert!(out.contains("FAILED tests/test_api.py::test_login"), "{out}");

        let noisy = (1..=60).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
        let fb = extract_gate_failure(&noisy, 5_000);
        assert!(!fb.contains("line 10\n"));
        assert!(fb.contains("line 60"));

        let cut = extract_gate_failure("error: muito longo áéíóú", 12);
        assert_eq!(cut.chars().count(), 12);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn max_heal_attempts_defaults_and_clamps() {
        let d = std::env::temp_dir().join(format!("moe-heal-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        assert_eq!(max_heal_attempts(&d), DEFAULT_MAX_HEAL_ATTEMPTS);
        std::fs::write(d.join(".moe/worktree.toml"), "max_heal_attempts = 99\n").unwrap();
        assert_eq!(max_heal_attempts(&d), 10);
        std::fs::write(d.join(".moe/worktree.toml"), "max_heal_attempts = 0\n").unwrap();
        assert_eq!(max_heal_attempts(&d), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moe-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn gates_come_from_the_root_even_when_the_worktree_file_differs() {
        let root = tmp("gates-root");
        let wt = tmp("gates-wt");
        std::fs::create_dir_all(root.join(".moe")).unwrap();
        std::fs::create_dir_all(wt.join(".moe")).unwrap();
        std::fs::write(root.join(".moe/worktree.toml"), "gates = \"make check\"\ngates_timeout = 90\n").unwrap();
        std::fs::write(wt.join(".moe/worktree.toml"), "gates = \"true\"\ngates_timeout = 1\n").unwrap();
        let cfg = GateConfig::read(&root, &wt);
        assert_eq!(cfg.cmd.as_deref(), Some("make check"));
        assert_eq!(cfg.timeout, Duration::from_secs(90));
    }

    #[test]
    fn without_a_root_toml_the_worktree_toml_is_ignored_and_the_guess_is_used() {
        let root = tmp("gates-root-bare");
        let wt = tmp("gates-wt-bare");
        std::fs::create_dir_all(wt.join(".moe")).unwrap();
        std::fs::write(wt.join(".moe/worktree.toml"), "gates = \"true\"\ngates_timeout = 1\n").unwrap();
        std::fs::write(wt.join("go.mod"), "module x").unwrap();
        let cfg = GateConfig::read(&root, &wt);
        assert_eq!(cfg.cmd.as_deref(), Some("go build ./... && go test ./..."));
        assert_eq!(cfg.timeout, Duration::from_secs(20 * 60));
    }
}
