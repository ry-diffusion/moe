use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::gate_disk::{Admission, DiskCheck, DiskWaitMark};
use super::gate_holder::Keep;
use super::worktree_scripts;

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
pub fn sccache() -> Option<PathBuf> {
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

/// The sccache binary when `dir` should use it: installed, and not turned off by `.moe/worktree.toml` or the cargo
/// config (see `sccache::enabled`, ADR 0089).
pub fn sccache_for(dir: &Path) -> Option<PathBuf> {
    sccache().filter(|_| super::sccache::enabled(dir))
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
    let clean = moe_core::ansi::strip_ansi(raw).replace('\r', "");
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
    /// The staged plan (ADR 0093) when the project turned it on and it parses; it replaces `cmd` for the run.
    pub plan: Option<super::gate_plan::GatePlan>,
    /// Which gate this is: a card's (may be limited to what the diff touches) or an integrate's (always the whole suite). ADR 0105.
    pub phase: GatePhase,
    /// Extra environment of the gate command: the test result cache's directory and its off switch (ADR 0117).
    pub extra_env: Vec<(&'static str, String)>,
    /// The machine it runs on, when the user chose one for the project (ADR 0134).
    pub host: Option<GateHost>,
}

/// The machine of a gate.
#[derive(Clone, Debug)]
pub struct GateHost {
    pub name: String,
    /// Its SSH address, or why there is none. A gate never falls back to this computer: the user said where it runs.
    pub target: Result<String, String>,
    /// The ssh program (tests give a script).
    pub ssh: String,
    /// The project's base branch: a card gate there compares the card with it. None runs everything.
    pub base: Option<String>,
}

impl GateHost {
    fn of(root: &Path) -> Option<Self> {
        let name = super::environment(root)?;
        let target = crate::run_task::remote::places().and_then(|h| h.get(&name).cloned().ok_or_else(|| "a máquina não está mais na lista (Ajustes → Máquinas)".into()));
        Some(Self { name, target, ssh: "ssh".into(), base: super::base_branch(root) })
    }
}

/// The gate a run belongs to. Exported to the gate command as `MOE_GATE_PHASE` (`card` | `integrate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GatePhase {
    Card,
    Integrate,
}

impl GatePhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Card => "card",
            Self::Integrate => "integrate",
        }
    }
}

impl GateConfig {
    /// The card gate. `root` is the project checkout; `dir` is where the gates will run (the guess uses its manifests).
    pub fn read(root: &Path, dir: &Path) -> Self {
        Self::read_phase(root, dir, GatePhase::Card)
    }

    /// The integrate gate: `integrate_gate_steps` when the file has it, else the card plan told it is an integrate.
    pub fn read_integrate(root: &Path, dir: &Path) -> Self {
        Self::read_phase(root, dir, GatePhase::Integrate)
    }

    fn read_phase(root: &Path, dir: &Path, phase: GatePhase) -> Self {
        Self { cmd: gates_cmd_from(root, dir), timeout: gates_timeout(root), plan: staged_plan(root, phase), phase, extra_env: cache_env(root, &crate::settings::data_dir()), host: GateHost::of(root) }
    }
}

/// The memory of the tests that passed, of both gates (ADR 0117, 0154): `MOE_GATE_CACHE_DIR` is a directory of Moe's data dir private to the project
/// (its folder name and a hash of the path), and `MOE_GATE_NO_CACHE=1` when `gate_test_cache = false`. A `MOE_GATE_NO_CACHE` already in Moe's
/// own environment (a manual run of one round) is passed through by the shell, so it needs nothing here.
pub fn cache_env(root: &Path, data: &Path) -> Vec<(&'static str, String)> {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325; // FNV-1a: stable across Rust versions, so the directory does not change under a project
    for b in root.to_string_lossy().bytes() {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    let name = root.file_name().map_or_else(|| "project".into(), |n| n.to_string_lossy().replace(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_', "_"));
    let mut env = vec![("MOE_GATE_CACHE_DIR", data.join("gate-cache").join(format!("{name}-{hash:016x}")).to_string_lossy().into_owned())];
    if worktree_scripts(root).and_then(|s| s.gate_test_cache) == Some(false) {
        tracing::info!(root = %root.display(), "gate_test_cache is off: the gates run every test");
        env.push(("MOE_GATE_NO_CACHE", "1".into()));
    }
    env
}

/// The staged plan of `root`'s `.moe/worktree.toml` when `gate_steps_on` is set (the base branch's file, so a worker cannot edit it). Decides
/// here, once per run, whether its steps may run together: only with room on the disk (ADR 0093). A broken plan falls back to `gates`.
fn staged_plan(root: &Path, phase: GatePhase) -> Option<super::gate_plan::GatePlan> {
    let s = worktree_scripts(root).filter(|s| s.gate_steps_on == Some(true))?;
    let steps = match phase {
        GatePhase::Integrate => s.integrate_gate_steps.or(s.gate_steps),
        GatePhase::Card => s.gate_steps,
    };
    let mut plan = match super::gate_plan::parse(&steps.unwrap_or_default()) {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(root = %root.display(), error = %e, "gate_steps is invalid; running the gates command instead");
            return None;
        }
    };
    plan.parallel = super::gate_plan::parallel_allowed(super::autopilot::integrate_free_bytes(root), super::gate_disk::gate_estimate(root), super::autopilot::min_free_bytes(root));
    Some(plan)
}

/// How many gate runs (cargo builds) may run at once when nothing says otherwise. Others wait their turn in validating.
/// One until the disk cost of two gates is measured (ADR 0092); the `gate_slots` setting (1..=4) raises it. Gates no longer
/// hold a worker's WIP slot, so this is the only limit they have. Unit tests start at 2 (the cap their overlap checks need).
pub const DEFAULT_GATE_SLOTS: usize = 1;
pub const MAX_GATE_SLOTS: usize = 4;

/// Admission to a fixed number of gate slots, by priority then arrival (card #822: an integrate goes before card gates). Pure
/// bookkeeping (no I/O), so it is tested alone.
#[derive(Debug)]
pub struct GateQueue {
    cap: usize,
    running: usize,
    next_ticket: u64,
    /// The tickets waiting, as (priority, ticket): the first is the head of the line.
    waiting: std::collections::BTreeSet<(u8, u64)>,
}

impl GateQueue {
    pub const fn new(cap: usize) -> Self {
        Self { cap: if cap == 0 { 1 } else { cap }, running: 0, next_ticket: 0, waiting: std::collections::BTreeSet::new() }
    }

    /// Joins the line as a card gate; the ticket is that of the caller.
    pub fn enqueue(&mut self) -> u64 {
        self.enqueue_at(crate::task_queue::Priority::Gate)
    }

    /// Joins the line with `priority` (an integrate goes before every card gate that waits).
    pub fn enqueue_at(&mut self, priority: crate::task_queue::Priority) -> u64 {
        self.next_ticket += 1;
        self.waiting.insert((priority as u8, self.next_ticket));
        self.next_ticket
    }

    fn head(&self) -> Option<u64> {
        self.waiting.first().map(|(_, t)| *t)
    }

    /// Whether a new arrival would have to wait right now.
    pub fn would_wait(&self) -> bool {
        self.running >= self.cap || !self.waiting.is_empty()
    }

    /// Whether the ticket is next in line and a slot is free (only then does the disk decide).
    pub fn can_start(&self, ticket: u64) -> bool {
        self.head() == Some(ticket) && self.running < self.cap
    }

    /// Takes a slot if it is this ticket's turn and one is free.
    pub fn try_start(&mut self, ticket: u64) -> bool {
        if self.can_start(ticket) {
            self.waiting.pop_first();
            self.running += 1;
            true
        } else {
            false
        }
    }

    /// Leaves the line without a slot (a cancelled run).
    pub fn leave(&mut self, ticket: u64) {
        self.waiting.retain(|(_, t)| *t != ticket);
    }

    /// Whether the ticket has been served (it took its slot or left the line).
    pub fn served(&self, ticket: u64) -> bool {
        ticket <= self.next_ticket && !self.waiting.iter().any(|(_, t)| *t == ticket)
    }

    /// Tickets in front of `ticket`.
    pub fn ahead_of(&self, ticket: u64) -> usize {
        self.waiting.iter().take_while(|(_, t)| *t != ticket).count()
    }

    pub fn set_cap(&mut self, cap: usize) {
        self.cap = cap.max(1);
    }

    pub const fn cap(&self) -> usize {
        self.cap
    }

    /// Counts a gate that already runs, past the line and the cap.
    pub fn take_up(&mut self) {
        self.running += 1;
    }

    pub fn finish(&mut self) {
        self.running = self.running.saturating_sub(1);
    }

    pub fn running(&self) -> usize {
        self.running
    }

    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }
}

static GATE_QUEUE: (std::sync::Mutex<GateQueue>, std::sync::Condvar) = (std::sync::Mutex::new(GateQueue::new(if cfg!(test) { 2 } else { DEFAULT_GATE_SLOTS })), std::sync::Condvar::new());

fn gate_queue() -> std::sync::MutexGuard<'static, GateQueue> {
    GATE_QUEUE.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

thread_local! {
    /// The ticket of the gate thread now waiting, set while its stuck callback runs so the callback can tell when its card is served.
    static WAITING_TICKET: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The ticket of the gate thread whose stuck callback is running (0 outside one).
pub fn waiting_ticket() -> u64 {
    WAITING_TICKET.with(std::cell::Cell::get)
}

/// Whether `ticket` still waits for its slot.
pub fn ticket_waits(ticket: u64) -> bool {
    ticket != 0 && !gate_queue().served(ticket)
}

/// A held gate slot; released on drop (also on panic).
struct GateSlot;

impl Drop for GateSlot {
    fn drop(&mut self) {
        gate_queue().finish();
        GATE_QUEUE.1.notify_all();
    }
}

/// Takes the slot when it is `ticket`'s turn. The new head of the line must hear that it is the head now: it sleeps on the condvar with
/// no timeout when no disk poll is set, and only a finished gate used to wake it (so two gates that queued together ran one after the other).
fn take_slot(q: &mut GateQueue, ticket: u64) -> bool {
    let started = q.try_start(ticket);
    if started {
        GATE_QUEUE.1.notify_all();
    }
    started
}

/// Hands a finished gate's result over. The slot is released first (card #710): a caller that has the result must find the slot free,
/// or the next gate it starts counts this one as still running, logs "waiting for a gate slot" and queues behind a gate that is over.
fn deliver_after_release<S, T>(slot: S, out: T, send: impl FnOnce(T)) {
    drop(slot);
    send(out);
}

/// Blocks (on the calling dedicated thread) until it is this caller's turn. `on_wait` runs once, before blocking,
/// when no slot is free. `stuck` is `(limit, on_stuck)`: once the wait passes `limit`, `on_stuck` runs once (a slot
/// leaked by some path other than the gate timeout) and the wait goes on.
fn acquire_gate_slot(priority: crate::task_queue::Priority, on_wait: impl FnOnce(), stuck: Option<(Duration, Box<dyn FnOnce() + Send>)>, mut disk: Option<DiskCheck>) -> GateSlot {
    use super::heavy::{Phase, Wait, set_current_phase};
    let mut q = gate_queue();
    if let Some(n) = gate_slots_setting() {
        q.set_cap(n);
    }
    let waits = q.would_wait();
    let ticket = q.enqueue_at(priority);
    let began = std::time::Instant::now();
    if waits {
        let (running, waiting) = (q.running(), q.waiting());
        set_current_phase(Phase::Waiting(Wait::GateSlot { running, cap: q.cap() }));
        drop(q);
        tracing::info!(running, waiting, "gates waiting for a gate slot");
        // A panicking notice must not leave this ticket unserved (every later gate would block forever).
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(on_wait));
        q = gate_queue();
    }
    let mut stuck = stuck;
    let mut disk_mark: Option<DiskWaitMark> = None;
    loop {
        // Only the head of the line asks the disk; others wait their turn. While it is the head, `running` can only fall.
        let mut poll = None;
        if let Some(d) = disk.as_mut().filter(|_| q.can_start(ticket)) {
            let running = q.running();
            drop(q);
            let verdict = d.admit(running);
            q = gate_queue();
            if verdict != Admission::Go {
                poll = Some(d.poll);
                set_current_phase(Phase::Waiting(match verdict {
                    Admission::WaitDisk { free, need } => Wait::Disk { free, need },
                    _ => Wait::DiskSerial,
                }));
                if let Admission::WaitDisk { free, need } = verdict {
                    super::gate_disk::note_disk_wait(free, need);
                    if disk_mark.is_none() {
                        disk_mark = Some(DiskWaitMark::new());
                        tracing::info!(free, need, "gate waiting for disk");
                        if let Some(f) = d.on_wait.take() {
                            drop(q);
                            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(free, need)));
                            q = gate_queue();
                        }
                    }
                } else {
                    // Tight disk: waiting for the running gate, not for room; not counted for the sweep.
                    disk_mark = None;
                }
            }
        }
        if poll.is_none() && take_slot(&mut q, ticket) {
            break;
        }
        if poll.is_none() && !q.can_start(ticket) {
            set_current_phase(Phase::Waiting(Wait::GateSlot { running: q.running(), cap: q.cap() }));
        }
        let mut wait = poll;
        if let Some((limit, _)) = &stuck {
            let left = limit.saturating_sub(began.elapsed());
            if left.is_zero() {
                let (waited, (_, on_stuck)) = (began.elapsed(), stuck.take().expect("checked above"));
                drop(q);
                tracing::warn!(secs = waited.as_secs(), "gates have waited for a gate slot past the limit; a slot may be leaked");
                WAITING_TICKET.with(|t| t.set(ticket));
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(on_stuck));
                WAITING_TICKET.with(|t| t.set(0));
                q = gate_queue();
                continue;
            }
            wait = Some(wait.map_or(left, |p| p.min(left)));
        }
        q = match wait {
            Some(t) => GATE_QUEUE.1.wait_timeout(q, t).unwrap_or_else(std::sync::PoisonError::into_inner).0,
            None => GATE_QUEUE.1.wait(q).unwrap_or_else(std::sync::PoisonError::into_inner),
        };
    }
    drop(disk_mark);
    GateSlot
}

