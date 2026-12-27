//! Machine-wide task queues shared by every process of the user (card #822, ADR 0114): Moe's gates, integrates and bundle, and the
//! `cargo` shim the workers run. A queue is a directory named after it under [`base`]; it holds
//!
//! - `slot-<i>`: one file per slot. A task holds a slot by an exclusive `flock` on its file. The kernel drops the lock when the last
//!   descriptor closes, so a process that dies (SIGKILL, a crash, the agent's tool timeout) never leaks a slot.
//! - `wait/<prio>-<nanos>-<pid>-<seq>`: one file per waiting task, locked by its owner while it waits. The line is the names in order:
//!   priority first (0 goes first), then arrival. An entry whose lock can be taken by someone else belongs to a dead process and is removed.
//! - `cap`: how many slots the queue has (written by Moe from its settings; a reader that finds none uses its own default).
//!
//! Only the head of the line may take a slot, and only when the caller's admission says yes (the heavy queue asks the machine's load and
//! free RAM). The heavy queue is [`HEAVY`]; other queues (card #824: lint, build, test, deploy...) use the same API with their own name.
//!
//! The API: [`Queue::named`] / [`Queue::at`], [`Queue::enqueue`] (a [`Waiter`]), [`Waiter::place`], [`Waiter::try_take`] /
//! [`Waiter::wait`] (a [`Slot`]), cancel by dropping the waiter, [`Queue::line`] to show the line, [`Queue::held`] for the running count.

use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The queue of heavy tasks: cargo build, clippy and test of workers, card gates, integrate gates and the bundle.
pub const HEAVY: &str = "heavy";

/// Who goes first in a queue (lower first). The heavy queue: integrate and bundle, then card gates, then worker builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    Integrate = 0,
    Gate = 1,
    Worker = 2,
}

impl Priority {
    const fn code(self) -> u8 {
        self as u8
    }

    fn from_code(c: u8) -> Self {
        match c {
            0 => Self::Integrate,
            1 => Self::Gate,
            _ => Self::Worker,
        }
    }
}

/// The directory every queue lives in: the user's temp dir (`$TMPDIR` on macOS), never a path with whitespace (the jobserver fifo
/// lives here too, and cargo splits its path on spaces). Tests get one directory per test binary.
pub fn base() -> PathBuf {
    #[cfg(any(test, feature = "test-support"))]
    let name = format!("moe-queues-test-{}", std::process::id());
    #[cfg(not(any(test, feature = "test-support")))]
    let name = format!("moe-queues-{}", user_id());
    let tmp = std::env::temp_dir();
    let tmp = if tmp.to_string_lossy().chars().any(char::is_whitespace) { PathBuf::from("/tmp") } else { tmp };
    let dir = tmp.join(name);
    // The number of a process comes back: what a test of another day left under it is not this one's.
    #[cfg(any(test, feature = "test-support"))]
    {
        static FRESH: std::sync::Once = std::sync::Once::new();
        FRESH.call_once(|| {
            let _ = std::fs::remove_dir_all(&dir);
        });
    }
    dir
}

/// Creates `dir` (the [`base`]) as a private directory of this user, or checks that the one already there is: a real directory, not a
/// link, owned by us; one of ours that is open to group or others is closed to 0700. On Linux `/tmp` is shared, and the shim directory under it holds the `cargo`
/// that workers run, so a directory another user planted first is refused instead of trusted.
pub fn ensure_private(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _};
        match std::fs::DirBuilder::new().mode(0o700).create(dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        let m = std::fs::symlink_metadata(dir)?;
        // SAFETY: getuid has no preconditions and cannot fail.
        #[allow(unsafe_code)]
        let me = unsafe { libc::getuid() };
        if !m.is_dir() || m.uid() != me {
            tracing::warn!(dir = %dir.display(), uid = m.uid(), "the queue directory is not ours; refusing it");
            return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("{} is not a directory of this user", dir.display())));
        }
        if m.mode() & 0o077 != 0 {
            // Ours but open to others (an earlier Moe made it with the umask): close it.
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(dir)?;
    Ok(())
}

