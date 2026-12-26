//! Moe's side of the heavy queue (card #822, ADR 0114): card gates, integrate gates and the bundle take a slot of the machine-wide
//! [`crate::task_queue::HEAVY`] queue before they start, the same queue the workers' `cargo` shim waits in. The slots are a setting
//! (`heavy_slots`, default half the cores, at least 2); a new task also waits while the machine is loaded (load > cores × 1.5) or
//! short of RAM (< 2 GB). A task that starts gets its share of the cores in `CARGO_BUILD_JOBS` / `NEXTEST_TEST_THREADS` and the
//! machine's jobserver in `CARGO_MAKEFLAGS`.

use std::sync::Mutex;

use crate::task_queue::{self, Hold, Priority, Queue, Slot};

/// The highest value `heavy_slots` takes.
pub const MAX_HEAVY_SLOTS: usize = 64;

/// The slots of the heavy queue from the `heavy_slots` setting (unset or out of range: the default).
pub fn heavy_slots() -> usize {
    slots_from(crate::store::setting("heavy_slots").as_deref(), task_queue::cores())
}

fn slots_from(setting: Option<&str>, cores: usize) -> usize {
    setting.and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| (1..=MAX_HEAVY_SLOTS).contains(n)).unwrap_or_else(|| task_queue::default_heavy_slots(cores))
}

/// Sets the slots (and writes them where the `cargo` shim reads them).
pub fn set_heavy_slots(n: usize) {
    let n = n.clamp(1, MAX_HEAVY_SLOTS);
    tracing::info!(n, "heavy slots set");
    crate::store::set_setting("heavy slots", "heavy_slots", &n.to_string());
    publish_cap(n);
}

fn publish_cap(n: usize) {
    if let Err(e) = Queue::named(task_queue::HEAVY).set_cap(n) {
        tracing::warn!(error = %e, "could not write the heavy queue's slot count");
    }
}

/// The heavy queue.
pub fn queue() -> Queue {
    Queue::named(task_queue::HEAVY)
}

/// What a heavy task of Moe is: its priority, the card it belongs to and what the line shows.
pub struct HeavyTask {
    pub priority: Priority,
    pub card: Option<i64>,
    pub label: String,
    /// True when the task no longer needs to run (its card left validating): the wait ends without a slot.
    pub cancelled: Option<Box<dyn Fn() -> bool + Send>>,
    /// The machine it runs on and its queue there, when that is not this computer: it then takes no slot, load or disk here (ADR 0134).
    pub host: Option<(String, String)>,
    /// Asked on the task's thread: true when the work already runs, left by the last Moe; it is counted and never waits.
    pub take_up: Option<Box<dyn FnOnce() -> bool + Send>>,
    /// Asked on the task's thread: true when nothing is left to run, only a merge: it takes no slot and waits for nobody.
    pub proved: Option<Box<dyn FnOnce() -> bool + Send>>,
}

impl HeavyTask {
    pub fn new(priority: Priority, card: Option<i64>, label: impl Into<String>) -> Self {
        Self { priority, card, label: label.into(), cancelled: None, host: None, take_up: None, proved: None }
    }

    /// Goes to the machine the user chose for `project`, if any.
    #[must_use]
    pub fn for_project(mut self, project: &std::path::Path) -> Self {
        self.host = super::environment(project).map(|h| {
            crate::run_task::remote::publish_slots(project, &h);
            (h.clone(), crate::run_task::remote::queue_name(&h, project))
        });
        self
    }

    #[must_use]
    pub fn proved_when(mut self, f: impl FnOnce() -> bool + Send + 'static) -> Self {
        self.proved = Some(Box::new(f));
        self
    }

    #[must_use]
    pub fn cancelled_when(mut self, f: impl Fn() -> bool + Send + 'static) -> Self {
        self.cancelled = Some(Box::new(f));
        self
    }
}

// ---- what each task is doing, as data (card #824 shows it under the composer; the UI only reads) --------------------------

