//! Disk-aware admission of gate runs (ADR 0088, card #629).
//!
//! Behind `gate_disk_queue = true` in the project's `.moe/worktree.toml` (default off: today's behaviour). A gate starts
//! only when the disk holds its estimated cost plus `min_free_gb`; below twice the estimate gates run one at a time;
//! a gate that still hits ENOSPC goes back to the gate queue instead of `needs_you`. Pure decisions here, no I/O except
//! the default `free` probe, so a fake disk tests them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::Duration;

use super::{autopilot, worktree_scripts};

/// What a gate is assumed to need when the project has none measured yet.
pub const DEFAULT_GATE_BYTES: u64 = 8 << 30;
/// Measured costs are kept inside this range (a tiny gate must not admit a crowd; a huge one must not wait forever).
const MIN_GATE_BYTES: u64 = 1 << 30;
const MAX_GATE_BYTES: u64 = 16 << 30;
/// How often a gate waiting for disk looks at the disk again.
pub const DISK_POLL: Duration = Duration::from_secs(10);
/// The urgent target sweep runs at most this often on behalf of waiting gates.
const SWEEP_EVERY_SECS: u64 = 120;

/// Whether the project opted in (read from the project root, never a worker's worktree).
pub fn queue_enabled(root: &Path) -> bool {
    worktree_scripts(root).and_then(|s| s.gate_disk_queue).unwrap_or(false)
}

/// Where a gate that stopped for a full disk goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoSpaceRoute {
    /// Earlier behaviour: `needs_you`, a person frees disk and moves the card back.
    NeedsYou,
    /// Back to the gate queue, still validating; it waits for disk there.
    BackToQueue,
}

pub fn no_space_route(enabled: bool) -> NoSpaceRoute {
    if enabled { NoSpaceRoute::BackToQueue } else { NoSpaceRoute::NeedsYou }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Go,
    /// Less than `estimate + min_free` is free.
    WaitDisk { free: u64, need: u64 },
    /// Under twice the estimate: another gate is running and this one waits for it.
    WaitSerial,
}

/// Decides whether a gate may start. `free` None (the disk cannot be read) never blocks, like every other disk check.
pub fn admission(free: Option<u64>, estimate: u64, min_free: u64, running: usize) -> Admission {
    let Some(free) = free else { return Admission::Go };
    let need = estimate.saturating_add(min_free);
    if free < need {
        Admission::WaitDisk { free, need }
    } else if running > 0 && free < estimate.saturating_mul(2) {
        Admission::WaitSerial
    } else {
        Admission::Go
    }
}

/// Disk reservation of a worker's heavy task (card #1087): (bytes per task, floor) from the `.moe/worktree.toml` found at or
/// above `dir`. None (the default) reserves nothing.
pub fn task_reservation(dir: &Path) -> Option<(u64, u64)> {
    let s = dir.ancestors().find_map(worktree_scripts)?;
    Some((s.task_disk_gb?.saturating_mul(1 << 30), s.min_free_gb.unwrap_or(2).saturating_mul(1 << 30)))
}

/// Whether a task may take a slot while `held` others run: the floor plus one reservation for each of them and for itself must
/// be free. No reservation or an unreadable disk never blocks. `free` is only asked when there is a reservation.
pub fn admit_task(reservation: Option<(u64, u64)>, held: usize, free: impl FnOnce() -> Option<u64>) -> Result<(), crate::task_queue::Refusal> {
    let Some((per_task, floor)) = reservation else { return Ok(()) };
    let need = per_task.saturating_mul(held as u64 + 1).saturating_add(floor);
    match free() {
        Some(free) if free < need => Err(crate::task_queue::Refusal::Disk { free, need }),
        _ => Ok(()),
    }
}

/// What a gate thread needs to wait for disk. `free` is the probe (a fake in tests).
pub struct DiskCheck {
    pub free: Box<dyn Fn() -> Option<u64> + Send>,
    pub estimate: u64,
    pub min_free: u64,
    pub poll: Duration,
    /// Runs once, the first time the gate has to wait for disk: (free, need).
    pub on_wait: Option<Box<dyn FnOnce(u64, u64) + Send>>,
    /// True when the card left validating: the run is admitted at once (it then ends without running) so it frees its place in line.
    pub cancelled: Option<Box<dyn Fn() -> bool + Send>>,
}