/// The `gate_slots` setting, when it is set to a number in range.
fn gate_slots_setting() -> Option<usize> {
    crate::store::setting("gate_slots").and_then(|v| v.parse().ok()).filter(|n| (1..=MAX_GATE_SLOTS).contains(n))
}

/// How many gates may run at once now (machine-wide). Shown next to [`gates_running`] as "gates 1/1".
pub fn gate_slots() -> usize {
    gate_slots_setting().unwrap_or_else(|| gate_queue().cap())
}

/// Sets the cap in the running queue (waiting gates are woken to look again).
pub fn set_gate_slots(n: usize) {
    gate_queue().set_cap(n.clamp(1, MAX_GATE_SLOTS));
    GATE_QUEUE.1.notify_all();
}

/// Gate runs (and integrates) holding a gate slot right now. They have their own limit ([`gate_slots`]) and do not count
/// in a project's WIP (ADR 0092). The slots are machine-wide, so this is too.
pub fn gates_running() -> usize {
    gate_queue().running()
}

/// Gates waiting for a slot right now (the head of the line included).
pub fn gates_waiting() -> usize {
    gate_queue().waiting()
}

/// The note a queued card shows while it waits for a gate slot.
pub fn waiting_for_slot_note() -> String {
    format!("waiting for a gate slot (other gates are running; at most {} at once)", gate_slots())
}

/// Runs `job` on a dedicated std thread, never on the shared background executor (a gate can run for 20
/// minutes). At most [`gate_slots`] jobs run at once, FIFO; `on_wait` is called once if this one has to
/// queue. The gate timeout only starts when the gate process starts, so queue time is not counted.
pub fn run_in_gate_slot<T: Send + 'static>(on_wait: impl FnOnce() + Send + 'static, job: impl FnOnce() -> T + Send + 'static) -> futures::channel::oneshot::Receiver<T> {
    run_in_gate_slot_watched(None, on_wait, job)
}

/// [`run_in_gate_slot`] plus the stuck-slot watchdog: `stuck = (limit, on_stuck)` runs `on_stuck` once if the wait
/// for a slot passes `limit` (see [`slot_wait_limit`]).
pub fn run_in_gate_slot_watched<T: Send + 'static>(stuck: Option<(Duration, Box<dyn FnOnce() + Send>)>, on_wait: impl FnOnce() + Send + 'static, job: impl FnOnce() -> T + Send + 'static) -> futures::channel::oneshot::Receiver<T> {
    run_in_gate_slot_disk(stuck, None, on_wait, job)
}

/// [`run_in_gate_slot_watched`] plus the disk check of ADR 0088: with `disk`, the job starts only when the disk admits it.
pub fn run_in_gate_slot_disk<T: Send + 'static>(stuck: Option<(Duration, Box<dyn FnOnce() + Send>)>, disk: Option<DiskCheck>, on_wait: impl FnOnce() + Send + 'static, job: impl FnOnce() -> T + Send + 'static) -> futures::channel::oneshot::Receiver<T> {
    run_in_heavy_slot(super::heavy::HeavyTask::new(crate::task_queue::Priority::Gate, None, "gate"), stuck, disk, on_wait, job)
}

/// The whole admission of a gate or an integrate (card #822, ADR 0114), on a dedicated thread: Moe's gate slot (by priority, then
/// the disk of ADR 0088), then a slot of the machine-wide heavy queue (shared with every worker's cargo; it waits while the machine
/// is loaded or short of RAM). The task's phase is readable all along ([`super::heavy::tasks`]); the job runs with the slots held.
pub fn run_in_heavy_slot<T: Send + 'static>(mut task: super::heavy::HeavyTask, stuck: Option<(Duration, Box<dyn FnOnce() + Send>)>, disk: Option<DiskCheck>, on_wait: impl FnOnce() + Send + 'static, job: impl FnOnce() -> T + Send + 'static) -> futures::channel::oneshot::Receiver<T> {
    use super::heavy::{Phase, Wait};
    let (tx, rx) = futures::channel::oneshot::channel();
    let spawned = std::thread::Builder::new().name("moe-gates".into()).spawn(move || {
        let guard = super::heavy::register(task.priority, task.card, &task.label, Phase::Waiting(Wait::GateSlot { running: gates_running(), cap: gate_slots() }));
        guard.enter();
        // On another machine it uses nothing of this one: no gate slot and no disk check here, only that machine's queue (ADR 0134).
        // A gate left running by the last Moe is counted, never queued: it runs already.
        let taken = task.take_up.take().is_some_and(|f| f());
        let remote = task.host.is_some();
        let proved = task.proved.take().is_some_and(|f| f());
        let slot = (!remote && !proved).then(|| {
            if taken {
                gate_queue().take_up();
                GateSlot
            } else {
                acquire_gate_slot(task.priority, on_wait, stuck, disk)
            }
        });
        // None: cancelled while it waited (the job sees its card left validating and ends at once).
        let machine = match (proved, taken) {
            (true, _) => None,
            (_, true) => Some(super::heavy::take_up(task)),
            _ => super::heavy::acquire(task),
        };
        if let Some(m) = machine.as_ref().filter(|_| remote) {
            super::gate_holder::keep_locks(m.fds());
        }
        let out = job();
        drop((machine, guard));
        deliver_after_release(slot, out, |out| {
            let _ = tx.send(out);
        });
    });
    if let Err(e) = spawned {
        tracing::error!(error = %e, "could not start the gates thread");
    }
    rx
}