/// What a task waits for.
#[derive(Debug, Clone, PartialEq)]
pub enum Wait {
    /// Moe's own gate slots are taken (ADR 0092): `running` of `cap`.
    GateSlot { running: usize, cap: usize },
    /// Free disk is under the gate's estimate plus the floor (ADR 0088).
    Disk { free: u64, need: u64 },
    /// Under twice the estimate another gate runs and this one waits for it (ADR 0088 item 2).
    DiskSerial,
    /// The machine-wide heavy queue: behind others, every slot taken, or load / RAM over the limit.
    Machine(Hold),
}

/// Where a task is.
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Waiting(Wait),
    /// An integrate merging the branch into the base.
    Merging,
    /// Running; `step` is what the gate's process tree runs now (`cargo clippy ...`, `cargo nextest run ...`) when known.
    Running { step: Option<String> },
}

/// One heavy task of this Moe, from the moment it asks for a slot until it ends.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskState {
    pub id: u64,
    pub priority: Priority,
    pub card: Option<i64>,
    pub label: String,
    /// The machine it runs on, when not this computer.
    pub host: Option<String>,
    /// Its queue there, and the slot it holds in it, from 1.
    pub queue: Option<String>,
    pub slot: Option<usize>,
    pub phase: Phase,
    /// Seconds since the epoch when the task asked for a slot, and when its phase last changed.
    pub queued_at: i64,
    pub phase_at: i64,
}

static TASKS: Mutex<Vec<TaskState>> = Mutex::new(Vec::new());
static NEXT_TASK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

thread_local! {
    /// The task the current thread runs (set by the gate thread), so deep code can report its phase.
    static CURRENT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn tasks_lock() -> std::sync::MutexGuard<'static, Vec<TaskState>> {
    TASKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Every heavy task of this Moe now, oldest first.
pub fn tasks() -> Vec<TaskState> {
    tasks_lock().clone()
}

/// The task of `card`, if one runs or waits.
pub fn task_of(card: i64) -> Option<TaskState> {
    tasks_lock().iter().find(|t| t.card == Some(card)).cloned()
}

/// Registers a task; it is removed when the returned guard drops. [`TaskGuard::enter`] makes the current thread report for it.
pub fn register(priority: Priority, card: Option<i64>, label: &str, phase: Phase) -> TaskGuard {
    let id = NEXT_TASK.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let now = moe_db::now();
    tasks_lock().push(TaskState { id, priority, card, label: label.to_string(), host: None, queue: None, slot: None, phase, queued_at: now, phase_at: now });
    TaskGuard { id }
}

/// The current thread's task (0 when none).
pub fn current() -> u64 {
    CURRENT.with(std::cell::Cell::get)
}

/// Sets the phase of task `id` (unchanged phases keep their time).
pub fn set_phase(id: u64, phase: Phase) {
    if let Some(t) = tasks_lock().iter_mut().find(|t| t.id == id)
        && t.phase != phase
    {
        t.phase = phase;
        t.phase_at = moe_db::now();
    }
}

/// Says task `id` runs on another machine, and its queue there.
fn set_host(id: u64, (host, queue): (String, String)) {
    if let Some(t) = tasks_lock().iter_mut().find(|t| t.id == id) {
        (t.host, t.queue) = (Some(host), Some(queue));
    }
}

/// The slot the current thread's task holds on another machine, from 1 (1 when it holds none).
pub fn current_slot() -> usize {
    let id = current();
    tasks_lock().iter().find(|t| t.id == id).and_then(|t| t.slot).unwrap_or(1)
}

/// Sets the phase of the current thread's task.
pub fn set_current_phase(phase: Phase) {
    set_phase(current(), phase);
}

/// Removes its task when dropped.
#[derive(Debug)]
pub struct TaskGuard {
    id: u64,
}

impl TaskGuard {
    pub const fn id(&self) -> u64 {
        self.id
    }

    /// The current thread reports its phases (and its heavy wait) for this task until the guard drops.
    pub fn enter(&self) {
        CURRENT.with(|c| c.set(self.id));
    }
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        tasks_lock().retain(|t| t.id != self.id);
        CURRENT.with(|c| {
            if c.get() == self.id {
                c.set(0);
            }
        });
    }
}

/// The machine-wide wait of a Moe task right now, if any (the stuck-slot watchdog names it instead of accusing a leak).
pub fn wait_now() -> Option<Hold> {
    tasks_lock().iter().find_map(|t| match &t.phase {
        Phase::Waiting(Wait::Machine(h)) => Some(h.clone()),
        _ => None,
    })
}