/// [`ensure_private`] on the parent of `path` when that parent is [`base`]; other roots (tests) are left alone.
fn ensure_base_of(path: &Path) -> std::io::Result<()> {
    let base = base();
    if path.parent() == Some(base.as_path()) { ensure_private(&base) } else { Ok(()) }
}

#[cfg(all(unix, not(any(test, feature = "test-support"))))]
#[allow(unsafe_code)]
fn user_id() -> u32 {
    // SAFETY: getuid has no preconditions and cannot fail.
    unsafe { libc::getuid() }
}

#[cfg(all(not(unix), not(any(test, feature = "test-support"))))]
fn user_id() -> u32 {
    0
}

/// One named queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queue {
    dir: PathBuf,
}

/// A task in the line, as [`Queue::line`] shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 1 is the head.
    pub place: usize,
    pub priority: Priority,
    pub label: String,
    pub card: Option<i64>,
}

impl Queue {
    /// The queue `name` under [`base`].
    pub fn named(name: &str) -> Self {
        Self::at(&base(), name)
    }

    /// The queue `name` under `root` (tests use their own root).
    pub fn at(root: &Path, name: &str) -> Self {
        Self { dir: root.join(name) }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn wait_dir(&self) -> PathBuf {
        self.dir.join("wait")
    }

    /// The slot count Moe wrote, if any.
    pub fn cap(&self) -> Option<usize> {
        std::fs::read_to_string(self.dir.join("cap")).ok().and_then(|s| s.trim().parse().ok()).filter(|n| *n >= 1)
    }

    /// Writes the slot count (Moe, from its settings). Lowering it never stops a running task: it only holds back new ones.
    pub fn set_cap(&self, cap: usize) -> std::io::Result<()> {
        ensure_base_of(&self.dir)?;
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("cap.{}", std::process::id()));
        std::fs::write(&tmp, cap.max(1).to_string())?;
        std::fs::rename(tmp, self.dir.join("cap"))
    }

    /// Joins the line. The entry stays until the waiter takes a slot or is dropped (that is how a task is cancelled).
    pub fn enqueue(&self, priority: Priority, label: &str, card: Option<i64>) -> std::io::Result<Waiter> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let wait = self.wait_dir();
        ensure_base_of(&self.dir)?;
        std::fs::create_dir_all(&wait)?;
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let name = format!("{}-{nanos:020}-{}-{}", priority.code(), std::process::id(), SEQ.fetch_add(1, Ordering::SeqCst));
        let path = wait.join(&name);
        // Locked and written under a dot name, which `live_names` skips, then renamed into the line (the lock follows the file). Under its
        // final name from the start, another waiter could probe it before the lock: this enqueue failed, or lost its entry as a dead one.
        let hidden = wait.join(format!(".{name}"));
        let mut file = OpenOptions::new().create(true).truncate(true).read(true).write(true).open(&hidden)?;
        let card = card.map_or_else(String::new, |c| c.to_string());
        let ready = lock(&file, true).and_then(|()| writeln!(file, "{}\n{card}", label.replace('\n', " "))).and_then(|()| std::fs::rename(&hidden, &path));
        if let Err(e) = ready {
            let _ = std::fs::remove_file(&hidden);
            return Err(e);
        }
        tracing::debug!(queue = %self.dir.display(), %name, label, "task queued");
        Ok(Waiter { queue: self.clone(), name, path, file: Some(file) })
    }

    /// The live entries of the line, in order. Entries of dead processes are removed on the way.
    pub fn line(&self) -> Vec<Entry> {
        self.live_names()
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let text = std::fs::read_to_string(self.wait_dir().join(&name)).unwrap_or_default();
                let mut lines = text.lines();
                let label = lines.next().unwrap_or_default().to_string();
                let card = lines.next().and_then(|c| c.trim().parse().ok());
                let priority = Priority::from_code(name.split('-').next().and_then(|p| p.parse().ok()).unwrap_or(2));
                Entry { place: i + 1, priority, label, card }
            })
            .collect()
    }

    /// The names of the live waiting entries, sorted (that order is the line).
    fn live_names(&self) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(self.wait_dir()) else { return vec![] };
        let mut names: Vec<String> = rd.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| !n.starts_with('.')).collect();
        names.sort();
        names.retain(|n| {
            let path = self.wait_dir().join(n);
            let alive = is_locked(&path);
            if !alive {
                // A waiter that died: its entry must not hold the line.
                let _ = std::fs::remove_file(&path);
                tracing::debug!(queue = %self.dir.display(), name = %n, "dropped the entry of a dead waiter");
            }
            alive
        });
        names
    }

    /// How many slots are held right now (by any process). Counts the first `cap` slots and any above it still held after a lower cap.
    pub fn held(&self) -> usize {
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return 0 };
        rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("slot-")).filter(|e| is_locked(&e.path())).count()
    }

    /// Tries the card's lock in this queue (card #837): one task of a card at a time in each queue, so a card never holds two of
    /// the queue's slots. The lock is a `card-<id>` file next to the slots, held by `flock` like a slot (a dead owner frees it) and
    /// kept until the returned [`CardLock`] is dropped. None while another task of the card holds it.
    pub fn try_card(&self, card: i64) -> std::io::Result<Option<CardLock>> {
        ensure_base_of(&self.dir)?;
        std::fs::create_dir_all(&self.dir)?;
        let file = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(self.dir.join(format!("card-{card}")))?;
        Ok(try_lock(&file).then_some(CardLock { _file: file }))
    }

    /// A slot for a task that already runs, out of the line and over the cap.
    pub fn take_now(&self) -> Option<Slot> {
        ensure_base_of(&self.dir).ok()?;
        std::fs::create_dir_all(&self.dir).ok()?;
        self.take_free(64)
    }

    /// Takes a free slot among the first `cap`, if any.
    fn take_free(&self, cap: usize) -> Option<Slot> {
        for i in 0..cap.max(1) {
            let path = self.dir.join(format!("slot-{i}"));
            let Ok(file) = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&path) else { continue };
            if try_lock(&file) {
                return Some(Slot { file, index: i });
            }
        }
        None
    }
}