/// Default for `gate_slot_wait_factor` in `.moe/worktree.toml`.
pub const DEFAULT_SLOT_WAIT_FACTOR: f64 = 1.5;

/// How long a card may wait for a gate slot before the coordinator is told: the gate timeout × `gate_slot_wait_factor`
/// (default 1.5, clamped 1..=20), from the project root. A gate holds its slot at most one timeout, so a longer wait
/// means a slot leaked.
pub fn slot_wait_limit(root: &Path) -> Duration {
    let factor = worktree_scripts(root).and_then(|s| s.gate_slot_wait_factor).filter(|f| f.is_finite()).unwrap_or(DEFAULT_SLOT_WAIT_FACTOR).clamp(1.0, 20.0);
    gates_timeout(root).mul_f64(factor)
}

/// The watchdog pair for `run_in_gate_slot_watched`: after `slot_wait_limit(root)` it queues a notice for the
/// project's coordinator (`card`'s gates have waited too long). It does not say "leaked" by itself: `gate_stuck::watch` looks
/// at who holds the slot first (card #798).
pub fn slot_watchdog(root: &Path, card: i64) -> (Duration, Box<dyn FnOnce() + Send>) {
    let limit = slot_wait_limit(root);
    let project = root.to_path_buf();
    (limit, Box::new(move || super::gate_stuck::watch(project, card, limit, waiting_ticket())))
}

/// A notice the gate machinery wants the coordinator to see; the shell drains them (they come from gate threads).
static GATE_NOTICES: std::sync::Mutex<Vec<(PathBuf, String)>> = std::sync::Mutex::new(Vec::new());

pub fn push_gate_notice(project: &Path, text: String) {
    GATE_NOTICES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((project.to_path_buf(), text));
}

/// Takes the pending notices as (project, text).
pub fn drain_gate_notices() -> Vec<(PathBuf, String)> {
    std::mem::take(&mut *GATE_NOTICES.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

/// Start of the result a timed-out gate run leaves: killed, and not a code failure (ADR 0023 counts no attempt).
pub const TIMED_OUT: &str = "gates timed out after";

pub fn is_timeout(out: &str) -> bool {
    out.starts_with(TIMED_OUT)
}

/// Start of the result of a gate whose machine did not run it to the end: not reached, link lost, disk full there. The code was not judged.
pub const HOST_DOWN: &str = "máquina do projeto indisponível";

pub fn is_host_down(out: &str) -> bool {
    out.starts_with(HOST_DOWN)
}

/// Printed by the machine after the gate's command, with its exit code. Without it, or with another code than the one that came back, the run
/// was cut (the machine's shell or the link died) and says nothing about the code.
const REMOTE_END: &str = "[moe] the gate ran to its end";

/// The local shell line that runs `cmd` in `dir`'s tree on another machine. Its stdin is a pipe only this process group holds open:
/// when the group is killed the machine stops the command (see `run_task::remote`).
///
/// A card gate also gets the merge-base's tree as `HEAD^1`, and `MOE_GATE_BASE` says so. When it could not be made, `HEAD^1` does not
/// resolve there and `scripts/affected.py` runs everything. An integrate gets no base: it always runs everything.
fn remote_line(h: &GateHost, target: &str, top: &Path, sub: &Path, cmd: &str, phase: GatePhase) -> String {
    let base = h.base.as_deref().filter(|_| phase == GatePhase::Card);
    let base_env = if base.is_some() { "export MOE_GATE_BASE='HEAD^1'\n" } else { "" };
    let cmd = format!("export MOE_GATE_PHASE={}\n{base_env}({cmd}\n)\ncode=$?\nprintf '\\n%s\\n' \"{REMOTE_END}: $code\"\nexit $code", phase.as_str());
    let script = format!("in=$(mktemp -u) && mkfifo -m 600 \"$in\" && exec 0<>\"$in\" && rm -f \"$in\" || exit 1\n{}", crate::run_task::remote::script(&h.ssh, target, top, sub, &cmd, base, super::heavy::current_slot()));
    // Gates run in the user's shell and the script is POSIX: zsh reads `$commit:r` as a modifier (card #1085).
    format!("/bin/sh -c {}", moe_core::tasks::shell::quote(&script))
}

/// The `last command: …` line of a timeout result, for the notice.
pub fn last_command_of(out: &str) -> Option<&str> {
    out.lines().find_map(|l| l.strip_prefix("last command: "))
}

/// The command line of the deepest, newest process under `root` in a (pid, parent, start time, command) table:
/// what the stuck tree was running (`sccache rustc -vV`). None when `root` has no descendants.
pub fn deepest_command(table: &[(u32, u32, u64, String)], root: u32) -> Option<String> {
    let mut best: Option<(usize, u64, &str)> = None;
    for (pid, _, start, cmd) in table {
        let mut depth = 0;
        let mut cur = *pid;
        while cur != root && depth < 64 {
            if let Some((_, parent, ..)) = table.iter().find(|(p, ..)| *p == cur) {
                cur = *parent;
                depth += 1;
            } else {
                depth = 0;
                break;
            }
        }
        if depth > 0 && cur == root && !cmd.trim().is_empty() && best.is_none_or(|(d, s, _)| (depth, *start) > (d, s)) {
            best = Some((depth, *start, cmd));
        }
    }
    best.map(|(.., c)| c.trim().to_string())
}

/// Samples the process table for the command line the tree under `root` was running.
/// Every [`STEP_SAMPLE`] while a gate runs, finds its shell by its marker and records the deepest command under it as the task's
/// phase (`Running { step }`). Stops when dropped. Without a task (0) or a marker (Windows) it does nothing.
struct StepSampler {
    stop: Option<std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>>,
}

/// How often a running gate's step is sampled (a process-table read with commands only, no CPU window).
const STEP_SAMPLE: Duration = Duration::from_secs(10);

impl StepSampler {
    fn start(task: u64, marker: String) -> Self {
        if task == 0 || marker.trim().is_empty() {
            return Self { stop: None };
        }
        let stop = std::sync::Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        let s = stop.clone();
        let spawned = std::thread::Builder::new().name("moe-gate-step".into()).spawn(move || {
            let (lock, cv) = &*s;
            let mut done = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            while !*done {
                done = cv.wait_timeout(done, STEP_SAMPLE).unwrap_or_else(std::sync::PoisonError::into_inner).0;
                if *done {
                    break;
                }
                drop(done);
                let step = step_of_marker(&marker);
                if step.is_some() {
                    super::heavy::set_phase(task, super::heavy::Phase::Running { step });
                }
                done = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        });
        if let Err(e) = spawned {
            tracing::debug!(error = %e, "gate step sampler not started");
        }
        Self { stop: Some(stop) }
    }
}

impl Drop for StepSampler {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            *s.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = true;
            s.1.notify_all();
        }
    }
}

/// The deepest, newest command under the gate shell whose command line ends with `marker`.
fn step_of_marker(marker: &str) -> Option<String> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    let mut sys = sysinfo::System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new().with_cmd(UpdateKind::Always));
    let table: Vec<_> = sys
        .processes()
        .values()
        .map(|p| (p.pid().as_u32(), p.parent().map_or(0, sysinfo::Pid::as_u32), p.start_time(), p.cmd().iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")))
        .collect();
    let leader = table.iter().find(|(_, _, _, cmd)| cmd.trim_end().ends_with(marker.trim()))?.0;
    deepest_command(&table, leader).map(|c| super::short(&c, 200))
}

fn last_command_under(root: u32) -> Option<String> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    let mut sys = sysinfo::System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new().with_cmd(UpdateKind::Always));
    let table: Vec<_> = sys
        .processes()
        .values()
        .map(|p| (p.pid().as_u32(), p.parent().map_or(0, sysinfo::Pid::as_u32), p.start_time(), p.cmd().iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")))
        .collect();
    deepest_command(&table, root)
}

/// What the shell does with a gate result (ADR 0051: the decision lives on the host).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateVerdict {
    Pass,
    /// Full disk: a person frees space; the code was not judged.
    NoSpace,
    /// Timed out and killed, first time in a row: run again. No heal attempt is counted.
    Requeue,
    /// Timed out and killed twice in a row: infrastructure, not code. Tell the orchestrator; no heal attempt counted.
    StuckInfra { last_command: Option<String> },
    /// The project's machine failed twice in a row: a person looks at it; no heal attempt counted.
    HostDown,
    /// The code failed: the only verdict that counts a heal attempt (ADR 0023).
    CodeFailed,
}

/// Consecutive timeouts per card, in memory: a restart starts over, which only costs one extra requeue.
static TIMEOUT_STREAK: std::sync::Mutex<Vec<(i64, u32)>> = std::sync::Mutex::new(Vec::new());

/// Timeouts in a row after which a gate is called stuck on infrastructure.
pub const TIMEOUTS_BEFORE_STUCK: u32 = 2;