/// The card log line for a hold.
pub fn hold_note(hold: &Hold) -> String {
    match hold {
        Hold::Behind { ahead, head } => {
            let who = head.as_ref().map_or_else(String::new, |h| format!("; na frente: {}{}", h.label, h.card.map_or_else(String::new, |c| format!(" ({c_code})", c_code = crate::store::code_of(c)))));
            format!("na fila da máquina: {ahead} tarefa(s) pesada(s) na frente, de todos os projetos{who}")
        }
        Hold::Full { held, cap } => format!("na fila da máquina: as {held} vagas de {cap} estão ocupadas; começa quando uma abrir"),
        Hold::Refused(why) => format!("esperando a máquina: {why}"),
    }
}

/// The card log line for a wait on another machine.
fn remote_hold_note(host: &str, hold: &Hold) -> String {
    match hold {
        Hold::Behind { ahead, .. } => format!("na fila de {host}: {ahead} tarefa(s) deste projeto na frente"),
        Hold::Full { held, cap } if *cap > 1 => format!("na fila de {host}: as {held} vagas de {cap} deste projeto estão ocupadas; começa quando uma abrir"),
        _ => format!("{host} está rodando outra tarefa deste projeto; começa quando ela acabar"),
    }
}

/// The slot of a task that already runs: taken at once, over the cap if need be. On another machine its own process still holds it.
pub fn take_up(task: HeavyTask) -> HeavySlot {
    let id = current();
    let slot = match task.host {
        Some(host) => {
            set_host(id, host);
            None
        }
        None => queue().take_now(),
    };
    set_phase(id, Phase::Running { step: None });
    HeavySlot { slot, _card: None, _own: None }
}

/// Blocks (on a dedicated thread) until `task` holds a heavy slot. None when it was cancelled. When the queue cannot be used (an
/// I/O error) the task runs without a slot rather than never, and the log says so. The current thread's task (see [`register`]) shows
/// the wait; with none registered the wait is shown under a task of its own.
pub fn acquire(task: HeavyTask) -> Option<HeavySlot> {
    let own = (current() == 0).then(|| register(task.priority, task.card, &task.label, Phase::Waiting(Wait::Machine(Hold::Full { held: 0, cap: 0 }))));
    let id = own.as_ref().map_or_else(current, TaskGuard::id);
    let host = task.host.map(|(name, queue)| {
        set_host(id, (name.clone(), queue.clone()));
        (name, Queue::named(&queue))
    });
    let remote = host.is_some();
    if !remote {
        publish_cap(heavy_slots());
    }
    let q = host.as_ref().map_or_else(queue, |(_, q)| q.clone());
    let card = task.card;
    let cancelled = task.cancelled;
    let remote_cap = || q.cap().unwrap_or(1);
    let mut last_kind: Option<std::mem::Discriminant<Hold>> = None;
    let mut on_hold = |hold: &Hold| {
        set_phase(id, Phase::Waiting(Wait::Machine(hold.clone())));
        if last_kind != Some(std::mem::discriminant(hold)) {
            last_kind = Some(std::mem::discriminant(hold));
            tracing::info!(?card, ?hold, "heavy task waiting for the machine");
            if let Some(c) = card {
                crate::store::log_card("gate log", c, "gate", &host.as_ref().map_or_else(|| hold_note(hold), |(name, _)| remote_hold_note(name, hold)));
            }
        }
    };
    // With more than one slot there, a gate and a run_task of the same card could overlap: one at a time, waiting outside the line as the
    // runner does (card #837). With one slot the queue already sees to it, and a gate still goes before the card's own waiting run.
    let mut card_lock = None;
    if let Some(c) = card.filter(|_| remote) {
        while remote_cap() > 1 {
            match q.try_card(c) {
                Ok(Some(l)) => {
                    card_lock = Some(l);
                    break;
                }
                Ok(None) => on_hold(&Hold::Behind { ahead: 1, head: None }),
                Err(e) => {
                    tracing::warn!(error = %e, card = c, "the card lock is unavailable; the gate goes on without it");
                    break;
                }
            }
            if cancelled.as_ref().is_some_and(|c| c()) {
                return None;
            }
            std::thread::sleep(task_queue::POLL);
        }
    }
    let waiter = match q.enqueue(task.priority, &task.label, task.card) {
        Ok(w) => w,
        Err(e) => {
            tracing::warn!(error = %e, label = %task.label, "heavy queue unavailable; the task runs without a slot");
            set_phase(id, Phase::Running { step: None });
            return Some(HeavySlot { slot: None, _card: card_lock, _own: own });
        }
    };
    let slot = waiter.wait(
        task_queue::POLL,
        || if remote { remote_cap() } else { heavy_slots() },
        |held| if remote { Ok(()) } else { task_queue::admit_load(&task_queue::machine(), held) },
        &mut on_hold,
        || cancelled.as_ref().is_some_and(|c| c()),
    );
    let slot = slot?;
    if remote && let Some(t) = tasks_lock().iter_mut().find(|t| t.id == id) {
        t.slot = Some(slot.index() + 1);
    }
    set_phase(id, Phase::Running { step: None });
    Some(HeavySlot { slot: Some(slot), _card: card_lock, _own: own })
}