/// A task waiting in a queue. Dropping it leaves the line (cancel).
#[derive(Debug)]
pub struct Waiter {
    queue: Queue,
    name: String,
    path: PathBuf,
    file: Option<File>,
}

/// Why a waiting task did not start yet, as data (the UI shows it as is; it never parses a log line).
#[derive(Debug, Clone, PartialEq)]
pub enum Hold {
    /// Others are ahead: how many, and the head of the line.
    Behind { ahead: usize, head: Option<Entry> },
    /// Every slot is taken.
    Full { held: usize, cap: usize },
    /// The admission said no.
    Refused(Refusal),
}

/// Why the admission refused the head of the line.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// The one-minute load is over the limit (cores × 1.5).
    Load { load: f64, max: f64, cores: usize },
    /// Available RAM is under the limit.
    Ram { free: u64, min: u64 },
    /// Free disk is under what the task needs (ADR 0088).
    Disk { free: u64, need: u64 },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        match self {
            Self::Load { load, max, cores } => write!(f, "load {load:.0} acima de {max:.0} ({cores} núcleos × {LOAD_PER_CORE})"),
            Self::Ram { free, min } => write!(f, "RAM livre {:.1} GB, abaixo de {:.0} GB", gb(*free), gb(*min)),
            Self::Disk { free, need } => write!(f, "disco livre {:.1} GB, a tarefa precisa de {:.1} GB", gb(*free), gb(*need)),
        }
    }
}

impl Waiter {
    /// The queue this waiter is in.
    pub fn queue(&self) -> &Queue {
        &self.queue
    }

    /// The place in line (1 is the head); 0 when the entry is gone.
    pub fn place(&self) -> usize {
        self.queue.live_names().iter().position(|n| *n == self.name).map_or(0, |i| i + 1)
    }

    /// Takes a slot when this waiter is the head, a slot is free and `admit(held)` says yes. `cap` is the slot count to use.
    pub fn try_take(&mut self, cap: usize, admit: impl FnOnce(usize) -> Result<(), Refusal>) -> Result<Slot, Hold> {
        let line = self.queue.line();
        let place = self.queue.live_names().iter().position(|n| *n == self.name).map_or(0, |i| i + 1);
        if place > 1 {
            return Err(Hold::Behind { ahead: place - 1, head: line.into_iter().next() });
        }
        let held = self.queue.held();
        if held >= cap {
            return Err(Hold::Full { held, cap });
        }
        admit(held).map_err(Hold::Refused)?;
        let slot = self.queue.take_free(cap).ok_or(Hold::Full { held, cap })?;
        self.leave();
        Ok(slot)
    }

