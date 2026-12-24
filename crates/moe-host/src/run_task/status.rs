//! The state of every queue (card #824): the memory snapshot the composer's item reads ([`view`]) and `status.txt`, the same
//! state as a file an agent can `cat` without calling a tool ([`status_path`]). Both cover the `run_task` runs, the queues of each kind,
//! the machine's heavy queue and the gates and integrates Moe runs itself.

use std::sync::Mutex;

use moe_core::tasks::Kind;
use moe_core::tasks::record::{Progress, Record, State, Why, why_text};
use moe_core::tasks::view::{QueueSum, RemoteSum, TaskItem, TasksView};

use crate::orchestra::heavy::{self, Phase, Wait};
use crate::task_queue::{self, Queue};

/// `$TMPDIR/moe-queues-<uid>/status.txt`.
pub fn status_path() -> std::path::PathBuf {
    task_queue::base().join("status.txt")
}

static VIEW: Mutex<Option<TasksView>> = Mutex::new(None);
/// The counts of the queues, read from disk every 2 s (cap, held, waiting by queue name).
static COUNTS: Mutex<Vec<(String, usize, usize, usize)>> = Mutex::new(Vec::new());
static LAST_TEXT: Mutex<String> = Mutex::new(String::new());

/// The last view, from memory only (the UI reads this).
pub fn view() -> TasksView {
    VIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().unwrap_or_default()
}

/// A gate's phase as the item shows it: the reason it waits, or what it runs.
pub fn gate_item(t: &heavy::TaskState, now: i64) -> TaskItem {
    let (state, why, progress) = match &t.phase {
        Phase::Waiting(Wait::GateSlot { running, cap }) => (State::Queued, Some(Why::GateSlot { running: *running, cap: *cap }), None),
        Phase::Waiting(Wait::Disk { free, need }) => (State::Queued, Some(Why::Disk { free: *free, need: *need }), None),
        Phase::Waiting(Wait::DiskSerial) => (State::Queued, Some(Why::DiskSerial), None),
        Phase::Waiting(Wait::Machine(h)) => (State::Queued, Some(super::runner_why("heavy", h)), None),
        Phase::Merging => (State::Running, None, Some(Progress { phase: "Merging".into(), ..Progress::default() })),
        Phase::Running { step } => (State::Running, None, Some(Progress { phase: step_phase(step.as_deref()).into(), ..Progress::default() })),
    };
    let integrate = t.priority == task_queue::Priority::Integrate;
    TaskItem {
        id: format!("gate-{}", t.id),
        label: t.host.as_ref().map_or_else(|| t.label.clone(), |h| format!("{} · {h}", t.label)),
        args: String::new(),
        kind: if integrate { Kind::Bundle } else { Kind::Test },
        state,
        why,
        progress,
        secs: (now - t.queued_at).max(0),
        ended_ago: None,
        session: None,
        card: t.card,
        host: t.host.clone(),
        moe: true,
        log: None,
        result: None,
        errors: vec![],
    }
}

/// The phase word of a gate step (`cargo clippy ...` → `Clippy`).
fn step_phase(step: Option<&str>) -> &'static str {
    let s = step.unwrap_or_default();
    if s.contains("clippy") {
        "Clippy"
    } else if s.contains("nextest") || s.contains(" test") {
        "Testing"
    } else if s.contains("build") || s.contains("check") {
        "Building"
    } else {
        "Running"
    }
}

/// A run as the item shows it.
pub fn run_item(r: &Record, now: i64) -> TaskItem {
    TaskItem {
        id: r.id.clone(),
        label: r.remote().map_or_else(|| r.name.clone(), |h| format!("{} · {h}", r.name)),
        args: r.args.clone(),
        kind: r.kind,
        state: r.state,
        why: r.why.clone(),
        progress: r.progress.clone(),
        secs: r.secs(now),
        ended_ago: r.ended.map(|e| (now - e).max(0)),
        session: r.session.clone(),
        card: r.card,
        host: r.remote().map(String::from),
        moe: false,
        log: Some(r.log.clone()),
        result: r.result.clone(),
        errors: r.errors.clone(),
    }
}