impl DiskCheck {
    /// The real probe: the smaller of the checkout's and Moe's data volume (the gate builds in a worktree under the latter).
    pub fn real(project: &Path, on_wait: impl FnOnce(u64, u64) + Send + 'static) -> Self {
        let p = project.to_path_buf();
        Self { free: Box::new(move || autopilot::integrate_free_bytes(&p)), estimate: gate_estimate(project), min_free: autopilot::min_free_bytes(project), poll: DISK_POLL, on_wait: Some(Box::new(on_wait)), cancelled: None }
    }

    pub fn admit(&self, running: usize) -> Admission {
        if self.cancelled.as_ref().is_some_and(|c| c()) {
            return Admission::Go;
        }
        admission((self.free)(), self.estimate, self.min_free, running)
    }
}

static WAITING_FOR_DISK: AtomicUsize = AtomicUsize::new(0);

/// Held while a gate waits for disk; counts it for the sweep trigger.
pub struct DiskWaitMark;

impl DiskWaitMark {
    pub fn new() -> Self {
        WAITING_FOR_DISK.fetch_add(1, SeqCst);
        Self
    }
}

impl Default for DiskWaitMark {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DiskWaitMark {
    fn drop(&mut self) {
        WAITING_FOR_DISK.fetch_sub(1, SeqCst);
    }
}

/// The latest (free, need) a waiting gate saw; read by the stuck-slot notice so it names the real cause.
static DISK_WAIT_NOW: Mutex<Option<(u64, u64)>> = Mutex::new(None);

/// Records what the head of the line sees while it waits for disk.
pub fn note_disk_wait(free: u64, need: u64) {
    *DISK_WAIT_NOW.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((free, need));
}

/// (free, need) when some gate is waiting for disk right now, else None.
pub fn disk_wait_now() -> Option<(u64, u64)> {
    if gates_waiting_for_disk() == 0 {
        return None;
    }
    *DISK_WAIT_NOW.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The coordinator notice for a card whose wait for a gate slot passed the limit. With the disk as the cause it says so
/// ("esperando disco: X GiB livres, precisa de Y GiB") and does not blame a leaked slot (card #751).
pub fn stuck_wait_notice(card: i64, limit_min: u64, running: usize, disk: Option<(u64, u64)>) -> String {
    match disk {
        Some((free, need)) => {
            let gib = |b: u64| b as f64 / (1u64 << 30) as f64;
            format!("[moe] gates waiting for disk: card {card_code} has waited {limit_min} min; esperando disco: {:.1} GiB livres, precisa de {:.1} GiB. Free space (or lower min_free_gb); the gates start by themselves. {running} gate(s) hold slots now.", gib(free), gib(need), card_code = crate::store::code_of(card))
        }
        None => format!("[moe] gate slots look stuck: card {card_code} has waited {limit_min} min for a gate slot (limit {limit_min} min); a slot may be held by a process that never ended. {running} gate(s) hold slots now.", card_code = crate::store::code_of(card)),
    }
}

/// Gates queued right now because the disk is too full to start them.
pub fn gates_waiting_for_disk() -> usize {
    WAITING_FOR_DISK.load(SeqCst)
}

static LAST_COST: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);

/// What one gate of `project` needs: the last measured one, else 8 GB.
pub fn gate_estimate(project: &Path) -> u64 {
    LAST_COST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().and_then(|m| m.get(project)).copied().unwrap_or(DEFAULT_GATE_BYTES)
}

/// Remembers the cost a finished gate of `project` really had (in memory: a restart goes back to the default). It falls by half at
/// most, so one warm gate does not hide what a cold one needs.
pub fn record_gate_cost(project: &Path, bytes: u64) {
    let bytes = bytes.clamp(MIN_GATE_BYTES, MAX_GATE_BYTES);
    let mut costs = LAST_COST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let last = costs.get_or_insert_with(HashMap::new).entry(project.to_path_buf()).or_insert(0);
    *last = bytes.max(*last / 2);
}

/// The measure behind [`record_gate_cost`]: the files of the worktree's target written since `start`, when the gate began (ADR 0131).
/// What was there before is already on the disk; a clone keeps its files' old times.
pub fn measure_gate_cost(worktree: &Path, start: std::time::SystemTime) -> u64 {
    fn walk(dir: &Path, start: std::time::SystemTime) -> u64 {
        let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
        rd.flatten()
            .map(|e| match e.metadata() {
                Ok(m) if m.is_dir() => walk(&e.path(), start),
                Ok(m) if m.modified().is_ok_and(|t| t >= start) => m.len(),
                _ => 0,
            })
            .sum()
    }
    walk(&worktree.join("target"), start)
}

/// The note a card shows while its gate waits for disk.
pub fn waiting_for_disk_note(free: u64, need: u64) -> String {
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    format!("esperando disco: {:.1} GB livres, a gate precisa de {:.1} GB (estimativa + min_free_gb); fica na fila e começa sozinha quando houver espaço", gb(free), gb(need))
}

static ENOSPC_NOTICED: Mutex<Option<HashSet<i64>>> = Mutex::new(None);

/// True the first time a card's gate hits ENOSPC (the orchestrator is told once); `forget_card` resets it.
pub fn first_enospc(card: i64) -> bool {
    ENOSPC_NOTICED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(HashSet::new).insert(card)
}

pub fn forget_card(card: i64) {
    super::gate_stuck::forget(card);
    if let Some(s) = ENOSPC_NOTICED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
        s.remove(&card);
    }
}