    /// Blocks until [`Self::try_take`] succeeds, polling every `poll`. `on_hold` hears every change of the reason; `cancelled` ends
    /// the wait with None (the entry is removed).
    pub fn wait(mut self, poll: Duration, cap: impl Fn() -> usize, admit: impl Fn(usize) -> Result<(), Refusal>, mut on_hold: impl FnMut(&Hold), cancelled: impl Fn() -> bool) -> Option<Slot> {
        let mut last: Option<Hold> = None;
        loop {
            if cancelled() {
                return None;
            }
            match self.try_take(cap(), &admit) {
                Ok(slot) => return Some(slot),
                Err(hold) => {
                    if last.as_ref() != Some(&hold) {
                        on_hold(&hold);
                        last = Some(hold);
                    }
                }
            }
            std::thread::sleep(poll);
        }
    }

    fn leave(&mut self) {
        if self.file.take().is_some() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl Drop for Waiter {
    fn drop(&mut self) {
        self.leave();
    }
}

/// A card's turn in a queue, from [`Queue::try_card`]; released when dropped.
#[derive(Debug)]
pub struct CardLock {
    pub(crate) _file: File,
}

/// A held slot; released when dropped (or when the process holding the descriptor ends).
#[derive(Debug)]
pub struct Slot {
    file: File,
    index: usize,
}

impl Slot {
    pub const fn index(&self) -> usize {
        self.index
    }

    /// The descriptor that holds the lock.
    #[cfg(unix)]
    pub fn fd(&self) -> i32 {
        use std::os::fd::AsRawFd as _;
        self.file.as_raw_fd()
    }

    /// Lets a child started by `exec` keep the slot (the lock lives as long as the descriptor): the `cargo` shim execs the real cargo.
    #[cfg(unix)]
    #[allow(unsafe_code)]
    pub fn inherit_on_exec(&self) {
        use std::os::fd::AsRawFd;
        let fd = self.file.as_raw_fd();
        // SAFETY: fcntl on a descriptor this Slot owns; only the close-on-exec flag changes.
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC);
            }
        }
    }
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn lock(file: &File, exclusive: bool) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let op = if exclusive { libc::LOCK_EX } else { libc::LOCK_SH };
    // SAFETY: flock on a descriptor owned by `file`.
    if unsafe { libc::flock(file.as_raw_fd(), op | libc::LOCK_NB) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

#[cfg(unix)]
fn try_lock(file: &File) -> bool {
    lock(file, true).is_ok()
}

/// Whether someone holds the lock on `path` (probed with a separate descriptor, which flock treats as another owner).
#[cfg(unix)]
fn is_locked(path: &Path) -> bool {
    let Ok(file) = File::open(path) else { return false };
    // Our probe gets the lock only when nobody holds it; closing `file` releases it again.
    lock(&file, false).is_err()
}

// No flock: the queue keeps its order but cannot see dead waiters or held slots (Windows is not where the overload happened).
#[cfg(not(unix))]
fn lock(_: &File, _: bool) -> std::io::Result<()> {
    Ok(())
}

#[cfg(not(unix))]
fn try_lock(_: &File) -> bool {
    true
}

#[cfg(not(unix))]
fn is_locked(path: &Path) -> bool {
    path.exists()
}

// ---- the machine: load, RAM and the job budget --------------------------------------------------------------

/// What admission reads of the machine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Machine {
    pub cores: usize,
    /// One-minute load average, or less when the processor has room (`pressure`).
    pub load: f64,
    /// Available RAM in bytes.
    pub free_ram: u64,
}

/// Over this load per core no new heavy task starts (decision of 2026-12-20: load > cores × 1.5).
pub const LOAD_PER_CORE: f64 = 1.5;
/// Under this free RAM no new heavy task starts.
pub const MIN_FREE_RAM: u64 = 2 << 30;

/// The cores of this machine.
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
}