/// The jobserver as the UI shows it: tokens and the fifo; None when it is off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobserverStatus {
    pub tokens: usize,
    pub path: std::path::PathBuf,
}

/// The machine's jobserver now.
pub fn jobserver_status() -> Option<JobserverStatus> {
    let flags = crate::jobserver::ensure()?;
    let tokens = crate::jobserver::tokens_of(&flags)?;
    Some(JobserverStatus { tokens, path: crate::jobserver::fifo_path() })
}

impl HeavySlot {
    /// The lock files held, for a child that must keep them.
    pub fn fds(&self) -> Vec<i32> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd as _;
            self.slot.iter().map(Slot::fd).chain(self._card.iter().map(|c| c._file.as_raw_fd())).collect()
        }
        #[cfg(not(unix))]
        vec![]
    }
}

/// A held heavy slot (released on drop). `slot` is None when the queue was unavailable.
pub struct HeavySlot {
    slot: Option<Slot>,
    /// The card's turn on another machine with more than one slot.
    _card: Option<task_queue::CardLock>,
    /// The task registered by [`acquire`] itself (a caller with no task of its own); it ends with the slot.
    _own: Option<TaskGuard>,
}

impl HeavySlot {
    /// The environment of the task that holds this slot: its share of the cores and the machine's jobserver.
    pub fn env(&self) -> Vec<(&'static str, String)> {
        task_env()
    }
}

/// The environment of a heavy task starting now: the cores divided by the heavy slots held (itself included) in `CARGO_BUILD_JOBS`,
/// `NEXTEST_TEST_THREADS` and `RUST_TEST_THREADS`, and the machine's jobserver in `CARGO_MAKEFLAGS`.
pub fn task_env() -> Vec<(&'static str, String)> {
    let running = queue().held().max(1);
    let mut env = task_queue::budget_env(task_queue::cores(), running, |k| std::env::var(k).ok());
    env.extend(crate::jobserver::env());
    env
}

impl std::fmt::Debug for HeavySlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeavySlot").field("index", &self.slot.as_ref().map(Slot::index)).field("own_task", &self._own.as_ref().map(TaskGuard::id)).finish()
    }
}

/// What the board header shows: slots held, slots, tasks waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeavyStatus {
    pub held: usize,
    pub cap: usize,
    pub waiting: usize,
}

/// The heavy queue as the board reads it: counts, the place of each waiting card, and the line itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    pub status: HeavyStatus,
    pub places: std::collections::HashMap<i64, usize>,
    pub line: Vec<task_queue::Entry>,
}

static SNAPSHOT: Mutex<Option<Snapshot>> = Mutex::new(None);

/// How often the background thread reads the queue for [`snapshot`].
const SNAPSHOT_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

/// Reads the queue's directory now (I/O: never on the UI thread).
pub fn read_snapshot() -> Snapshot {
    let q = queue();
    let line = q.line();
    let mut places = std::collections::HashMap::new();
    for e in &line {
        if let Some(c) = e.card {
            places.entry(c).or_insert(e.place);
        }
    }
    Snapshot { status: HeavyStatus { held: q.held(), cap: heavy_slots(), waiting: line.len() }, places, line }
}

