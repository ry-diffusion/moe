//! A card gate that outlives Moe (MOE-1314): its shell is detached and writes its output and exit code to files, and a record on the
//! disk says what it tests, so the next start follows it instead of starting over. Over ssh it is the same shell: it holds the pipe the
//! machine watches. Integrate gates are not held: they die with Moe and `resume` undoes their merge.
//!
//! shortcut: nobody enforces the timeout while Moe is closed (it is applied when the gate is followed again); put a watchdog in the
//! shell if a hung gate with Moe closed ever matters.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;

use moe_core::tasks::shell::quote;
use serde::{Deserialize, Serialize};

/// Past this a record is ignored.
const TOO_OLD_SECS: i64 = 24 * 3600;
const POLL: Duration = Duration::from_millis(100);
const UNREAD_TRIES: u32 = 40;
const UNREAD_WAIT: Duration = Duration::from_millis(25);

/// What a card gate must match to be the one already running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keep {
    pub card: i64,
    pub epoch: i64,
    pub head: String,
    /// Of the run that asks ([`super::gate_guard::generation`]).
    pub generation: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    id: String,
    pid: u32,
    head: String,
    epoch: i64,
    plan: String,
    started: i64,
}

#[derive(Debug, PartialEq, Eq)]
enum State {
    Running,
    Ended(i32),
    Gone,
}

fn root() -> PathBuf {
    crate::settings::data_dir().join("gates")
}

fn card_dir(card: i64) -> PathBuf {
    root().join(format!("card-{card}"))
}

fn read(card: i64) -> Option<Record> {
    let path = card_dir(card).join("record.json");
    let text = std::fs::read_to_string(&path).ok()?;
    match serde_json::from_str::<Record>(&text) {
        Ok(r) if moe_db::now() - r.started <= TOO_OLD_SECS => Some(r),
        Ok(r) => {
            tracing::warn!(card, started = r.started, "gate record too old: ignored");
            None
        }
        Err(e) => {
            tracing::warn!(card, path = %path.display(), error = %e, "gate record is broken: ignored");
            None
        }
    }
}

fn exit_code(card: i64, id: &str) -> Option<i32> {
    std::fs::read_to_string(card_dir(card).join(format!("{id}.exit"))).ok()?.trim().parse().ok()
}

fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: signal 0 only asks whether the process exists.
        #[allow(unsafe_code)]
        unsafe {
            i32::try_from(pid).is_ok_and(|p| libc::kill(p, 0) == 0)
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

/// The record's pid may have been given to another process since: its command line names the run. On a busy machine that line cannot
/// be read for a moment, and a living gate taken for a dead one would be started twice.
fn is_ours(r: &Record) -> bool {
    for _ in 0..UNREAD_TRIES {
        if let Some(line) = last_argument(r.pid) {
            return line.contains(&r.id);
        }
        if !alive(r.pid) {
            return false;
        }
        std::thread::sleep(UNREAD_WAIT);
    }
    tracing::warn!(pid = r.pid, "the command line of a gate's process cannot be read: taken for another's");
    false
}

fn last_argument(pid: u32) -> Option<String> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    let mut sys = sysinfo::System::new();
    let pid = Pid::from_u32(pid);
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), ProcessRefreshKind::new().with_cmd(UpdateKind::Always));
    sys.process(pid).and_then(|p| p.cmd().last()).map(|a| a.to_string_lossy().into_owned())
}

fn state(card: i64, r: &Record) -> State {
    if let Some(code) = exit_code(card, &r.id) {
        return State::Ended(code);
    }
    if alive(r.pid) && is_ours(r) {
        return State::Running;
    }
    // It may have ended between the two looks.
    exit_code(card, &r.id).map_or(State::Gone, State::Ended)
}

#[allow(unsafe_code)]
fn kill_group(pid: u32) {
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(pid) {
        // SAFETY: a plain libc call; the pid is a gate shell that leads its own group.
        unsafe { libc::killpg(pid, libc::SIGKILL) };
    }
    #[cfg(not(unix))]
    let _ = pid;
}

/// Whether the gate of this card, commit and epoch still runs, or ended with its result unread. The plan is compared later
/// ([`take_up`]), by the thread that can read it.
pub fn held(card: i64, head: &str, epoch: i64) -> bool {
    read(card).is_some_and(|r| r.head == head && r.epoch == epoch && state(card, &r) != State::Gone)
}

/// Whether the gate on the disk is the one `keep` and `plan` ask for. Any other is stopped and forgotten, so a card never has two.
pub fn take_up(keep: &Keep, plan: &str) -> bool {
    if let Some(r) = read(keep.card)
        && r.head == keep.head
        && r.epoch == keep.epoch
        && r.plan == plan
        && state(keep.card, &r) != State::Gone
    {
        return true;
    }
    if let Some(r) = read(keep.card) {
        tracing::warn!(card = keep.card, pid = r.pid, alive = alive(r.pid), same_commit = r.head == keep.head, same_epoch = r.epoch == keep.epoch, same_plan = r.plan == plan, "the gate on the disk is not taken up");
    }
    if read(keep.card).is_some_and(|r| r.head == keep.head && r.epoch == keep.epoch && r.plan != plan) {
        // `held` let the restart through for this commit; a redo for another plan counts like any other.
        crate::store::log_card("gate log", keep.card, "gate", &format!("the gate plan changed since that gate started: running the gates again ({})", super::resume::RESUMED));
    }
    forget(keep.card);
    false
}

/// What the card's gate said up to now, while there is one.
pub fn so_far(card: i64) -> Option<String> {
    let r = read(card).filter(|r| state(card, r) != State::Gone)?;
    std::fs::read_to_string(card_dir(card).join(format!("{}.out", r.id))).ok()
}