/// Reads the machine now (load average and available memory; no process table).
pub fn machine() -> Machine {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(m) = *FAKE_MACHINE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
        return m;
    }
    #[cfg(any(test, feature = "test-support"))]
    return Machine { cores: cores(), load: 0.0, free_ram: u64::MAX };
    #[cfg(not(any(test, feature = "test-support")))]
    {
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        let load = pressure(sysinfo::System::load_average().one, in_use(), cores());
        Machine {
            cores: cores(),
            load,
            free_ram: available_ram(&sys),
        }
    }
}

/// From this part of the processor in use on, it has nothing to give to one more task.
const FULL: f64 = 0.85;

/// The load average counts who waits for a disk too, and remembers a minute: it read 31 to 49 on ten cores with a quarter to half of them idle,
/// and every heavy task waited for nothing. So it holds a task only while the processor is really in use; until that was measured, it is alone.
#[cfg_attr(feature = "test-support", allow(dead_code))]
fn pressure(load: f64, used: Option<f64>, cores: usize) -> f64 {
    match used {
        Some(used) if used < FULL => load.min(used * cores as f64),
        _ => load,
    }
}

/// The part of the processor in use in the last seconds. `None` until there are two readings.
#[cfg(not(any(test, feature = "test-support")))]
fn in_use() -> Option<f64> {
    /// Shorter than this, the link at the end of a build would look like an idle machine.
    const WINDOW: std::time::Duration = std::time::Duration::from_secs(5);
    static LAST: std::sync::Mutex<Option<(sysinfo::System, std::time::Instant, Option<f64>)>> =
        std::sync::Mutex::new(None);
    let mut last = LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (sys, at, used) = last.get_or_insert_with(|| {
        let mut sys = sysinfo::System::new();
        sys.refresh_cpu_usage();
        (sys, std::time::Instant::now(), None)
    });
    if at.elapsed() >= WINDOW {
        // What was read long ago says nothing of now: it only starts a new window.
        let fresh = at.elapsed() < WINDOW * 6;
        sys.refresh_cpu_usage();
        *used = fresh.then(|| f64::from(sys.global_cpu_usage()) / 100.0);
        *at = std::time::Instant::now();
    }
    *used
}

/// How busy the machine is, by the reading and the limit [`admit_load`] goes by. The disk is the caller's to read.
pub fn usage() -> moe_core::machines::Usage {
    let m = machine();
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    let total = sys.total_memory();
    let cpu = (m.load / m.cores.max(1) as f64 * 100.0).clamp(0.0, 100.0).round() as u32;
    moe_core::machines::Usage { cpu, cpu_full: m.load > m.cores as f64 * LOAD_PER_CORE, memory_free: m.free_ram.min(total), memory_total: total, disk_free: None }
}

/// Memory a new task can get. On macOS, sysinfo 0.31 subtracts the compressor's pages from free + inactive + purgeable, which saturates
/// to 0 under ordinary compression (card #840: a gate waited 1 h on "0,0 GB" with 46 % free), so it reads the kernel's own free percentage
/// (`kern.memorystatus_level`, what `memory_pressure` prints) instead.
#[cfg(not(any(test, feature = "test-support")))]
fn available_ram(sys: &sysinfo::System) -> u64 {
    #[cfg(target_os = "macos")]
    if let Some(level) = crate::platform::memorystatus_level() {
        return from_free_percent(sys.total_memory(), level);
    }
    sys.available_memory()
}

/// `total` bytes times a free percentage (clamped to 100).
pub fn from_free_percent(total: u64, percent: u32) -> u64 {
    total / 100 * u64::from(percent.min(100))
}

/// Tests set the machine admission reads (None: a calm machine).
#[cfg(any(test, feature = "test-support"))]
pub static FAKE_MACHINE: std::sync::Mutex<Option<Machine>> = std::sync::Mutex::new(None);

/// Whether a new heavy task may start on `m` while `held` heavy tasks run. With nothing of ours running the load is someone else's
/// and waiting would not lower it, so the head starts (the line always moves).
pub fn admit_load(m: &Machine, held: usize) -> Result<(), Refusal> {
    if held == 0 {
        return Ok(());
    }
    let max = m.cores as f64 * LOAD_PER_CORE;
    if m.load > max {
        return Err(Refusal::Load { load: m.load, max, cores: m.cores });
    }
    if m.free_ram < MIN_FREE_RAM {
        return Err(Refusal::Ram { free: m.free_ram, min: MIN_FREE_RAM });
    }
    Ok(())
}