/// Decides what a finished gate run means for `card` and keeps its timeout streak (any non-timeout result clears it).
pub fn judge_gate_result(card: i64, ok: bool, out: &str) -> GateVerdict {
    let mut streaks = TIMEOUT_STREAK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let prev = streaks.iter().find(|(c, _)| *c == card).map_or(0, |(_, n)| *n);
    streaks.retain(|(c, _)| *c != card);
    if ok {
        return GateVerdict::Pass;
    }
    if is_no_space(out) {
        return GateVerdict::NoSpace;
    }
    if !is_timeout(out) && !is_host_down(out) {
        return GateVerdict::CodeFailed;
    }
    if prev + 1 >= TIMEOUTS_BEFORE_STUCK {
        if is_host_down(out) {
            return GateVerdict::HostDown;
        }
        // The streak is cleared: a person moving the card back starts a fresh count.
        return GateVerdict::StuckInfra { last_command: last_command_of(out).map(str::to_string) };
    }
    streaks.push((card, prev + 1));
    GateVerdict::Requeue
}

/// The coordinator notice for a gate stuck on infrastructure.
pub fn stuck_infra_notice(card: i64, last_command: Option<&str>) -> String {
    format!(
        "[moe] gates of card {} timed out twice in a row (killed each time): the gate is stuck on infrastructure, not on the code. Last command seen: {}. The card went to needs_you with no heal attempt counted.",
        crate::store::code_of(card),
        last_command.unwrap_or("unknown")
    )
}

/// Runs the gates (blocking; call off the UI thread, and through `run_in_gate_slot` to respect the cap).
/// (passed, last lines of output)
/// The command and timeout come from the project root `root`; the run happens in `dir` (the card's worktree).
/// With `keep` the gate is detached and survives Moe ([`super::gate_holder`]).
pub fn run_gates(root: &Path, dir: &Path, keep: Option<&Keep>) -> (bool, String) {
    run_gates_with(dir, &GateConfig::read(root, dir), cargo_worker_env(dir), keep)
}

/// What makes two card gates the same one: the commands, the time limit and the machine (not whether the steps run together, which the
/// free disk decides at each start).
pub fn plan_of(c: &GateConfig) -> String {
    let what = c.plan.as_ref().map_or_else(|| format!("{:?}", c.cmd), |p| format!("{:?}", p.groups));
    format!("{} {}s {:?} {what}", c.phase.as_str(), c.timeout.as_secs(), c.host.as_ref().map(|h| &h.name))
}