pub fn enospc_notice(card: i64) -> String {
    format!("[moe] gates of card {card_code} stopped for a full disk; the card stays in validating and its gate went back to the queue (it waits for disk before it starts again, no heal attempt counted). Free disk to speed it up; this notice is sent once per card.", card_code = crate::store::code_of(card))
}

/// Whether the urgent sweep should run now for waiting gates: some wait, and none ran in the last two minutes.
pub fn sweep_due(waiting: usize, last: u64, now: u64) -> bool {
    waiting > 0 && now.saturating_sub(last) >= SWEEP_EVERY_SECS
}

static LAST_SWEEP: AtomicU64 = AtomicU64::new(0);

/// Called by every autopilot tick: while a gate waits for disk, sweeps stale targets now (urgent policy, ADR 0056/0065)
/// instead of waiting for the hourly schedule. Throttled; off the caller's thread.
pub fn sweep_for_waiting_gates(integrate_busy: bool) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let last = LAST_SWEEP.load(SeqCst);
    if !sweep_due(gates_waiting_for_disk(), last, now) || LAST_SWEEP.compare_exchange(last, now, SeqCst, SeqCst).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("moe-gate-sweep".into()).spawn(move || {
        let freed = super::target_sweep::sweep_now(integrate_busy);
        tracing::info!(freed_bytes = freed, "target sweep for gates waiting for disk finished");
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const GB: u64 = 1 << 30;

    #[test]
    fn a_gate_waits_for_the_estimate_plus_min_free() {
        assert_eq!(admission(Some(9 * GB), 8 * GB, 2 * GB, 0), Admission::WaitDisk { free: 9 * GB, need: 10 * GB });
        assert_eq!(admission(Some(10 * GB), 8 * GB, 2 * GB, 0), Admission::Go);
        assert_eq!(admission(None, 8 * GB, 2 * GB, 0), Admission::Go, "an unreadable disk never blocks");
    }

    #[test]
    fn a_worker_task_reserves_disk_only_when_the_project_sets_it() {
        let d = moe_tmp::TempPath::dir("moe-task-reserve");
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::create_dir_all(d.join("crates/a")).unwrap();
        std::fs::write(d.join(".moe/worktree.toml"), "min_free_gb = 3\n").unwrap();
        assert_eq!(task_reservation(&d.join("crates/a")), None, "off by default");
        std::fs::write(d.join(".moe/worktree.toml"), "min_free_gb = 3\ntask_disk_gb = 4\n").unwrap();
        let r = task_reservation(&d.join("crates/a"));
        assert_eq!(r, Some((4 * GB, 3 * GB)));
        assert!(admit_task(r, 0, || Some(7 * GB)).is_ok());
        assert_eq!(admit_task(r, 1, || Some(10 * GB)), Err(crate::task_queue::Refusal::Disk { free: 10 * GB, need: 11 * GB }));
        assert!(admit_task(r, 3, || None).is_ok() && admit_task(None, 3, || Some(0)).is_ok());
    }

    #[test]
    fn below_twice_the_estimate_gates_run_one_at_a_time() {
        assert_eq!(admission(Some(12 * GB), 8 * GB, 2 * GB, 1), Admission::WaitSerial);
        assert_eq!(admission(Some(12 * GB), 8 * GB, 2 * GB, 0), Admission::Go, "the first one still starts");
        assert_eq!(admission(Some(16 * GB), 8 * GB, 2 * GB, 1), Admission::Go, "at twice the estimate they overlap");
    }

    #[test]
    fn the_estimate_is_the_last_measured_gate_or_8_gb_and_stays_in_range() {
        let p = Path::new("/nonexistent/gate-disk-estimate");
        assert_eq!(gate_estimate(p), DEFAULT_GATE_BYTES);
        record_gate_cost(p, 3 * GB);
        assert_eq!(gate_estimate(p), 3 * GB);
        record_gate_cost(p, 5);
        assert_eq!(gate_estimate(p), 3 * GB / 2, "one warm gate only halves it");
        record_gate_cost(p, 5);
        assert_eq!(gate_estimate(p), GB);
        record_gate_cost(p, 100 * GB);
        assert_eq!(gate_estimate(p), 16 * GB);
    }

    #[test]
    fn the_enospc_notice_goes_once_per_card() {
        assert!(first_enospc(990_001));
        assert!(!first_enospc(990_001));
        forget_card(990_001);
        assert!(first_enospc(990_001));
        forget_card(990_001);
    }

    #[test]
    fn the_sweep_runs_for_waiting_gates_without_waiting_for_the_hour() {
        assert!(!sweep_due(0, 0, 10_000), "nobody waits: the hourly schedule rules");
        assert!(sweep_due(1, 0, 10_000));
        assert!(!sweep_due(1, 9_950, 10_000), "throttled");
        assert!(sweep_due(2, 9_800, 10_000));
    }

    #[test]
    fn a_full_disk_in_the_middle_goes_back_to_the_queue_only_when_the_project_opted_in() {
        assert_eq!(no_space_route(false), NoSpaceRoute::NeedsYou, "the default keeps today's behaviour");
        assert_eq!(no_space_route(true), NoSpaceRoute::BackToQueue);
        let d = moe_tmp::TempPath::dir("moe-gate-disk-setting");
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        assert!(!queue_enabled(&d), "no file: off");
        std::fs::write(d.join(".moe/worktree.toml"), "min_free_gb = 0\n").unwrap();
        assert!(!queue_enabled(&d), "file without the key: off");
        std::fs::write(d.join(".moe/worktree.toml"), "gate_disk_queue = true\n").unwrap();
        assert!(queue_enabled(&d));
    }

    /// Card #1013: the whole target counted as the cost of every gate, and gates waited for disk they did not need.
    #[test]
    fn a_gate_costs_what_it_wrote_and_not_what_was_there() {
        let d = moe_tmp::TempPath::dir("moe-gate-cost");
        let put = |f: &str, n: usize, at: std::time::SystemTime| {
            let p = d.join("target").join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, vec![0; n]).unwrap();
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(at).unwrap();
        };
        let start = std::time::SystemTime::now();
        put("debug/build/old", 5000, start - Duration::from_secs(60));
        assert_eq!(measure_gate_cost(&d, start), 0, "a warm target costs nothing");
        put("debug/build/a/new", 300, start + Duration::from_secs(1));
        put("debug/bin", 40, start);
        assert_eq!(measure_gate_cost(&d, start), 340);
    }

    #[test]
    fn the_stuck_notice_names_the_disk_and_not_a_leaked_slot() {
        let gib = 1u64 << 30;
        let t = stuck_wait_notice(7, 60, 0, Some((3 * gib, 10 * gib)));
        assert!(t.contains("esperando disco: 3.0 GiB livres, precisa de 10.0 GiB"), "{t}");
        assert!(!t.contains("never ended") && !t.contains("stuck"), "{t}");
        let t = stuck_wait_notice(7, 60, 1, None);
        assert!(t.contains("slot may be held by a process that never ended"), "{t}");
    }

    #[test]
    fn the_card_note_says_why_it_waits() {
        let n = waiting_for_disk_note(3 * GB, 10 * GB);
        assert!(n.starts_with("esperando disco"), "{n}");
        assert!(n.contains("3.0 GB livres") && n.contains("10.0 GB"), "{n}");
    }
}