/// Builds the view from the runs, Moe's gates and the counts read last.
pub fn build(runs: &[Record], gates: &[heavy::TaskState], counts: &[(String, usize, usize, usize)], heavy_counts: (usize, usize, usize), now: i64) -> TasksView {
    let mut items: Vec<TaskItem> = runs.iter().map(|r| run_item(r, now)).collect();
    items.extend(gates.iter().map(|g| gate_item(g, now)));
    let mut queues: Vec<QueueSum> = Vec::new();
    for kind in Kind::ALL {
        let of: Vec<&Record> = runs.iter().filter(|r| r.kind == kind && r.remote().is_none()).collect();
        if of.is_empty() {
            continue;
        }
        let name = kind.queue();
        let (cap, held, waiting) = counts.iter().find(|(n, ..)| n == name).map_or((kind.default_cap(), 0, 0), |(_, c, h, w)| (*c, *h, *w));
        let running_here = of.iter().filter(|r| r.state == State::Running).count();
        let waiting_here = of.iter().filter(|r| r.state == State::Queued).count();
        let last = of.iter().filter(|r| r.state.ended()).max_by_key(|r| r.ended).map(|r| (r.state, (now - r.ended.unwrap_or(now)).max(0)));
        queues.push(QueueSum { kind, running: held.max(running_here), cap, waiting: waiting.max(waiting_here), last });
    }
    let mut remotes: std::collections::BTreeMap<&str, (usize, usize)> = std::collections::BTreeMap::new();
    for (name, state) in items.iter().filter(|i| !i.state.ended()).filter_map(|i| Some((i.host.as_deref()?, i.state))) {
        let (running, waiting) = remotes.entry(name).or_default();
        *(if state == State::Running { running } else { waiting }) += 1;
    }
    let remotes = remotes.into_iter().map(|(name, (running, waiting))| RemoteSum { name: name.into(), running, waiting }).collect();
    TasksView { items, queues, heavy: heavy_counts, remotes }
}

/// The text of `status.txt`.
pub fn text(v: &TasksView, runs: &[Record], stamp: &str) -> String {
    let mut s = format!("moe queues · {stamp}\n(this file is rewritten on every change; read a run's log or .summary.txt for details)\n\n");
    let (held, cap, waiting) = v.heavy;
    s.push_str(&format!("heavy (machine-wide, ADR 0114): {held}/{cap} running · {waiting} waiting\n"));
    for q in &v.queues {
        s.push_str(&format!("{}: {}/{} running · {} waiting\n", q.kind.queue(), q.running, q.cap, q.waiting));
    }
    for m in &v.remotes {
        s.push_str(&format!("{} (remote): {} running · {} waiting\n", m.name, m.running, m.waiting));
    }
    if !v.items.is_empty() {
        s.push('\n');
    }
    for i in &v.items {
        let what = match (&i.state, &i.why, &i.progress) {
            (State::Queued, Some(w), _) => why_text(w),
            (State::Queued, None, _) => "queued".into(),
            (State::Running, _, Some(p)) => p.line(),
            (st, ..) => st.word().into(),
        };
        let who = i.card.map_or_else(String::new, |c| format!(" {c_code}", c_code = crate::store::code_of(c)));
        let log = runs.iter().find(|r| r.id == i.id).map_or_else(String::new, |r| format!("\n    log: {}", r.log));
        s.push_str(&format!("[{}] {} {}{who} — {what}{log}\n", i.kind.queue(), i.id, i.label));
    }
    s
}

/// Refreshes the view (memory) and, when the state changed, `status.txt`. `read_counts` also reads the queues' directories (every
/// 2 s; I/O, on the monitor thread).
pub fn refresh(now: i64, read_counts: bool) {
    let runs = super::tracked();
    if read_counts {
        // A file that does not parse keeps the last names; Settings → Machines says what is wrong with it.
        if let Ok(hosts) = super::remote::hosts() {
            super::remote::set_known(hosts.into_keys().collect());
        }
        let mut counts = Vec::new();
        for kind in Kind::ALL {
            if !runs.iter().any(|r| r.kind == kind) || kind.per_project() {
                continue;
            }
            let q = Queue::named(kind.queue());
            counts.push((kind.queue().to_string(), q.cap().unwrap_or(kind.default_cap()), q.held(), q.line().len()));
        }
        *COUNTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = counts;
    }
    let counts = COUNTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    let hs = heavy::snapshot().status;
    let v = build(&runs, &heavy::tasks(), &counts, (hs.held, hs.cap, hs.waiting), now);
    // status.txt: only when something other than the clock changed.
    let body = text(&v, &runs, "");
    let changed = {
        let mut last = LAST_TEXT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let c = *last != body;
        if c {
            last.clone_from(&body);
        }
        c
    };
    if changed && (!v.items.is_empty() || status_path().exists()) {
        let stamp = jiff::Timestamp::from_second(now).map_or_else(|_| now.to_string(), |t| t.to_string());
        let full = text(&v, &runs, &stamp);
        let path = status_path();
        let tmp = path.with_extension(format!("txt.{}", std::process::id()));
        if task_queue::ensure_private(&task_queue::base()).is_ok() && std::fs::write(&tmp, full).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
    *VIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(v);
}
