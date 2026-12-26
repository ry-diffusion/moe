//! The "gate slots look stuck" notice, told by who holds the slot (card #798).
//!
//! A card that waits past the limit is usually behind a live gate (compiling, running nextest), a long line (gates of
//! several projects share one slot) or a full disk; a leaked slot is the rare case. So the notice first looks at the
//! process that holds the slot, and only accuses a leak when it is dead or not advancing.
//!
//! **Advancing** (written down before the code, as the card's review asked): the gate's process tree (the `sh -c … # moe-gate`
//! leader and its descendants) used at least [`BUSY_CPU_PCT`] % of one core over a [`SAMPLE_WINDOW`] sample taken at each check.
//! New output is not used: the runner keeps the gate's output in buffers until the gate ends, so it cannot be seen live.
//! A holder that is **not advancing** for [`IDLE_LIMIT`] of consecutive checks ([`RECHECK`] apart), or that is not found as a
//! process at all for that long, is a leak. A first look never accuses.
//!
//! Notices go once per card and cause ([`first_notice`]); the keys are separate from ADR 0088's ENOSPC notice, which has its own
//! set in `gate_disk` (`first_enospc`) and a different text, so they never suppress each other.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

/// Not advancing for this long (consecutive idle checks) means a leak.
pub const IDLE_LIMIT: Duration = Duration::from_mins(10);
/// How often a card past the limit looks at the holder again.
pub const RECHECK: Duration = Duration::from_mins(2);
/// How long each check samples CPU.
pub const SAMPLE_WINDOW: Duration = Duration::from_secs(3);
/// CPU of the whole tree, in percent of one core, from which a holder counts as advancing.
pub const BUSY_CPU_PCT: f32 = 1.0;

/// Why the coordinator is told; one notice per card and cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cause {
    /// A live gate holds the slot and/or others are in line.
    Queue,
    /// The head of the line waits for disk (ADR 0088).
    Disk,
    /// A gate holding a Moe slot waits for the machine-wide heavy queue (card #822): behind other tasks, or the load or RAM.
    Machine,
    /// The holder is dead or has not advanced for [`IDLE_LIMIT`].
    Leak,
}

/// A process tree that looks like a gate, as sampled.
#[derive(Debug, Clone, PartialEq)]
pub struct Holder {
    pub pid: u32,
    /// The card the marker names (a card gate); None for an integrate.
    pub card: Option<i64>,
    /// The working directory, shortened to its last two parts.
    pub dir: String,
    /// What the tree was running (deepest, newest command).
    pub step: Option<String>,
    pub age: Duration,
    /// Used CPU over the sample window.
    pub busy: bool,
}

/// What the check decided.
#[derive(Debug, Clone, PartialEq)]
pub enum Judgement {
    /// Nothing worth telling yet (the holder may just be quiet for a moment, or the slot is about to be taken).
    Wait,
    Queue { holder: Option<Holder>, ahead: usize },
    Disk { free: u64, need: u64 },
    Machine(crate::task_queue::Hold),
    Leak { pid: Option<u32>, idle: Duration },
    /// The process list cannot be read here (no marker on this platform): say the facts, accuse nobody.
    Unknown { ahead: usize },
}

impl Judgement {
    pub fn cause(&self) -> Option<Cause> {
        match self {
            Self::Wait => None,
            Self::Queue { .. } | Self::Unknown { .. } => Some(Cause::Queue),
            Self::Disk { .. } => Some(Cause::Disk),
            Self::Machine(_) => Some(Cause::Machine),
            Self::Leak { .. } => Some(Cause::Leak),
        }
    }
}

/// How long each holder (by pid; 0 = no process found) has been seen idle, in the caller's seconds.
#[derive(Debug, Default)]
pub struct IdleTracker(HashMap<u32, u64>);

impl IdleTracker {
    /// Records one look at `key` and says for how long it has been idle without a break (0 when it is busy or new).
    pub fn observe(&mut self, key: u32, busy: bool, now: u64) -> Duration {
        if busy {
            self.0.remove(&key);
            return Duration::ZERO;
        }
        let since = *self.0.entry(key).or_insert(now);
        Duration::from_secs(now.saturating_sub(since))
    }