/// Stops the card's held gate, if it runs, and drops its files.
pub fn forget(card: i64) {
    if let Some(r) = read(card)
        && state(card, &r) == State::Running
    {
        tracing::info!(card, pid = r.pid, "stopping the card's gate");
        kill_group(r.pid);
    }
    let _ = std::fs::remove_dir_all(card_dir(card));
}

/// The cards with a record.
pub fn cards() -> Vec<i64> {
    let Ok(dir) = std::fs::read_dir(root()) else { return vec![] };
    dir.flatten().filter_map(|e| e.file_name().to_str()?.strip_prefix("card-")?.parse().ok()).collect()
}

/// The shells of the held gates: not orphans to reap, although their Moe is gone.
pub fn live_pids() -> Vec<u32> {
    cards().into_iter().filter_map(|c| read(c).filter(|r| state(c, r) == State::Running).map(|r| r.pid)).collect()
}

thread_local! {
    /// Lock files the next gate of this thread keeps open, so its slot on another machine stays taken while Moe is closed.
    static SLOTS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}

/// Only for a gate on another machine: what runs here is git and ssh, which leave no daemon behind to hold the slot.
pub fn keep_locks(fds: Vec<i32>) {
    SLOTS.with(|s| *s.borrow_mut() = fds);
}

/// The script of the detached shell: `line` with its output and exit code in the files of run `id`.
fn script(dir: &Path, id: &str, line: &str, marker: &str) -> String {
    let file = |ext: &str| quote(&dir.join(format!("{id}.{ext}")).display().to_string());
    format!("(\n{line}\n) > {out} 2>&1\necho $? > {tmp} && mv {tmp} {exit}{marker}", out = file("out"), tmp = file("tmp"), exit = file("exit"))
}

/// Follows the gate of `keep`, or starts it: `command` makes the shell for the script it is given (env and folder set).
pub fn run(keep: &Keep, plan: &str, line: &str, marker: &str, command: impl FnOnce(&str) -> Command, timeout: Duration, on_timeout: &dyn Fn(u32)) -> Result<(ExitStatus, String, String), String> {
    let record = if take_up(keep, plan) { read(keep.card) } else { None };
    let record = match record {
        Some(r) => {
            tracing::info!(card = keep.card, pid = r.pid, "taking up the gate already started");
            r
        }
        // The card may have left between the look that found its gate and this one: the gate was stopped then, and another is not wanted.
        None if !super::gate_guard::is_current(keep.card, keep.generation) => return Err("gates cancelled: the card left validating".into()),
        None => start(keep, plan, line, marker, command)?,
    };
    follow(keep.card, &record, timeout, on_timeout)
}

fn start(keep: &Keep, plan: &str, line: &str, marker: &str, command: impl FnOnce(&str) -> Command) -> Result<Record, String> {
    let dir = card_dir(keep.card);
    std::fs::create_dir_all(&dir).map_err(|e| format!("gates did not start: {e}"))?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let id = format!("run-{nanos}");
    let mut c = command(&script(&dir, &id, line, marker));
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    crate::run_task::runner::own_session(&mut c);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        let fds = SLOTS.with(|s| std::mem::take(&mut *s.borrow_mut()));
        // SAFETY: fcntl in the child before exec, on descriptors this process holds; only their close-on-exec flag changes, there.
        #[allow(unsafe_code)]
        unsafe {
            c.pre_exec(move || {
                for &fd in &fds {
                    libc::fcntl(fd, libc::F_SETFD, 0);
                }
                Ok(())
            });
        }
    }
    let mut child = c.spawn().map_err(|e| format!("gates did not start: {e}"))?;
    let record = Record { id, pid: child.id(), head: keep.head.clone(), epoch: keep.epoch, plan: plan.to_string(), started: moe_db::now() };
    // Reaped here so that no zombie looks alive.
    std::thread::Builder::new().name("moe-gate-wait".into()).spawn(move || child.wait()).map_err(|e| format!("gates: {e}"))?;
    let json = serde_json::to_string(&record).unwrap_or_default();
    if let Err(e) = std::fs::write(dir.join("record.tmp"), json).and_then(|()| std::fs::rename(dir.join("record.tmp"), dir.join("record.json"))) {
        tracing::warn!(card = keep.card, error = %e, "gate record not written: a restart starts this gate over");
    }
    Ok(record)
}

fn follow(card: i64, r: &Record, timeout: Duration, on_timeout: &dyn Fn(u32)) -> Result<(ExitStatus, String, String), String> {
    let deadline = u64::try_from(r.started).unwrap_or(0) + timeout.as_secs();
    let code = loop {
        if let Some(code) = exit_code(card, &r.id) {
            break Some(code);
        }
        if !alive(r.pid) {
            break exit_code(card, &r.id);
        }
        if u64::try_from(moe_db::now()).unwrap_or(0) >= deadline {
            on_timeout(r.pid);
            kill_group(r.pid);
            return Err(format!("gates timed out after {}s", timeout.as_secs()));
        }
        std::thread::sleep(POLL);
    };
    let out = std::fs::read(card_dir(card).join(format!("{}.out", r.id))).map_or_else(|_| String::new(), |b| String::from_utf8_lossy(&b).into_owned());
    Ok((status(code), out, String::new()))
}

/// No exit code means the shell itself was killed.
#[cfg(unix)]
fn status(code: Option<i32>) -> ExitStatus {
    use std::os::unix::process::ExitStatusExt as _;
    ExitStatus::from_raw(code.map_or(9, |c| c << 8))
}

#[cfg(windows)]
fn status(code: Option<i32>) -> ExitStatus {
    use std::os::windows::process::ExitStatusExt as _;
    ExitStatus::from_raw(code.map_or(1, |c| c as u32))
}