/// Jobs one task may use when `running` heavy tasks (itself included) share `cores`: the cores divided by the tasks, at least 1.
pub fn job_budget(cores: usize, running: usize) -> usize {
    (cores / running.max(1)).max(1)
}

/// The environment of a task that took a heavy slot: cargo jobs and test threads from the budget. A smaller value the caller already
/// set is kept (`current` reads it).
pub fn budget_env(cores: usize, running: usize, current: impl Fn(&str) -> Option<String>) -> Vec<(&'static str, String)> {
    let n = job_budget(cores, running);
    ["CARGO_BUILD_JOBS", "NEXTEST_TEST_THREADS", "RUST_TEST_THREADS"]
        .into_iter()
        .map(|k| {
            let mine = current(k).and_then(|v| v.trim().parse::<usize>().ok()).filter(|v| *v >= 1 && *v < n).unwrap_or(n);
            (k, mine.to_string())
        })
        .collect()
}

/// Slots of the heavy queue when the user set nothing: half the cores, at least 2 (two gates and two builds on 8–10 cores).
pub fn default_heavy_slots(cores: usize) -> usize {
    (cores / 2).max(2)
}

/// How long a waiter sleeps between looks at the line.
pub const POLL: Duration = if cfg!(test) { Duration::from_millis(10) } else { Duration::from_secs(2) };

#[cfg(test)]
mod tests {
    /// The number of a process comes back on a Mac, and with it the tasks a test of another day left (2026-12-27).
    #[test]
    fn a_test_starts_with_nothing_of_the_process_that_had_its_number() {
        let left = std::env::temp_dir().join(format!("moe-queues-test-{}", std::process::id())).join("tasks/old");
        std::fs::create_dir_all(&left).unwrap();
        assert!(left.starts_with(base()) && !left.exists());
        std::fs::create_dir_all(&left).unwrap();
        assert!(base().join("tasks/old").exists(), "only once");
    }