    /// Forgets every key but `keep` (holders that ended).
    pub fn retain(&mut self, keep: &[u32]) {
        self.0.retain(|k, _| keep.contains(k));
    }
}

/// The decision, pure. `holders` are the sampled gate trees (empty when none was found), `inspectable` is false where the
/// process list carries no gate marker, `running` and `waiting` the queue's counts (`waiting` includes this card).
pub fn judge(disk: Option<(u64, u64)>, running: usize, waiting: usize, inspectable: bool, holders: &[Holder], tracker: &mut IdleTracker, now: u64) -> Judgement {
    let ahead = waiting.saturating_sub(1);
    if let Some((free, need)) = disk {
        return Judgement::Disk { free, need };
    }
    if running == 0 {
        return Judgement::Wait;
    }
    if !inspectable {
        return Judgement::Unknown { ahead };
    }
    let keys: Vec<u32> = if holders.is_empty() { vec![0] } else { holders.iter().map(|h| h.pid).collect() };
    tracker.retain(&keys);
    if holders.is_empty() {
        let idle = tracker.observe(0, false, now);
        return if idle >= IDLE_LIMIT { Judgement::Leak { pid: None, idle } } else { Judgement::Wait };
    }
    let mut longest_idle: Option<(&Holder, Duration)> = None;
    for h in holders {
        let idle = tracker.observe(h.pid, h.busy, now);
        if idle >= IDLE_LIMIT && longest_idle.is_none_or(|(_, d)| idle > d) {
            longest_idle = Some((h, idle));
        }
    }
    if let Some((h, idle)) = longest_idle {
        return Judgement::Leak { pid: Some(h.pid), idle };
    }
    match holders.iter().filter(|h| h.busy).max_by_key(|h| h.age) {
        Some(h) => Judgement::Queue { holder: Some(h.clone()), ahead },
        None => Judgement::Wait,
    }
}

fn mins(d: Duration) -> u64 {
    d.as_secs().div_ceil(60).max(1)
}

/// The notice text for `judgement`, or None for `Wait`. `waited` is how long the card has waited so far, `limit` the limit.
pub fn notice(card: i64, waited: Duration, limit: Duration, running: usize, judgement: &Judgement) -> Option<String> {
    let (w, l) = (waited.as_secs() / 60, limit.as_secs() / 60);
    Some(match judgement {
        Judgement::Wait => return None,
        Judgement::Disk { free, need } => super::gate_disk::stuck_wait_notice(card, w, running, Some((*free, *need))),
        Judgement::Machine(hold) => format!("[moe] gate waiting for the machine, not leaked: card {card_code} has waited {w} min (limit {l} min); {}. Heavy tasks of every project share the machine's slots (ADR 0114); it starts by itself.", super::heavy::hold_note(hold), card_code = crate::store::code_of(card)),
        Judgement::Queue { holder, ahead } => {
            let who = holder.as_ref().map_or_else(String::new, |h| {
                let step = h.step.as_deref().map_or_else(String::new, |s| format!(", step `{s}`"));
                let card = h.card.map_or_else(String::new, |c| format!(" card {c_code}", c_code = crate::store::code_of(c)));
                format!(" Holding it:{card} in {}{step}, for {} min, alive and using CPU.", h.dir, mins(h.age))
            });
            format!("[moe] gate slot busy, not leaked: card {card_code} has waited {w} min for a gate slot (limit {l} min).{who} {ahead} gate(s) wait in front of it (gates of every project share the slot); it starts by itself when they end. {running} gate(s) hold slots now.", card_code = crate::store::code_of(card))
        }
        Judgement::Unknown { ahead } => format!("[moe] card {card_code} has waited {w} min for a gate slot (limit {l} min); {running} gate(s) hold slots and {ahead} wait in front of it. This platform cannot show the holder's process, so a leak is not ruled in or out.", card_code = crate::store::code_of(card)),
        Judgement::Leak { pid, idle } => {
            let holder = match pid {
                Some(p) => format!("pid {p} has used no CPU for {} min", mins(*idle)),
                None => format!("no gate process has been alive for {} min", mins(*idle)),
            };
            format!("[moe] gate slots look stuck: card {card_code} has waited {w} min for a gate slot (limit {l} min); a slot may be held by a process that never ended ({holder}). {running} gate(s) hold slots now.", card_code = crate::store::code_of(card))
        }
    })
}