/// The last snapshot, from memory only (the UI reads this). The first call starts the thread that refreshes it every 2 s.
pub fn snapshot() -> Snapshot {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("moe-heavy-status".into()).spawn(|| {
            // The jobserver opens with Moe, not with its first task or gate (card #980): a cargo that an agent which outlived a
            // restart runs would find an empty fifo and build one crate at a time. A failure is logged and the loop goes on.
            crate::jobserver::ensure();
            loop {
                let s = read_snapshot();
                if s.status.held == 0 {
                    crate::jobserver::top_up();
                }
                *SNAPSHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(s);
                std::thread::sleep(SNAPSHOT_EVERY);
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "heavy queue status thread not started");
        }
    });
    SNAPSHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().unwrap_or_default()
}

/// The environment of a worker or reviewer that builds a cargo project: the machine's jobserver, the card (the shim puts it in the
/// line), the job budget of a full queue, and the shim's directory first on PATH, so every `cargo` the agent runs waits for a heavy slot.
pub fn agent_env(card: i64, search_path: &str) -> Vec<(String, String)> {
    let mut env = vec![("MOE_CARD".to_string(), card.to_string()), ("MOE_HEAVY_BUDGET".to_string(), "1".to_string())];
    // A cargo run by its full path skips the shim: it still gets the share of a full queue (cores / slots). The shim replaces these
    // with the share of the moment when it takes its slot (MOE_HEAVY_BUDGET says the values are Moe's, not the user's).
    env.extend(task_queue::budget_env(task_queue::cores(), heavy_slots(), |_| None).into_iter().map(|(k, v)| (k.to_string(), v)));
    // Not CARGO_MAKEFLAGS: a login shell puts macOS's old make first again, and a cargo that skips the shim would hand it the fifo. The
    // shim turns this into CARGO_MAKEFLAGS together with the right make.
    if let Some(v) = crate::jobserver::ensure() {
        env.push((crate::cargo_shim::JOBSERVER_ENV.to_string(), v));
    }
    if let Some(dir) = crate::cargo_shim::install() {
        env.push(("PATH".into(), format!("{}:{search_path}", dir.display())));
    } else {
        tracing::warn!(card, "cargo shim not installed; this worker's cargo does not wait for a heavy slot");
    }
    env
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn the_first_snapshot_opens_the_jobserver_with_no_task() {
        super::snapshot();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while crate::jobserver::make_knows_fifo() && !crate::jobserver::is_open() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Read before ensure(), which would open it itself. With an old make or `jobserver_tokens = 0` neither opens.
        let opened = crate::jobserver::is_open();
        let later = crate::jobserver::ensure();
        assert_eq!(opened, later.is_some(), "open before any task, whenever this machine takes a jobserver");
        assert_eq!(crate::jobserver::ensure(), later, "a later call keeps the same jobserver");
    }

    use super::*;

    #[test]
    fn a_worker_gets_the_jobserver_the_budget_and_the_shim_first_on_path() {
        let env = agent_env(42, "/usr/bin:/bin");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        assert_eq!(get("MOE_CARD").as_deref(), Some("42"));
        assert_eq!(get("CARGO_BUILD_JOBS"), Some(task_queue::job_budget(task_queue::cores(), heavy_slots()).to_string()));
        // The jobserver is there only when the make on PATH takes a fifo (GNU Make 4.4+); the make 3.81 of macOS does not.
        assert_eq!(get("CARGO_MAKEFLAGS"), None, "only the shim sets it, with the make that understands it");
        assert_eq!(get(crate::cargo_shim::JOBSERVER_ENV).is_some_and(|v| v.contains("--jobserver-auth=fifo:")), crate::jobserver::ensure().is_some());
        let path = get("PATH").unwrap();
        assert!(path.starts_with(&crate::cargo_shim::shim_dir().display().to_string()) && path.ends_with(":/usr/bin:/bin"), "{path}");
        assert!(crate::cargo_shim::shim_dir().join("cargo").is_file());
    }

    #[test]
    fn heavy_slots_default_to_half_the_cores() {
        assert_eq!(slots_from(None, 10), 5);
        assert_eq!(slots_from(Some("3"), 10), 3);
        assert_eq!(slots_from(Some("0"), 10), 5);
        assert_eq!(slots_from(Some("99"), 10), 5);
        assert_eq!(slots_from(None, 2), 2);
    }

    #[test]
    fn the_notes_say_what_the_task_waits_for() {
        let head = task_queue::Entry { place: 1, priority: Priority::Integrate, label: "integrate".into(), card: Some(7) };
        assert_eq!(hold_note(&Hold::Behind { ahead: 2, head: Some(head) }), "na fila da máquina: 2 tarefa(s) pesada(s) na frente, de todos os projetos; na frente: integrate (#7)");
        assert_eq!(hold_note(&Hold::Refused(task_queue::Refusal::Load { load: 20.0, max: 15.0, cores: 10 })), "esperando a máquina: load 20 acima de 15 (10 núcleos × 1.5)");
    }

    #[test]
    fn a_task_on_a_loaded_machine_waits_until_the_load_drops() {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        use std::sync::Arc;
        let _l = crate::orchestra::queue_test_lock();
        // One fake task already holds a slot, so the load counts.
        let first = acquire(HeavyTask::new(Priority::Gate, Some(1), "fake gate")).unwrap();
        *task_queue::FAKE_MACHINE.lock().unwrap() = Some(task_queue::Machine { cores: 10, load: 40.0, free_ram: 8 << 30 });
        let started = Arc::new(AtomicBool::new(false));
        let s = started.clone();
        let t = std::thread::spawn(move || {
            let slot = acquire(HeavyTask::new(Priority::Integrate, Some(2), "fake integrate"));
            s.store(true, SeqCst);
            slot
        });
        // The thread may take long to get to the queue on a loaded machine. Until its first answer from it, the task is absent or shows
        // the placeholder `acquire` registers it with.
        let placeholder = Phase::Waiting(Wait::Machine(Hold::Full { held: 0, cap: 0 }));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while task_of(2).is_none_or(|t| t.phase == placeholder) {
            assert!(std::time::Instant::now() < until, "the queue never answered the second task in 10 s: {:?}", task_of(2));
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!started.load(SeqCst), "held back by the load");
        assert_eq!(wait_now(), Some(Hold::Refused(task_queue::Refusal::Load { load: 40.0, max: 15.0, cores: 10 })));
        assert_eq!(task_of(2).map(|t| t.phase), Some(Phase::Waiting(Wait::Machine(Hold::Refused(task_queue::Refusal::Load { load: 40.0, max: 15.0, cores: 10 })))), "typed, for the UI");
        assert_eq!(read_snapshot().places.get(&2), Some(&1));
        *task_queue::FAKE_MACHINE.lock().unwrap() = None;
        let second = t.join().unwrap().unwrap();
        assert!(started.load(SeqCst));
        assert_eq!(wait_now(), None);
        assert_eq!(task_of(2).map(|t| t.phase), Some(Phase::Running { step: None }));
        let env = second.env();
        // Two tasks hold slots: each gets at most half the cores (a smaller value already in the environment is kept).
        let half = (task_queue::cores() / 2).max(1);
        for k in ["CARGO_BUILD_JOBS", "NEXTEST_TEST_THREADS", "RUST_TEST_THREADS"] {
            let v: usize = env.iter().find(|(n, _)| *n == k).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
            assert!((1..=half).contains(&v), "two tasks share the cores: {env:?}");
        }
        assert_eq!(env.iter().any(|(k, v)| *k == "CARGO_MAKEFLAGS" && v.contains("--jobserver-auth=fifo:")), crate::jobserver::ensure().is_some(), "the jobserver, when the make on PATH takes one, goes with every heavy task: {env:?}");
        drop((first, second));
    }

    #[test]
    fn a_cancelled_task_leaves_without_a_slot() {
        let _l = crate::orchestra::queue_test_lock();
        let held: Vec<_> = (0..heavy_slots()).map(|i| acquire(HeavyTask::new(Priority::Gate, Some(100 + i as i64), "fake")).unwrap()).collect();
        let r = acquire(HeavyTask::new(Priority::Gate, Some(9), "fake").cancelled_when(|| true));
        assert!(r.is_none());
        assert!(!read_snapshot().places.contains_key(&9));
        assert_eq!(task_of(9), None, "a cancelled task is gone from the list");
        drop(held);
    }
}