    #[cfg(unix)]
    #[test]
    fn the_base_must_be_private_to_the_user() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = std::env::temp_dir().join(format!("moe-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        super::ensure_private(&root).unwrap();
        assert_eq!(std::fs::metadata(&root).unwrap().permissions().mode() & 0o777, 0o700);
        super::ensure_private(&root).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        super::ensure_private(&root).unwrap();
        assert_eq!(std::fs::metadata(&root).unwrap().permissions().mode() & 0o777, 0o700);
        let file = root.join("f");
        std::fs::write(&file, "").unwrap();
        assert_eq!(super::ensure_private(&file).unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        let link = root.with_extension("link");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&root, &link).unwrap();
        assert!(super::ensure_private(&link).is_err());
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_dir_all(&root);
    }

    use super::*;

    fn root(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moe-tq-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    const OK: fn(usize) -> Result<(), Refusal> = |_| Ok(());

    #[test]
    fn the_line_is_priority_then_arrival_and_only_the_head_takes_a_slot() {
        let r = root("order");
        let q = Queue::at(&r, HEAVY);
        let mut w1 = q.enqueue(Priority::Worker, "cargo build", Some(1)).unwrap();
        let mut g = q.enqueue(Priority::Gate, "gate", Some(2)).unwrap();
        let mut i = q.enqueue(Priority::Integrate, "integrate", Some(3)).unwrap();
        let w2 = q.enqueue(Priority::Worker, "cargo test", Some(4)).unwrap();
        let line = q.line();
        assert_eq!(line.iter().map(|e| e.card).collect::<Vec<_>>(), vec![Some(3), Some(2), Some(1), Some(4)], "integrate > gate > workers by arrival");
        assert_eq!((i.place(), g.place(), w1.place(), w2.place()), (1, 2, 3, 4));
        match w1.try_take(4, OK).unwrap_err() {
            Hold::Behind { ahead, head } => assert_eq!((ahead, head.and_then(|h| h.card)), (2, Some(3)), "who is in front is part of the hold"),
            other => panic!("{other:?}"),
        }
        let si = i.try_take(4, OK).unwrap();
        assert_eq!(g.place(), 1, "the gate is the head once the integrate started");
        let sg = g.try_take(4, OK).unwrap();
        assert_eq!(q.held(), 2);
        drop((si, sg));
        assert_eq!(q.held(), 0, "a dropped slot is free again");
        let _ = std::fs::remove_dir_all(r);
    }

    /// Card #1124: an entry is in the line only once it is locked. Others looking at the line all the time neither make an enqueue fail
    /// nor take a new entry for a dead one.
    #[test]
    fn looking_at_the_line_never_disturbs_an_enqueue() {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        let r = root("looked-at");
        let q = Queue::at(&r, HEAVY);
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    while !stop.load(SeqCst) {
                        q.line();
                    }
                });
            }
            let tasks: Vec<_> = (0..4)
                .map(|_| {
                    s.spawn(|| {
                        (0..500)
                            .filter(|n| match q.enqueue(Priority::Worker, "task", Some(*n)) {
                                Ok(w) => !w.path.exists(),
                                Err(_) => true,
                            })
                            .count()
                    })
                })
                .collect();
            let lost: Vec<_> = tasks.into_iter().map(std::thread::ScopedJoinHandle::join).collect();
            stop.store(true, SeqCst);
            assert_eq!(lost.into_iter().map(Result::unwrap).sum::<usize>(), 0, "of 2000 entries, refused or dropped from the line");
        });
        assert!(q.line().is_empty());
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn fake_tasks_never_hold_more_slots_than_the_cap() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        use std::sync::Arc;
        let r = root("cap");
        let q = Queue::at(&r, HEAVY);
        let (now, peak, done) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let tasks: Vec<_> = (0..8)
            .map(|n| {
                let (q, now, peak, done) = (q.clone(), now.clone(), peak.clone(), done.clone());
                std::thread::spawn(move || {
                    let w = q.enqueue(if n % 3 == 0 { Priority::Gate } else { Priority::Worker }, &format!("fake {n}"), Some(n)).unwrap();
                    let slot = w.wait(Duration::from_millis(2), || 3, |_| Ok(()), |_| {}, || false).unwrap();
                    let c = now.fetch_add(1, SeqCst) + 1;
                    peak.fetch_max(c, SeqCst);
                    std::thread::sleep(Duration::from_millis(30));
                    now.fetch_sub(1, SeqCst);
                    drop(slot);
                    done.fetch_add(1, SeqCst);
                })
            })
            .collect();
        for t in tasks {
            t.join().unwrap();
        }
        assert_eq!(done.load(SeqCst), 8, "every fake task ran");
        assert!(peak.load(SeqCst) <= 3, "never more than the cap at once: {}", peak.load(SeqCst));
        assert!(peak.load(SeqCst) >= 2, "they did overlap up to the cap");
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn a_cancelled_waiter_leaves_the_line_and_the_next_one_moves_up() {
        let r = root("cancel");
        let q = Queue::at(&r, HEAVY);
        let a = q.enqueue(Priority::Gate, "a", Some(1)).unwrap();
        let b = q.enqueue(Priority::Gate, "b", Some(2)).unwrap();
        assert_eq!(b.place(), 2);
        drop(a);
        assert_eq!(b.place(), 1);
        assert_eq!(q.line().len(), 1);
        let cancelled = q.enqueue(Priority::Worker, "c", None).unwrap().wait(Duration::from_millis(1), || 1, |_| Ok(()), |_| {}, || true);
        assert!(cancelled.is_none());
        assert_eq!(q.line().len(), 1, "the cancelled entry is gone");
        let _ = std::fs::remove_dir_all(r);
    }

    #[cfg(unix)]
    #[test]
    fn the_entry_of_a_dead_waiter_does_not_hold_the_line() {
        let r = root("dead");
        let q = Queue::at(&r, HEAVY);
        std::fs::create_dir_all(q.wait_dir()).unwrap();
        // A file nobody locks: what a killed process leaves behind.
        std::fs::write(q.wait_dir().join("0-00000000000000000001-1-0"), "ghost\n").unwrap();
        let mut w = q.enqueue(Priority::Worker, "me", None).unwrap();
        assert_eq!(w.place(), 1);
        assert!(w.try_take(1, OK).is_ok());
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn a_full_queue_and_a_refused_admission_hold_the_head() {
        let r = root("full");
        let q = Queue::at(&r, HEAVY);
        let mut a = q.enqueue(Priority::Gate, "a", None).unwrap();
        let _sa = a.try_take(1, OK).unwrap();
        let mut b = q.enqueue(Priority::Gate, "b", None).unwrap();
        assert_eq!(b.try_take(1, OK).unwrap_err(), Hold::Full { held: 1, cap: 1 });
        let load = Refusal::Load { load: 30.0, max: 15.0, cores: 10 };
        assert_eq!(b.try_take(2, |_| Err(load.clone())).unwrap_err(), Hold::Refused(load));
        assert!(b.try_take(2, OK).is_ok());
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn the_cap_file_round_trips() {
        let r = root("capfile");
        let q = Queue::at(&r, HEAVY);
        assert_eq!(q.cap(), None);
        q.set_cap(5).unwrap();
        assert_eq!(q.cap(), Some(5));
        let _ = std::fs::remove_dir_all(r);
    }

    /// Card #840: the macOS reading is the kernel's free percentage of the total, never the compressor-subtracted sum that read 0.
    #[test]
    fn free_ram_is_the_free_percentage_of_the_total() {
        assert_eq!(from_free_percent(16 << 30, 46), (16 << 30) / 100 * 46, "46 % of 16 GB is about 7.4 GB, well over the 2 GB floor");
        assert!(from_free_percent(16 << 30, 46) > MIN_FREE_RAM);
        assert_eq!(from_free_percent(16 << 30, 0), 0);
        assert_eq!(from_free_percent(16 << 30, 250), from_free_percent(16 << 30, 100), "clamped to 100");
        #[cfg(target_os = "macos")]
        assert!(crate::platform::memorystatus_level().is_some_and(|l| l <= 100), "the sysctl reads on this machine");
    }

    #[test]
    fn a_high_load_with_an_idle_processor_holds_nothing() {
        assert!(pressure(40.0, Some(0.6), 10) < 15.0, "four cores are idle");
        assert_eq!(pressure(40.0, Some(0.95), 10), 40.0);
        assert_eq!(pressure(40.0, None, 10), 40.0, "not measured yet");
        assert_eq!(pressure(3.0, Some(0.6), 10), 3.0);
    }

    #[test]
    fn load_and_ram_hold_new_tasks_but_never_an_empty_machine() {
        let calm = Machine { cores: 10, load: 4.0, free_ram: 8 << 30 };
        assert!(admit_load(&calm, 3).is_ok());
        let busy = Machine { load: 15.1, ..calm };
        assert_eq!(admit_load(&busy, 1).unwrap_err(), Refusal::Load { load: 15.1, max: 15.0, cores: 10 });
        assert_eq!(admit_load(&busy, 1).unwrap_err().to_string(), "load 15 acima de 15 (10 núcleos × 1.5)");
        assert!(admit_load(&busy, 0).is_ok(), "with nothing of ours running the line still moves");
        let low = Machine { free_ram: 1 << 30, ..calm };
        assert_eq!(admit_load(&low, 2).unwrap_err(), Refusal::Ram { free: 1 << 30, min: 2 << 30 });
    }

    #[test]
    fn the_job_budget_splits_the_cores_between_running_tasks() {
        assert_eq!(job_budget(10, 1), 10);
        assert_eq!(job_budget(10, 3), 3);
        assert_eq!(job_budget(10, 20), 1);
        assert_eq!(job_budget(10, 0), 10);
        let env = budget_env(10, 4, |k| (k == "NEXTEST_TEST_THREADS").then(|| "1".into()));
        assert_eq!(env, vec![("CARGO_BUILD_JOBS", "2".into()), ("NEXTEST_TEST_THREADS", "1".into()), ("RUST_TEST_THREADS", "2".into())], "a smaller value already set is kept");
        assert_eq!(default_heavy_slots(10), 5);
        assert_eq!(default_heavy_slots(2), 2);
    }
}