static NOTICED: Mutex<Option<HashSet<(i64, Cause)>>> = Mutex::new(None);

/// True the first time `cause` is told for `card`; `forget` resets the card.
pub fn first_notice(card: i64, cause: Cause) -> bool {
    NOTICED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(HashSet::new).insert((card, cause))
}

pub fn forget(card: i64) {
    if let Some(s) = NOTICED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
        s.retain(|(c, _)| *c != card);
    }
}

/// One row of the process table: (pid, parent, run time secs, command, cwd, cpu %).
pub type Row = (u32, u32, u64, String, String, f32);

/// Reads the gate trees out of a process table: every process whose command carries the gate marker is a leader.
pub fn holders_in(table: &[Row]) -> Vec<Holder> {
    let marker = crate::resources::GATE_MARK;
    let four: Vec<(u32, u32, u64, String)> = table.iter().map(|(p, pp, s, c, ..)| (*p, *pp, *s, c.clone())).collect();
    table
        .iter()
        // A gate shell forks a subshell with the same command line: one holder a gate.
        .filter(|(_, ppid, _, cmd, ..)| cmd.contains(marker) && !table.iter().any(|p| p.0 == *ppid && p.3.contains(marker)))
        .map(|(pid, _, age, cmd, cwd, _)| {
            let card = cmd.rfind(marker).and_then(|m| cmd[m + marker.len()..].trim().strip_prefix('#')).and_then(|n| n.trim().parse().ok());
            let tree = descendants(table, *pid);
            let cpu: f32 = table.iter().filter(|r| tree.contains(&r.0)).map(|r| r.5).sum();
            let parts: Vec<&str> = cwd.rsplit('/').filter(|s| !s.is_empty()).take(2).collect();
            Holder { pid: *pid, card, dir: parts.into_iter().rev().collect::<Vec<_>>().join("/"), step: super::deepest_command(&four, *pid), age: Duration::from_secs(*age), busy: cpu >= BUSY_CPU_PCT }
        })
        .collect()
}

/// `root` and every process below it.
pub fn descendants(table: &[Row], root: u32) -> Vec<u32> {
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        let cur = out[i];
        let kids: Vec<u32> = table.iter().filter(|r| r.1 == cur && !out.contains(&r.0)).map(|r| r.0).collect();
        out.extend(kids);
        i += 1;
    }
    out
}

/// Samples the process table twice, [`SAMPLE_WINDOW`] apart, so the CPU figures cover that window.
pub fn sample_table() -> Vec<Row> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    let kind = ProcessRefreshKind::new().with_cmd(UpdateKind::Always).with_cwd(UpdateKind::Always).with_cpu();
    let mut sys = sysinfo::System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, kind);
    std::thread::sleep(SAMPLE_WINDOW);
    sys.refresh_processes_specifics(ProcessesToUpdate::All, kind);
    sys.processes()
        .values()
        .map(|p| {
            (
                p.pid().as_u32(),
                p.parent().map_or(0, sysinfo::Pid::as_u32),
                p.run_time(),
                p.cmd().iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" "),
                p.cwd().map_or_else(String::new, |c| c.to_string_lossy().into_owned()),
                p.cpu_usage(),
            )
        })
        .collect()
}

/// Whether gate trees can be told apart in the process list on this platform (the marker is a shell comment).
pub const INSPECTABLE: bool = cfg!(unix);

/// The watcher goes on only while this card's own ticket still waits (a served card is running, not stuck). Without a ticket
/// (0) it falls back to someone waiting at all.
pub fn keep_watching(ticket: u64, waiting: usize) -> bool {
    if ticket == 0 { waiting > 0 } else { super::ticket_waits(ticket) }
}