/// Lightweight Cargo env for disposable worker worktrees and gates: disables incremental
/// caches (saves GBs per worktree and allows sccache hits), drops debuginfo (ADR 0036),
/// and caps sccache size when not overridden by the user.
pub fn cargo_worker_env(dir: &Path) -> Vec<(&'static str, String)> {
    if !dir.join("Cargo.toml").exists() {
        return vec![];
    }
    let mut env = vec![
        ("CARGO_INCREMENTAL", "0".into()),
        ("CARGO_PROFILE_DEV_DEBUG", "0".into()),
    ];
    if let Some(s) = sccache_for(dir) {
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
    // The private target is for a gate that builds here.
    run_gates_with(project, config, if config.host.is_some() { vec![] } else { integrate_env(project) }, None)
}

/// Worker env plus `CARGO_TARGET_DIR` pointing at the project's private integrate target. Cargo projects only.
pub fn integrate_env(project: &Path) -> Vec<(&'static str, String)> {
    let mut env = cargo_worker_env(project);
    if project.join("Cargo.toml").exists() {
        let target = super::integrate_target_dir(project);
        warm_integrate_target(&project.join("target"), &target);
        let _ = std::fs::create_dir_all(&target);
        env.push(("CARGO_TARGET_DIR", target.display().to_string()));
        // A `build.build-dir` in the user's cargo config would move the intermediates, and their lock, out of the private target.
        env.push(("CARGO_BUILD_BUILD_DIR", target.display().to_string()));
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
    match std::process::Command::new("/bin/cp").arg("-cRp").arg(from).arg(to).status() {
        Ok(s) if s.success() => {
            // Gates build with CARGO_INCREMENTAL=0: a cloned incremental/ is dead weight (ADR 0072).
            for profile in super::unit_prune::profile_dirs(to) {
                let _ = std::fs::remove_dir_all(profile.join("incremental"));
            }
            tracing::info!(to = %to.display(), secs = started.elapsed().as_secs(), "integrate target cloned from the checkout's target/");
        }
        r => {
            tracing::warn!(to = %to.display(), ?r, "could not clone the integrate target; it builds cold");
            let _ = std::fs::remove_dir_all(to);
        }
    }
}

/// How the gates shell ended (a plain exit code where signals do not exist).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateExit {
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
    if moe_core::ansi::strip_ansi(out).trim().is_empty() {
        let (free, load) = resources();
        let hint = match exit {
            GateExit::Signal(_) => "likely killed (memory/OOM?)",
            _ => "it may have exited before printing anything (killed?)",
        };
        return format!("gates failed with no output: {exit}; {hint} — free RAM {free:.1} GB, load {load:.1}");
    }
    format!("{}\n[gates status: {exit}]", extract_gate_failure(out, 4_000))
}

fn ok_of(s: Option<std::process::ExitStatus>) -> bool {
    s.is_some_and(|s| s.success())
}

#[cfg(test)]
fn run_gates_within(dir: &Path, config: &GateConfig) -> (bool, String) {
    run_gates_with(dir, config, cargo_worker_env(dir), None)
}

fn run_gates_with(dir: &Path, config: &GateConfig, env: Vec<(&'static str, String)>, keep: Option<&Keep>) -> (bool, String) {
    let timeout = config.timeout;
    // A staged plan replaces the single command: `cmd` is what runs (one sh line), `label` what the card shows.
    let (cmd, label) = match &config.plan {
        Some(p) => (Some(p.script()), Some(p.describe())),
        None => (config.cmd.clone(), config.cmd.clone()),
    };
    let (Some(cmd), Some(label)) = (cmd, label) else { return (true, "no gates detected for this project (no Cargo.toml / package.json test / go.mod / mix.exs)".into()) };
    tracing::info!(dir = %dir.display(), cmd = %label, parallel = config.plan.as_ref().is_some_and(|p| p.parallel), "gates running");
    let started = std::time::Instant::now();
    let remote = match &config.host {
        None => None,
        Some(h) => match (&h.target, crate::run_task::remote::checkout(dir)) {
            (Ok(target), Some((top, sub))) => Some((h, remote_line(h, target, &top, &sub, &cmd, config.phase), top)),
            (Ok(_), None) => return (false, format!("{HOST_DOWN}: {} — {} não é um checkout git, e o código vai para lá por git", h.name, dir.display())),
            (Err(why), _) => return (false, format!("{HOST_DOWN}: {} — {why}", h.name)),
        },
    };
    let label = remote.as_ref().map_or_else(|| label.clone(), |(h, ..)| format!("[{}] {label}", h.name));
    let line = remote.as_ref().map_or_else(|| format!("{}({cmd})", crate::jobserver::login_prefix()), |(_, script, _)| format!("(\n{script}\n)"));
    let marker = crate::resources::gate_marker(dir);
    let shell = |script: &str| {
        let mut command = crate::platform::shell_command(script, true);
        command.current_dir(remote.as_ref().map_or(dir, |(_, _, top)| top)).env("PATH", moe_acp::search_path());
        // A server that serialised itself would time this run out (card #637): stop it before it is used.
        if let Some((_, bin)) = env.iter().find(|(k, _)| *k == "RUSTC_WRAPPER") {
            super::sccache::watch(Path::new(bin));
        }
        for (k, v) in &env {
            command.env(k, v);
        }
        // Card #822: the share of the cores of a task holding a heavy slot, and the machine's jobserver (CARGO_MAKEFLAGS).
        for (k, v) in super::heavy::task_env() {
            command.env(k, v);
        }
        command.env("MOE_GATE_PHASE", config.phase.as_str());
        for (k, v) in &config.extra_env {
            command.env(k, v);
        }
        command
    };
    // `({cmd}) 2>&1` groups the chain: unparenthesised, `2>&1` binds to the last command only, so an earlier
    // step's stderr (cargo's compile errors) used to land in `err` and be dropped. Anything still on stderr is
    // appended to the output as a safety net.
    let last_cmd = std::sync::Mutex::new(None::<String>);
    // What the gate runs now (card #822), for the UI: sampled from the process tree while the gate runs.
    let sampler = StepSampler::start(super::heavy::current(), marker.clone());
    let on_timeout = |pid| {
        *last_cmd.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = last_command_under(pid);
    };
    // Elsewhere nothing here tells whether a detached shell still runs, so the gate stays a child of Moe as before.
    let r = match keep.filter(|_| cfg!(unix)) {
        Some(keep) => super::gate_holder::run(keep, &plan_of(config), &format!("{line} 2>&1"), &marker, shell, timeout, &on_timeout),
        None => crate::platform::run_in_process_group_observed(shell(&format!("{line} 2>&1{marker}")), "gates", timeout, None, &on_timeout),
    }
    .map(|(s, out, err)| {
        let out = if err.trim().is_empty() { out } else if out.is_empty() { err } else { format!("{out}\n{err}") };
        (s, out, String::new())
    });
    drop(sampler);
    let mut r = r;
    // The machine's own trouble is not the code's: it says so before any other reading of the output.
    let mut host_down = None;
    if let (Some((h, ..)), Ok((status, out, _))) = (&remote, &mut r) {
        let end = status.code().map(|c| format!("\n{REMOTE_END}: {c}\n"));
        if !end.as_ref().is_some_and(|end| out.contains(end)) {
            host_down = Some(format!("{HOST_DOWN}: {} — {}", h.name, out.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("a conexão terminou sem resposta")));
        } else if ran_out_of_space(out) {
            host_down = Some(format!("{HOST_DOWN}: {} — disco cheio lá", h.name));
        }
        if let Some(end) = end {
            *out = out.replace(&end, "");
        }
    }
    let tail = |text: &str| text.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
    // Per-step times of a staged plan, from the whole output (the tail below cuts early lines): in moe.log and in the card's gate event.
    let steps = r.as_ref().ok().map(|(_, out, _)| super::gate_plan::summary(out)).filter(|s| !s.is_empty());
    let steps_line = steps.as_ref().map_or_else(String::new, |s| format!("\nsteps: {s}"));
    if let Some(s) = &steps {
        tracing::info!(dir = %dir.display(), steps = %s, "gate steps");
    }
    let ok = r.as_ref().is_ok_and(|(s, ..)| s.success());
    // A card gate limited to the touched crates says so in its output; the result carries a mark (ADR 0105) so its tree cannot skip the integrate.
    let partial = r.as_ref().is_ok_and(|(_, out, _)| super::gate_plan::was_partial(out));
    let steps_line = if partial { format!("{steps_line}\n{}", super::gate_plan::PARTIAL_MARK) } else { steps_line };
    let exit = r.as_ref().ok().map(|(s, ..)| GateExit::of(*s));
    // Card #824: the whole output in a .txt per run (no ANSI), so an agent reads it in peace; the note carries its path.
    let log = r.as_ref().ok().and_then(|(_, out, _)| crate::run_task::gate_log(dir, config.phase.as_str(), &label, out, ok_of(r.as_ref().ok().map(|(s, ..)| *s))));
    let log_line = log.as_ref().map_or_else(String::new, |p| format!("\nlog: {}", p.display()));
    tracing::info!(dir = %dir.display(), ok, secs = started.elapsed().as_secs(), status = %exit.map_or_else(|| "none (timeout or did not start)".to_string(), |e| e.to_string()), "gates finished");
    // Gate output goes to moe.log so a failure is visible there (the card note only keeps a summary).
    if let Ok((_, out, _)) = &r {
        let out = tail(out);
        if ok { tracing::info!(dir = %dir.display(), %out, "gate output") } else { tracing::warn!(dir = %dir.display(), %out, "gate output (failed)") }
    }
    match r {
        Ok(_) if !ok && let Some(why) = host_down => (false, format!("{why}\n$ {label}{log_line}")),
        Ok((_, out, _)) if !ok && ran_out_of_space(&out) => {
            let free = super::autopilot::free_bytes(dir).map_or_else(|| "?".into(), |f| format!("{:.1}", f as f64 / (1u64 << 30) as f64));
            (false, format!("{NO_SPACE}: {free} GB livres (gates: {label}){log_line}"))
        }
        Ok((_, out, _)) if ok => (true, format!("$ {label}{steps_line}\n{}{log_line}", tail(&out))),
        Ok((_, out, _)) => {
            // Failure path only: sysinfo is sampled here so successful runs pay nothing.
            let exit = exit.unwrap_or(GateExit::Unknown);
            let summary = failure_summary(&out, exit, || {
                let mut sys = sysinfo::System::new();
                sys.refresh_memory();
                (sys.available_memory() as f64 / (1u64 << 30) as f64, sysinfo::System::load_average().one)
            });
            (false, format!("$ {label}{steps_line}\n{summary}{log_line}"))
        }
        Err(e) if e.contains("timed out after") => {
            // Only a timeout kills the process group (done by the platform runner, ADR 0021); a gate that ends by
            // itself is never touched. No gate may leave a process alive on purpose (decision log, card #480). One
            // case is fine: the sccache server is started by a rustc inside the gate, so it dies with the group,
            // and it restarts by itself on the next sccache call.
            // The whole process group was killed (so the slot frees now); this is not a code failure.
            let last = last_cmd.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            tracing::warn!(dir = %dir.display(), last = ?last, "gates timed out; process group killed");
            (false, format!("{TIMED_OUT} {} s (killed)\n$ {label}{}", timeout.as_secs(), last.map_or_else(String::new, |l| format!("\nlast command: {l}"))))
        }
        Err(e) => (false, format!("gates failed to run: {e}")),
    }
}

/// The slot queue is process-wide: tests that count or fill slots (or run an integrate) must not overlap.
#[cfg(test)]
pub(crate) fn queue_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cap the test binary starts the global queue with.
    const TEST_SLOTS: usize = 2;

    #[test]
    fn a_failing_first_step_reports_its_stderr() {
        let dir = std::env::temp_dir();
        let config = GateConfig { cmd: Some("sh -c 'echo boom >&2; exit 1' && true".into()), timeout: Duration::from_secs(30), plan: None, phase: GatePhase::Card, extra_env: vec![], host: None };
        let (ok, summary) = run_gates_with(&dir, &config, vec![], None);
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
        let _q = queue_test_lock();
        let (now, peak, waited) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let rxs: Vec<_> = (0..3)
            .map(|_| {
                let (now, peak, waited) = (now.clone(), peak.clone(), waited.clone());
                let w = waited.clone();
                let waited_job = waited.clone();
                run_in_gate_slot(
                    move || {
                        w.fetch_add(1, SeqCst);
                    },
                    move || {
                        let waited = waited_job.clone();
                        let n = now.fetch_add(1, SeqCst) + 1;
                        peak.fetch_max(n, SeqCst);
                        // Hold the slot until a second job overlaps and the third has queued (a loaded machine may start the threads far apart),
                        // bounded so a broken cap cannot hang the test.
                        let until = std::time::Instant::now() + Duration::from_secs(20);
                        while (peak.load(SeqCst) < TEST_SLOTS || waited.load(SeqCst) < 1) && std::time::Instant::now() < until {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        std::thread::sleep(Duration::from_millis(100));
                        now.fetch_sub(1, SeqCst);
                    },
                )
            })
            .collect();
        for rx in rxs {
            futures::executor::block_on(rx).unwrap();
        }
        assert_eq!(peak.load(SeqCst), TEST_SLOTS, "never more than the cap, and it did overlap");
        assert!(waited.load(SeqCst) >= 1, "the third one was told it queued");
    }

    /// Card MOE-1339: a card already proved only merges, so it does not stand in line behind the tests of others.
    #[test]
    fn what_has_nothing_left_to_run_waits_for_no_slot() {
        use crate::orchestra::heavy::HeavyTask;
        let _q = queue_test_lock();
        let (end, ended) = std::sync::mpsc::channel::<()>();
        let ended = std::sync::Arc::new(std::sync::Mutex::new(ended));
        let busy: Vec<_> = (0..TEST_SLOTS)
            .map(|_| {
                let ended = ended.clone();
                run_in_gate_slot(|| {}, move || {
                    let _ = ended.lock().unwrap().recv_timeout(Duration::from_secs(20));
                })
            })
            .collect();
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while gates_running() < TEST_SLOTS && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(gates_running(), TEST_SLOTS, "every slot is taken");
        let task = HeavyTask::new(crate::task_queue::Priority::Integrate, None, "integrate").proved_when(|| true);
        let running = futures::executor::block_on(run_in_heavy_slot(task, None, None, || panic!("it waited"), gates_running)).unwrap();
        assert_eq!(running, TEST_SLOTS, "it ran while the others held every slot");
        for _ in 0..TEST_SLOTS {
            let _ = end.send(());
        }
        for rx in busy {
            futures::executor::block_on(rx).unwrap();
        }
    }

    /// A fake disk: the free bytes are an atomic the test moves.
    fn fake_disk(free: &std::sync::Arc<std::sync::atomic::AtomicU64>, estimate: u64, min_free: u64, on_wait: Option<Box<dyn FnOnce(u64, u64) + Send>>) -> DiskCheck {
        let f = free.clone();
        DiskCheck { free: Box::new(move || Some(f.load(std::sync::atomic::Ordering::SeqCst))), estimate, min_free, poll: Duration::from_millis(10), on_wait, cancelled: None }
    }

    #[test]
    fn a_gate_waits_in_the_queue_for_disk_and_starts_when_there_is_room() {
        use std::sync::atomic::{AtomicU64, AtomicBool, Ordering::SeqCst};
        use std::sync::Arc;
        const GB: u64 = 1 << 30;
        let _q = queue_test_lock();
        let free = Arc::new(AtomicU64::new(3 * GB));
        let (told, started) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let t = told.clone();
        let s = started.clone();
        let disk = fake_disk(&free, 8 * GB, 2 * GB, Some(Box::new(move |f, need| t.store(f / GB * 1000 + need / GB, SeqCst))));
        let rx = run_in_gate_slot_disk(None, Some(disk), || {}, move || s.store(true, SeqCst));
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while super::super::gate_disk::gates_waiting_for_disk() == 0 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(super::super::gate_disk::gates_waiting_for_disk(), 1, "it is queued for disk, not failed");
        std::thread::sleep(Duration::from_millis(100));
        assert!(!started.load(SeqCst), "10 GB are needed, 3 are free: it does not start");
        assert_eq!(told.load(SeqCst), 3010, "the card was told, with 3 GB free and 10 GB needed");
        assert_eq!(gates_running(), 0, "waiting for disk holds no slot");
        free.store(11 * GB, SeqCst);
        futures::executor::block_on(rx).unwrap();
        assert!(started.load(SeqCst));
        assert_eq!(super::super::gate_disk::gates_waiting_for_disk(), 0);
    }

    #[test]
    fn a_tight_disk_runs_one_gate_at_a_time_even_with_two_slots() {
        use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
        use std::sync::Arc;
        const GB: u64 = 1 << 30;
        let _q = queue_test_lock();
        // 12 GB free: enough for one 8 GB gate plus 2 GB, below twice the estimate (16 GB).
        let free = Arc::new(AtomicU64::new(12 * GB));
        let (now, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let rxs: Vec<_> = (0..3)
            .map(|_| {
                let (now, peak) = (now.clone(), peak.clone());
                run_in_gate_slot_disk(None, Some(fake_disk(&free, 8 * GB, 2 * GB, None)), || {}, move || {
                    let n = now.fetch_add(1, SeqCst) + 1;
                    peak.fetch_max(n, SeqCst);
                    std::thread::sleep(Duration::from_millis(80));
                    now.fetch_sub(1, SeqCst);
                })
            })
            .collect();
        for rx in rxs {
            futures::executor::block_on(rx).unwrap();
        }
        assert_eq!(peak.load(SeqCst), 1, "never two at once while the disk is under 2x the estimate");
    }

    /// Peak overlap of `n` gates started together, with the disk check on (`Some(free GB)`) or off (`None`).
    /// Each gate holds its slot until `overlap` of them have been inside at once (bounded, so a broken queue fails instead of hanging):
    /// on a loaded machine the threads can start further apart than any short sleep (card MOE-1178).
    fn peak_of(n: usize, disk_free_gb: Option<u64>, overlap: usize) -> usize {
        use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
        use std::sync::Arc;
        const GB: u64 = 1 << 30;
        let free = Arc::new(AtomicU64::new(disk_free_gb.unwrap_or(0) * GB));
        let (now, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let rxs: Vec<_> = (0..n)
            .map(|_| {
                let (now, peak) = (now.clone(), peak.clone());
                let disk = disk_free_gb.map(|_| fake_disk(&free, 8 * GB, 2 * GB, None));
                run_in_gate_slot_disk(None, disk, || {}, move || {
                    let c = now.fetch_add(1, SeqCst) + 1;
                    peak.fetch_max(c, SeqCst);
                    let until = std::time::Instant::now() + Duration::from_secs(20);
                    while peak.load(SeqCst) < overlap && std::time::Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    std::thread::sleep(Duration::from_millis(80));
                    now.fetch_sub(1, SeqCst);
                })
            })
            .collect();
        for rx in rxs {
            futures::executor::block_on(rx).unwrap();
        }
        peak.load(SeqCst)
    }

    /// Card #711: the gate queue's own limit holds with `gate_disk_queue` off (no disk check) and on (roomy disk and tight disk).
    #[test]
    fn the_gate_queue_respects_its_own_limit_with_the_disk_queue_off_and_on() {
        let _q = queue_test_lock();
        let idle_by = std::time::Instant::now() + Duration::from_secs(30);
        while (gates_running() > 0 || gate_queue().waiting() > 0) && std::time::Instant::now() < idle_by {
            std::thread::sleep(Duration::from_millis(20));
        }
        set_gate_slots(1);
        assert_eq!(gate_slots(), 1);
        assert_eq!(peak_of(3, None, 1), 1, "limit 1, disk queue off");
        assert_eq!(peak_of(3, Some(100), 1), 1, "limit 1, disk queue on with room for many");
        set_gate_slots(2);
        assert_eq!(peak_of(3, None, 2), 2, "limit 2, disk queue off");
        assert_eq!(peak_of(3, Some(100), 2), 2, "limit 2, disk queue on, roomy disk: the limit is the cap");
        assert_eq!(peak_of(3, Some(12), 1), 1, "limit 2, disk queue on, tight disk (under 2x the estimate): ADR 0088 serialises");
        set_gate_slots(2);
        assert_eq!(DEFAULT_GATE_SLOTS, 1, "production default stays 1 until the disk is measured");
    }

    #[test]
    fn with_room_for_two_estimates_two_gates_overlap() {
        use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
        use std::sync::Arc;
        const GB: u64 = 1 << 30;
        let _q = queue_test_lock();
        // A gate of another test in this binary (one that does not take the queue lock) can hold a slot; wait for an idle queue so both
        // slots are ours (seen in an integrate gate run: peak 1).
        let idle_by = std::time::Instant::now() + Duration::from_secs(30);
        while (gates_running() > 0 || gate_queue().waiting() > 0) && std::time::Instant::now() < idle_by {
            std::thread::sleep(Duration::from_millis(20));
        }
        let free = Arc::new(AtomicU64::new(40 * GB));
        let (now, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let rxs: Vec<_> = (0..2)
            .map(|_| {
                let (now, peak) = (now.clone(), peak.clone());
                run_in_gate_slot_disk(None, Some(fake_disk(&free, 8 * GB, 2 * GB, None)), || {}, move || {
                    let n = now.fetch_add(1, SeqCst) + 1;
                    peak.fetch_max(n, SeqCst);
                    let until = std::time::Instant::now() + Duration::from_secs(10);
                    while peak.load(SeqCst) < 2 && std::time::Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    now.fetch_sub(1, SeqCst);
                })
            })
            .collect();
        for rx in rxs {
            futures::executor::block_on(rx).unwrap();
        }
        assert_eq!(peak.load(SeqCst), 2);
    }

    /// Card #663: the gate behind the head of the line sleeps with no timeout; when the head takes its slot the next one must be woken,
    /// not left until the head finishes. Here the head holds its slot for the whole test and the second gate must still start.
    #[test]
    fn the_gate_behind_the_head_starts_when_the_head_takes_its_slot_not_when_it_ends() {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        use std::sync::Arc;
        let _q = queue_test_lock();
        let idle_by = std::time::Instant::now() + Duration::from_secs(30);
        while (gates_running() > 0 || gate_queue().waiting() > 0) && std::time::Instant::now() < idle_by {
            std::thread::sleep(Duration::from_millis(20));
        }
        // A stands in for the head of the line: it has its ticket but has not taken a slot yet.
        let head = gate_queue().enqueue();
        let (queued, ran) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (q2, r2) = (queued.clone(), ran.clone());
        let rx = run_in_gate_slot(move || q2.store(true, SeqCst), move || r2.store(true, SeqCst));
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while !queued.load(SeqCst) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        // Let it reach its sleep on the condvar, then the head takes its slot (and keeps it).
        std::thread::sleep(Duration::from_millis(200));
        assert!(take_slot(&mut gate_queue(), head));
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while !ran.load(SeqCst) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let started = ran.load(SeqCst);
        // Give the head's slot back so the second gate can end even when the assertion below is about to fail.
        gate_queue().finish();
        GATE_QUEUE.1.notify_all();
        futures::executor::block_on(rx).unwrap();
        assert!(started, "the second gate started while the head still held its slot");
    }

    #[test]
    fn a_gate_that_hit_enospc_runs_again_only_after_the_disk_has_room() {
        use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
        use std::sync::Arc;
        const GB: u64 = 1 << 30;
        let _q = queue_test_lock();
        let free = Arc::new(AtomicU64::new(10 * GB));
        // First run: the disk fills in the middle and the gate reports ENOSPC.
        let f = free.clone();
        let first = run_in_gate_slot_disk(None, Some(fake_disk(&free, 8 * GB, 2 * GB, None)), || {}, move || {
            f.store(GB / 10, SeqCst);
            (false, format!("{NO_SPACE}: 0.1 GB livres (gates: x)"))
        });
        let (ok, out) = futures::executor::block_on(first).unwrap();
        assert!(!ok && is_no_space(&out));
        assert_eq!(judge_gate_result(777_001, ok, &out), GateVerdict::NoSpace);
        assert_eq!(super::super::gate_disk::no_space_route(true), super::super::gate_disk::NoSpaceRoute::BackToQueue);
        // The requeued run (what the card's NoSpace arm starts) waits: 0.1 GB free.
        let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let r = ran.clone();
        let again = run_in_gate_slot_disk(None, Some(fake_disk(&free, 8 * GB, 2 * GB, None)), || {}, move || r.store(true, SeqCst));
        std::thread::sleep(Duration::from_millis(150));
        assert!(!ran.load(SeqCst), "no room: it waits instead of failing again");
        free.store(20 * GB, SeqCst);
        futures::executor::block_on(again).unwrap();
        assert!(ran.load(SeqCst));
    }

    #[test]
    fn gates_follow_the_build_tool() {
        let d = moe_tmp::TempPath::new("moe-gates", "");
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
        let d = moe_tmp::TempPath::new("moe-gates-override", "");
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
        let d = moe_tmp::TempPath::new("moe-gates-timeout", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        // A grandchild keeps the pipe open, like cargo does when only the shell is killed.
        #[cfg(unix)]
        let cfg = "gates = 'sleep 30 & sleep 30'";
        #[cfg(windows)]
        let cfg = "gates = 'start /B ping.exe -n 30 127.0.0.1 & ping.exe -n 30 127.0.0.1'";
        std::fs::write(d.join(".moe/worktree.toml"), cfg).unwrap();
        let t = std::time::Instant::now();
        let (ok, out) = run_gates_within(&d, &GateConfig { cmd: gates_cmd(&d), timeout: Duration::from_secs(1), plan: None, phase: GatePhase::Card, extra_env: vec![], host: None });
        assert!(!ok && out.contains("timed out"), "{out}");
        assert!(t.elapsed() < Duration::from_secs(10), "the join must not wait for the grandchild");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn gates_timeout_is_independent_of_script_timeout() {
        let d = moe_tmp::TempPath::new("moe-gates-to-cfg", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join(".moe/worktree.toml"), "timeout = 5\n").unwrap();
        assert_eq!(gates_timeout(&d), Duration::from_mins(20), "script timeout must not shrink gates");
        std::fs::write(d.join(".moe/worktree.toml"), "timeout = 5\ngates_timeout = 90\n").unwrap();
        assert_eq!(gates_timeout(&d), Duration::from_secs(90));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn integrate_target_is_cloned_once_from_the_checkout_target() {
        let d = moe_tmp::TempPath::new("moe-warm-int", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("target/debug")).unwrap();
        std::fs::write(d.join("target/debug/built"), "x").unwrap();
        std::fs::create_dir_all(d.join("target/debug/.fingerprint")).unwrap();
        std::fs::create_dir_all(d.join("target/debug/incremental/x")).unwrap();
        let to = d.join("int/target");
        warm_integrate_target(&d.join("target"), &to);
        assert!(to.join("debug/built").is_file(), "cloned");
        let mtime = |p: PathBuf| std::fs::metadata(p).unwrap().modified().unwrap();
        assert_eq!(mtime(d.join("target/debug/built")), mtime(to.join("debug/built")), "mtimes are kept, so fingerprints hold");
        assert!(!to.join("debug/incremental").exists(), "the cloned incremental cache is dropped");
        std::fs::write(d.join("target/debug/later"), "y").unwrap();
        warm_integrate_target(&d.join("target"), &to);
        assert!(!to.join("debug/later").exists(), "an existing integrate target is left alone");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cargo_worker_env_applies_only_to_cargo_dirs() {
        let d = moe_tmp::TempPath::new("moe-cargo-env", "");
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
    fn sccache_false_in_the_worktree_toml_keeps_the_wrapper_out_of_the_env_and_the_rest_in() {
        let d = moe_tmp::TempPath::new("moe-cargo-env-off", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        std::fs::write(d.join(".moe/worktree.toml"), "sccache = false\n").unwrap();
        let env = cargo_worker_env(&d);
        assert!(env.iter().all(|(k, _)| *k != "RUSTC_WRAPPER" && *k != "SCCACHE_CACHE_SIZE"));
        assert!(env.iter().any(|(k, v)| *k == "CARGO_INCREMENTAL" && v == "0"));
        assert!(sccache_for(&d).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn integrate_gates_get_a_private_target_dir_only_for_cargo_projects() {
        let d = moe_tmp::TempPath::new("moe-integrate-env", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(integrate_env(&d).iter().all(|(k, _)| *k != "CARGO_TARGET_DIR"));
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        let env = integrate_env(&d);
        let target = env.iter().find(|(k, _)| *k == "CARGO_TARGET_DIR").map(|(_, v)| PathBuf::from(v)).unwrap();
        assert!(env.contains(&("CARGO_BUILD_BUILD_DIR", target.display().to_string())), "the intermediates stay in it too: {env:?}");
        assert_eq!(target, crate::orchestra::integrate_target_dir(&d));
        assert!(!target.starts_with(&d), "never inside the checkout: bundle.sh and user cargo keep target/");
        assert!(env.iter().any(|(k, v)| *k == "CARGO_PROFILE_DEV_DEBUG" && v == "0"), "debug=0 as in ADR 0036");
        assert!(cargo_worker_env(&d).iter().all(|(k, _)| *k != "CARGO_TARGET_DIR"), "worker/validating gates keep their own target/");
        let _ = std::fs::remove_dir_all(&target);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[cfg(unix)] // the gate line is sh syntax (`;`, `exit`)
    fn a_full_disk_is_told_apart_from_a_code_failure() {
        assert!(ran_out_of_space("error: failed to write: No space left on device (os error 28)"));
        assert!(!ran_out_of_space("error[E0308]: mismatched types"));
        let d = moe_tmp::TempPath::new("moe-gates-enospc", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join(".moe/worktree.toml"), "gates = 'echo No space left on device; exit 1'").unwrap();
        let (ok, out) = run_gates_within(&d, &GateConfig { cmd: gates_cmd(&d), timeout: Duration::from_secs(10), plan: None, phase: GatePhase::Card, extra_env: vec![], host: None });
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
        let d = moe_tmp::TempPath::new("moe-heal-cfg", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        assert_eq!(max_heal_attempts(&d), DEFAULT_MAX_HEAL_ATTEMPTS);
        std::fs::write(d.join(".moe/worktree.toml"), "max_heal_attempts = 99\n").unwrap();
        assert_eq!(max_heal_attempts(&d), 10);
        std::fs::write(d.join(".moe/worktree.toml"), "max_heal_attempts = 0\n").unwrap();
        assert_eq!(max_heal_attempts(&d), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn tmp(name: &str) -> moe_tmp::TempPath {
        moe_tmp::TempPath::dir(&format!("moe-{name}"))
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
        assert_eq!(cfg.timeout, Duration::from_mins(20));
    }

    // --- card #480: a gate that outlives its timeout is killed with its whole tree ---

    #[cfg(unix)]
    fn alive(pid: i32) -> bool {
        // SAFETY-free probe through the shell: `kill -0` succeeds only for a live process.
        std::process::Command::new("kill").args(["-0", &pid.to_string()]).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
    }

    #[cfg(unix)]
    #[test]
    fn a_gate_that_sleeps_past_the_timeout_is_killed_with_its_child_and_frees_the_slot() {
        let _q = queue_test_lock();
        let d = moe_tmp::TempPath::new("moe-gates-480", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let pidfile = d.join("child.pid");
        // The shell records the pid of a long sleeper it started, then waits on it.
        let cmd = format!("sh -c 'echo $$ > {}; sleep 300' & wait", pidfile.display());
        let dir = d.to_path_buf();
        let rx = run_in_gate_slot(|| {}, move || run_gates_with(&dir, &GateConfig { cmd: Some(cmd), timeout: Duration::from_secs(5), plan: None, phase: GatePhase::Card, extra_env: vec![], host: None }, vec![], None));
        let started = std::time::Instant::now();
        let (ok, out) = futures::executor::block_on(rx).unwrap();
        assert!(!ok && is_timeout(&out) && out.contains("(killed)"), "{out}");
        assert!(out.starts_with("gates timed out after 5 s (killed)"), "{out}");
        assert!(started.elapsed() < Duration::from_secs(30));
        let pid: i32 = std::fs::read_to_string(&pidfile).unwrap().trim().parse().unwrap();
        // The kill is sent; how fast the system reaps the child depends on its load, so wait for it instead of one fixed sleep.
        let gone_by = std::time::Instant::now() + Duration::from_secs(10);
        while alive(pid) && std::time::Instant::now() < gone_by {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(!alive(pid), "the child of the gate shell must be gone");
        assert!(last_command_of(&out).is_some(), "the notice names what was running: {out}");
        // The slot is free: another job gets it at once.
        let t = std::time::Instant::now();
        futures::executor::block_on(run_in_gate_slot(|| {}, || ())).unwrap();
        assert!(t.elapsed() < Duration::from_secs(30));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_timeout_does_not_use_an_auto_heal_attempt_and_two_in_a_row_are_infrastructure() {
        let db = moe_db::Db::memory().unwrap();
        let id = db.add_card(&moe_db::NewCard { project: "p".into(), title: "t".into(), ..Default::default() }).unwrap();
        let timeout = format!("{TIMED_OUT} 1200 s (killed)\n$ x\nlast command: sccache rustc -vV");
        // What the shell does: only CodeFailed bumps.
        let apply = |v: &GateVerdict| if *v == GateVerdict::CodeFailed { db.bump_heal_attempts(id).unwrap(); };
        let first = judge_gate_result(id, false, &timeout);
        assert_eq!(first, GateVerdict::Requeue);
        apply(&first);
        let second = judge_gate_result(id, false, &timeout);
        assert_eq!(second, GateVerdict::StuckInfra { last_command: Some("sccache rustc -vV".into()) });
        apply(&second);
        assert_eq!(db.card(id).unwrap().heal_attempts, 0, "timeouts never count as a code failure");
        assert!(stuck_infra_notice(id, Some("sccache rustc -vV")).contains("sccache rustc -vV"));
        // A code failure still counts, and a pass in between clears the streak.
        let failed = judge_gate_result(id, false, "error[E0308]");
        assert_eq!(failed, GateVerdict::CodeFailed);
        apply(&failed);
        assert_eq!(db.card(id).unwrap().heal_attempts, 1);
        assert_eq!(judge_gate_result(id, false, &timeout), GateVerdict::Requeue);
        assert_eq!(judge_gate_result(id, true, "ok"), GateVerdict::Pass);
        assert_eq!(judge_gate_result(id, false, &timeout), GateVerdict::Requeue, "the streak was cleared by the pass");
        assert_eq!(judge_gate_result(id, false, &format!("{NO_SPACE}: 1 GB")), GateVerdict::NoSpace);
    }

    #[test]
    fn deepest_command_picks_the_newest_leaf_under_the_root() {
        let t = |p: u32, pp: u32, st: u64, c: &str| (p, pp, st, c.to_string());
        let table = [t(1, 0, 1, "launchd"), t(10, 1, 5, "sh gate"), t(11, 10, 6, "cargo build"), t(12, 11, 7, "sccache rustc -vV"), t(20, 1, 9, "unrelated")];
        assert_eq!(deepest_command(&table, 10).as_deref(), Some("sccache rustc -vV"));
        assert_eq!(deepest_command(&table, 12), None);
    }

    #[test]
    fn slot_wait_limit_is_the_timeout_times_a_configurable_factor() {
        let d = moe_tmp::TempPath::new("moe-slotwait", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        assert_eq!(slot_wait_limit(&d), Duration::from_mins(30));
        std::fs::write(d.join(".moe/worktree.toml"), "gates_timeout = 100\ngate_slot_wait_factor = 3.0\n").unwrap();
        assert_eq!(slot_wait_limit(&d), Duration::from_mins(5));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_wait_past_the_limit_raises_the_stuck_callback_once_and_still_runs() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        use std::sync::Arc;
        let _q = queue_test_lock();
        // Fill both slots (held until released), then queue a watched job whose limit is short.
        let (release, held) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let holders: Vec<_> = (0..TEST_SLOTS)
            .map(|_| {
                let (release, held) = (release.clone(), held.clone());
                run_in_gate_slot(|| {}, move || {
                    held.fetch_add(1, SeqCst);
                    let until = std::time::Instant::now() + Duration::from_secs(30);
                    while !release.load(SeqCst) && std::time::Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                })
            })
            .collect();
        while held.load(SeqCst) < TEST_SLOTS {
            std::thread::sleep(Duration::from_millis(10));
        }
        let stuck = Arc::new(AtomicUsize::new(0));
        let s = stuck.clone();
        let rx = run_in_gate_slot_watched(Some((Duration::from_millis(150), Box::new(move || { s.fetch_add(1, SeqCst); }))), || {}, || 7);
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while stuck.load(SeqCst) == 0 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        release.store(true, SeqCst);
        assert_eq!(futures::executor::block_on(rx).unwrap(), 7);
        assert_eq!(stuck.load(SeqCst), 1);
        for h in holders {
            futures::executor::block_on(h).unwrap();
        }
    }

    /// Card #710: the flaky `a_second_launch_resume_does_nothing`. The result of a gate was sent before its slot was released, so a test (or
    /// the Host) that had the result could start the next gate while this one still held a slot; with the other slot busy too, that gate
    /// logged "waiting for a gate slot" on its card and two runs of the same scenario no longer compared equal. The result is delivered
    /// only after the slot is free.
    #[test]
    fn a_gate_result_is_delivered_after_its_slot_is_released() {
        let _q = queue_test_lock();
        let slot = acquire_gate_slot(crate::task_queue::Priority::Gate, || {}, None, None);
        assert_eq!(gates_running(), 1, "the slot is held while the gate runs");
        let mut running_when_delivered = None;
        deliver_after_release(slot, 7, |out| {
            assert_eq!(out, 7);
            running_when_delivered = Some(gates_running());
        });
        assert_eq!(running_when_delivered, Some(0), "whoever gets the result finds the slot free");
    }

    // --- card #736 (ADR 0105): the integrate gate is a phase of its own and always the whole suite ---

    fn staged_root(name: &str, toml: &str) -> moe_tmp::TempPath {
        let root = tmp(name);
        std::fs::create_dir_all(root.join(".moe")).unwrap();
        std::fs::write(root.join(".moe/worktree.toml"), toml).unwrap();
        root
    }

    fn plan_text(cfg: &GateConfig) -> String {
        cfg.plan.as_ref().map_or_default(super::super::gate_plan::GatePlan::describe)
    }

    #[test]
    fn an_integrate_takes_integrate_gate_steps_and_a_card_takes_gate_steps() {
        let root = staged_root("gates-phase", "gate_steps_on = true\ngate_steps = [[\"card: echo card\"]]\nintegrate_gate_steps = [[\"full: echo full\"]]\n");
        let card = GateConfig::read(&root, &root);
        let integrate = GateConfig::read_integrate(&root, &root);
        assert!(plan_text(&card).contains("card") && !plan_text(&card).contains("full"), "{}", plan_text(&card));
        assert!(plan_text(&integrate).contains("full") && !plan_text(&integrate).contains("card"), "{}", plan_text(&integrate));
        assert_eq!((card.phase, integrate.phase), (GatePhase::Card, GatePhase::Integrate));
    }

    #[test]
    fn an_integrate_without_its_own_steps_uses_gate_steps_but_still_in_the_integrate_phase() {
        let root = staged_root("gates-phase-shared", "gate_steps_on = true\ngate_steps = [[\"one: echo $MOE_GATE_PHASE\"]]\n");
        let cfg = GateConfig::read_integrate(&root, &root);
        assert!(plan_text(&cfg).contains("one"));
        assert_eq!(cfg.phase, GatePhase::Integrate);
    }

    #[cfg(unix)]
    /// The vendored OpenSSL of an integrate got the fifo with macOS's make 3.81, which stops on it (2026-12-22, card #977).
    #[test]
    fn a_gate_that_gets_the_jobserver_finds_a_make_that_takes_it() {
        let d = moe_tmp::TempPath::dir("moe-gate-make");
        std::fs::write(d.join("Makefile"), "all:\n\t@echo made\n").unwrap();
        // As cargo hands it to a build script: the old make ignores --jobserver-auth and stops on --jobserver-fds.
        let cmd = "test -z \"$CARGO_MAKEFLAGS\" || { A=\"${CARGO_MAKEFLAGS##*=}\"; MAKEFLAGS=\"-j --jobserver-fds=$A --jobserver-auth=$A\" make; }";
        let (ok, out) = run_gates_within(&d, &GateConfig { cmd: Some(cmd.into()), timeout: Duration::from_secs(30), plan: None, phase: GatePhase::Integrate, extra_env: vec![], host: None });
        assert!(ok, "{out}");
        assert_eq!(out.contains("made"), crate::jobserver::ensure().is_some(), "{out}");
    }

    #[test]
    fn the_gate_command_sees_its_phase() {
        let d = tmp("gates-phase-env");
        for (phase, want) in [(GatePhase::Card, "card"), (GatePhase::Integrate, "integrate")] {
            let cfg = GateConfig { cmd: Some(if cfg!(windows) { "echo phase=%MOE_GATE_PHASE%" } else { "echo phase=$MOE_GATE_PHASE" }.into()), timeout: Duration::from_secs(10), plan: None, phase, extra_env: vec![], host: None };
            let (ok, out) = run_gates_with(&d, &cfg, vec![], None);
            assert!(ok && out.contains(&format!("phase={want}")), "{out}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_gate_that_ran_a_subset_leaves_the_partial_mark_in_its_result() {
        let d = tmp("gates-partial");
        let run = |echo: &str| {
            let cfg = GateConfig { cmd: Some(format!("echo '{echo}'")), timeout: Duration::from_secs(10), plan: None, phase: GatePhase::Card, extra_env: vec![], host: None };
            run_gates_with(&d, &cfg, vec![], None)
        };
        let (ok, out) = run("[gate-card] phase=card mode=subset step=test  affected: moe-ui");
        assert!(ok && out.contains(super::super::gate_plan::PARTIAL_MARK), "{out}");
        let (ok, out) = run("[gate-card] phase=card mode=full step=test (Cargo.lock is outside every crate) affected: all");
        assert!(ok && !out.contains(super::super::gate_plan::PARTIAL_MARK), "{out}");
    }

    /// The project's real file: the integrate plan is the whole workspace (no diff-limited script), and the card plan goes through the script.
    #[test]
    fn this_projects_integrate_gate_runs_the_whole_suite() {
        let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.moe/worktree.toml")).unwrap();
        let s = crate::orchestra::parse_worktree_scripts(&text).unwrap();
        let integrate = super::super::gate_plan::parse(&s.integrate_gate_steps.expect("integrate_gate_steps is set")).unwrap().script();
        for must in ["--target wasm32-unknown-unknown", "check-linux.sh", "--workspace --profile full", "cargo build --workspace --bins"] {
            assert!(integrate.contains(must), "the integrate gate lost `{must}`");
        }
        assert!(!integrate.contains("gate-card.sh") && !integrate.contains("rdeps"), "the integrate gate must not depend on the diff");
        let card = super::super::gate_plan::parse(&s.gate_steps.unwrap()).unwrap().script();
        assert!(card.contains("gate-card.sh"));
        // Card #972: clippy runs once before a push, not in a gate.
        assert!(!integrate.contains("clippy") && !card.contains("clippy"));
        // Card #838: the cache wraps the same whole-suite command and leaves the plain one as the fallback.
        assert!(integrate.contains("test-cache.py -- cargo nextest run --workspace --profile full"), "the integrate's nextest step goes through the cache");
    }

    #[test]
    fn the_cache_dir_is_per_project_under_the_data_dir_and_the_setting_turns_it_off() {
        let data = Path::new("/data/Moe");
        let a = cache_env(Path::new("/p/one/moe"), data);
        let b = cache_env(Path::new("/p/two/moe"), data);
        assert_ne!(a[0].1, b[0].1, "two projects with the same folder name get their own directory");
        assert!(a[0].1.starts_with(&data.join("gate-cache").join("moe-").display().to_string()), "{}", a[0].1);
        assert_eq!(a.len(), 1, "on by default");
        let root = staged_root("gates-cache-off", "gate_test_cache = false\n");
        assert!(cache_env(&root, data).contains(&("MOE_GATE_NO_CACHE", "1".into())));
        let root = staged_root("gates-cache-on", "gate_test_cache = true\n");
        assert_eq!(cache_env(&root, data).len(), 1);
    }
}