/// Watches a card that passed the wait limit: every [`RECHECK`] it looks at the holder and tells the coordinator, once per
/// cause, until the line is empty. Runs on its own thread (the sample sleeps).
pub fn watch(project: std::path::PathBuf, card: i64, limit: Duration, ticket: u64) {
    let _ = std::thread::Builder::new().name("moe-gate-stuck".into()).spawn(move || {
        let began = std::time::Instant::now();
        let mut tracker = IdleTracker::default();
        let max = Duration::from_hours(6);
        loop {
            let (running, waiting) = (super::gates_running(), super::gates_waiting());
            if !keep_watching(ticket, waiting) || began.elapsed() > max {
                return;
            }
            let table = if INSPECTABLE { sample_table() } else { Vec::new() };
            // A gate that holds a Moe slot while it waits for the machine is not a leak: say what it waits for (card #822).
            let j = match super::heavy::wait_now() {
                Some(hold) => Judgement::Machine(hold),
                None => judge(super::gate_disk::disk_wait_now(), running, waiting, INSPECTABLE, &holders_in(&table), &mut tracker, began.elapsed().as_secs()),
            };
            if let Some(cause) = j.cause()
                && first_notice(card, cause)
                && let Some(text) = notice(card, limit + began.elapsed(), limit, running, &j)
            {
                tracing::warn!(card, ?cause, "gate slot wait past the limit");
                super::push_gate_notice(&project, text);
                if cause != Cause::Queue {
                    return;
                }
            }
            std::thread::sleep(RECHECK);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const GIB: u64 = 1 << 30;

    fn holder(pid: u32, busy: bool) -> Holder {
        Holder { pid, card: Some(5), dir: "moe-x/card-5".into(), step: Some("cargo nextest run".into()), age: Duration::from_mins(25), busy }
    }

    fn told(j: &Judgement, running: usize) -> String {
        notice(7, Duration::from_hours(1), Duration::from_hours(1), running, j).unwrap()
    }

    #[test]
    fn a_long_line_behind_a_live_gate_says_who_holds_the_slot_and_how_many_wait() {
        let mut t = IdleTracker::default();
        let j = judge(None, 1, 4, true, &[holder(10, true)], &mut t, 0);
        let text = told(&j, 1);
        assert!(text.contains("card #5") && text.contains("cargo nextest run") && text.contains("25 min"), "{text}");
        assert!(text.contains("3 gate(s) wait in front of it"), "{text}");
        assert!(!text.contains("never ended") && !text.contains("stuck"), "{text}");
        assert_eq!(j.cause(), Some(Cause::Queue));
    }

    #[test]
    fn a_wait_for_the_machine_is_its_own_cause_and_accuses_nobody() {
        let hold = crate::task_queue::Hold::Refused(crate::task_queue::Refusal::Load { load: 40.0, max: 15.0, cores: 10 });
        let j = Judgement::Machine(hold);
        assert_eq!(j.cause(), Some(Cause::Machine));
        let text = told(&j, 1);
        assert!(text.contains("not leaked") && text.contains("load 40 acima de 15"), "{text}");
        assert!(!text.contains("stuck"), "{text}");
    }

    #[test]
    fn a_full_disk_names_the_disk_and_is_its_own_cause() {
        let mut t = IdleTracker::default();
        let j = judge(Some((3 * GIB, 10 * GIB)), 0, 6, true, &[], &mut t, 0);
        let text = told(&j, 0);
        assert!(text.contains("esperando disco: 3.0 GiB livres, precisa de 10.0 GiB"), "{text}");
        assert!(!text.contains("never ended"), "{text}");
        assert_eq!(j.cause(), Some(Cause::Disk));
    }

    #[test]
    fn a_holder_idle_for_the_limit_is_a_leak_with_its_pid_and_the_old_phrase() {
        let mut t = IdleTracker::default();
        let h = holder(4242, false);
        assert_eq!(judge(None, 1, 2, true, std::slice::from_ref(&h), &mut t, 0), Judgement::Wait, "a first look never accuses");
        assert_eq!(judge(None, 1, 2, true, std::slice::from_ref(&h), &mut t, 300), Judgement::Wait, "5 min idle is under the limit");
        let j = judge(None, 1, 2, true, std::slice::from_ref(&h), &mut t, 600);
        let text = told(&j, 1);
        assert!(text.contains("a slot may be held by a process that never ended"), "{text}");
        assert!(text.contains("pid 4242"), "{text}");
        assert_eq!(j.cause(), Some(Cause::Leak));
    }

    #[test]
    fn a_busy_look_resets_the_idle_clock() {
        let mut t = IdleTracker::default();
        judge(None, 1, 2, true, &[holder(1, false)], &mut t, 0);
        judge(None, 1, 2, true, &[holder(1, true)], &mut t, 500);
        assert_eq!(judge(None, 1, 2, true, &[holder(1, false)], &mut t, 700), Judgement::Wait);
    }

    #[test]
    fn no_gate_process_for_the_limit_is_a_leak_without_a_pid() {
        let mut t = IdleTracker::default();
        assert_eq!(judge(None, 1, 2, true, &[], &mut t, 0), Judgement::Wait, "an integrate may be merging for a moment");
        let j = judge(None, 1, 2, true, &[], &mut t, 700);
        let text = told(&j, 1);
        assert!(text.contains("never ended") && text.contains("no gate process"), "{text}");
    }

    #[test]
    fn where_processes_cannot_be_read_nobody_is_accused() {
        let mut t = IdleTracker::default();
        let j = judge(None, 1, 3, false, &[], &mut t, 0);
        assert!(!told(&j, 1).contains("never ended"));
    }

    #[test]
    fn the_watcher_stops_once_its_card_is_served() {
        let _q = super::super::queue_test_lock();
        let (release, held) = (std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)), std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        let holders: Vec<_> = (0..2)
            .map(|_| {
                let (release, held) = (release.clone(), held.clone());
                super::super::run_in_gate_slot(|| {}, move || {
                    held.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    while !release.load(std::sync::atomic::Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                })
            })
            .collect();
        while held.load(std::sync::atomic::Ordering::SeqCst) < 2 {
            std::thread::sleep(Duration::from_millis(10));
        }
        let seen = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let s = seen.clone();
        let rx = super::super::run_in_gate_slot_watched(Some((Duration::from_millis(100), Box::new(move || s.store(super::super::waiting_ticket(), std::sync::atomic::Ordering::SeqCst)))), || {}, || 1);
        while seen.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
        let ticket = seen.load(std::sync::atomic::Ordering::SeqCst);
        assert!(keep_watching(ticket, 1), "still in line");
        release.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(futures::executor::block_on(rx).unwrap(), 1);
        assert!(!keep_watching(ticket, 5), "served: other cards still waiting must not keep it going");
        for h in holders {
            futures::executor::block_on(h).unwrap();
        }
    }

    #[test]
    fn one_notice_per_card_and_cause_and_the_disk_enospc_set_is_separate() {
        assert!(first_notice(990_101, Cause::Queue));
        assert!(!first_notice(990_101, Cause::Queue));
        assert!(first_notice(990_101, Cause::Disk), "another cause still goes");
        assert!(first_notice(990_101, Cause::Leak));
        // ADR 0088's ENOSPC notice keeps its own once-per-card set.
        assert!(super::super::gate_disk::first_enospc(990_101));
        assert!(!first_notice(990_101, Cause::Disk));
        forget(990_101);
        assert!(first_notice(990_101, Cause::Disk));
        forget(990_101);
        super::super::gate_disk::forget_card(990_101);
    }

    #[test]
    fn the_process_table_gives_the_gate_tree_its_card_step_and_cpu() {
        let table: Vec<Row> = vec![
            (100, 1, 1500, "sh -c (cargo nextest run) 2>&1 # moe-gate #5".into(), "/w/moe-x/card-5".into(), 0.0),
            (101, 100, 1400, "cargo nextest run".into(), "/w/moe-x/card-5".into(), 0.0),
            (102, 101, 1300, "rustc --crate-name foo".into(), "/w/moe-x/card-5".into(), 80.0),
            (200, 1, 900, "vim".into(), "/home".into(), 90.0),
        ];
        let h = holders_in(&table);
        assert_eq!(h.len(), 1);
        assert_eq!((h[0].pid, h[0].card, h[0].busy), (100, Some(5), true));
        assert_eq!(h[0].dir, "moe-x/card-5");
        assert_eq!(h[0].step.as_deref(), Some("rustc --crate-name foo"));
    }
}
