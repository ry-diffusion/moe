//! `run_task` (card #824, ADR 0115): heavy and side-effecting commands (lint, build, test, typecheck, bench, bundle, migrations,
//! deploy) run as tasks of the machine-wide queues of ADR 0114 instead of in the agent's shell.
//!
//! - A task is declared in the project's `.moe/tasks.toml` (or is one of Moe's defaults for Rust and Node): [`project_tasks`].
//! - [`start`] writes the run's record (`<id>.json`) and starts a detached runner process (`moe task-run`, [`runner`]): it waits in the
//!   queue of its kind (`Queue::named(<kind>)`, per project for deploys and migrations), then in the heavy queue for builds and tests,
//!   runs the command, writes the full log (`<id>-<name>.txt`, no ANSI), the progress at most 8 times a second, and the
//!   `.summary.txt` at the end. It does not belong to the agent: a stopped agent, an ended turn or a restarted Moe leave it running.
//! - [`monitor`] reads the records of the live runs and tells the Host what changed (the state messages to the model), keeps the
//!   memory snapshot the composer's item reads ([`snapshot`]), and rewrites `status.txt` with every queue.
//! - The `run_task` setting (on by default) and a project's `enforce = false` turn the refusal of direct runs off ([`enforced`]);
//!   turning the setting off cancels the queued runs and removes the logs ([`disable_cleanup`]).
//!
//! Files live under the private queue directory of ADR 0114 (`$TMPDIR/moe-queues-<uid>/tasks/<project>/`), never in the worktree;
//! only what the user's own commands printed is written there (no account, HTTP cache or conversation).

pub mod guard;
pub mod host;
#[cfg(unix)]
pub mod line;
pub mod remote;
pub mod runner;
pub mod status;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use moe_core::tasks::record::{Record, State, Why};
use moe_core::tasks::{self, Kind};

use crate::task_queue;

/// The setting that turns `run_task` (the tool and the refusal of direct runs) on or off; on when unset.
pub const SETTING: &str = "run_task";

/// Runs and logs older than this are removed (and at most [`KEEP_RUNS`] per project are kept).
pub const KEEP_SECS: i64 = 7 * 24 * 3600;
pub const KEEP_RUNS: usize = 50;

/// How long an ended run stays in the composer's item ("used recently").
pub const RECENT_SECS: i64 = 10 * 60;

/// Whether `run_task` is on (the `run_task` setting; on unless "off").
pub fn enabled() -> bool {
    enabled_from(crate::store::setting(SETTING).as_deref())
}

fn enabled_from(v: Option<&str>) -> bool {
    !matches!(v.map(str::trim), Some("off" | "false" | "0"))
}

/// Turns `run_task` on or off (the setting only; it is cached at once). Turning it off must be followed by [`disable_cleanup`], off the
/// UI thread: it cancels every queued or running run and removes the logs, so nothing is left behind.
pub fn set_enabled(on: bool) {
    tracing::info!(on, "run_task setting");
    crate::store::set_setting("run_task", SETTING, if on { "on" } else { "off" });
}

// ---- where things are ------------------------------------------------------------------------------------------------------

/// Every project's runs: `<queue base>/tasks`.
pub fn tasks_root() -> PathBuf {
    task_queue::base().join("tasks")
}

/// A project's name on disk: its folder name and a short hash of its path (two folders with one name never share).
pub fn slug(project: &Path) -> String {
    use sha2::Digest as _;
    let name: String = project.file_name().map_or_else(|| "root".into(), |n| n.to_string_lossy().into_owned()).chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(40).collect();
    let h = sha2::Sha256::digest(project.to_string_lossy().as_bytes());
    format!("{name}-{:02x}{:02x}{:02x}{:02x}", h[0], h[1], h[2], h[3])
}

/// A project's run directory.
pub fn project_dir(project: &Path) -> PathBuf {
    tasks_root().join(slug(project))
}

pub use moe_core::tasks::load::{ProjectTasks, detect, enforced, project_root, project_tasks};
pub use runner::why_of as runner_why;

/// The queue directory of a kind: one per machine, or one per project for deploys and migrations.
pub fn queue_name(kind: Kind, project: &Path) -> String {
    if kind.per_project() { format!("{}-{}", kind.queue(), slug(project)) } else { kind.queue().to_string() }
}

// ---- starting a run --------------------------------------------------------------------------------------------------------

/// What `run_task` was asked for.
#[derive(Debug, Clone)]
pub struct Ask {
    pub name: String,
    pub args: String,
    pub cwd: PathBuf,
    pub session: Option<String>,
    pub card: Option<i64>,
    /// The session's permission mode (`bypassPermissions` lets a confirmed task through, as a direct run went before).
    pub perm_mode: String,
    /// The machine asked for in the call: a name of the user's hosts file, or `local`. It wins over the task's own `on`.
    pub on: Option<String>,
}

/// The `perm_mode` of an [`Ask`] the user said yes to: a task that asks for approval runs, and nothing else changes.
pub const APPROVED: &str = "approved";

/// Why a run was not started.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StartError {
    #[error("run_task is turned off in Moe's settings: run the command in your shell")]
    Off,
    #[error("no task named {name:?} in {root}. Tasks: {names}. Declare it in .moe/tasks.toml ([[task]] name = \"...\" cmd = \"... ${{args}}\")")]
    Unknown { name: String, root: String, names: String },
    #[error("args must be one line")]
    Multiline,
    #[error("{0}")]
    Refused(String),
    /// The task runs only with the user's yes.
    #[error("{0}")]
    NeedsApproval(String),
    #[error("could not start the task: {0}")]
    Io(String),
}

/// A short id, unique on this machine and sortable by time.
pub fn new_id() -> String {
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) % 100;
    format!("{}{n:02}", to_base36(ms))
}

fn to_base36(mut n: u128) -> String {
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut s = Vec::new();
    while n > 0 {
        s.push(D[(n % 36) as usize]);
        n /= 36;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// Resolves a task and writes its record (queued), without starting anything: [`start`] does both.
pub fn prepare(ask: &Ask, rules: &[moe_core::permrules::PermRule]) -> Result<Record, StartError> {
    prepare_with(ask, rules, crate::orchestra::environment(&main_repo(&project_root(&ask.cwd))), remote::places)
}

/// Where a run goes: the machine's name and address (None, None: here; a name with no address: declared, not listed, so here).
///
/// The user's choice for the project (`env`, ADR 0134) is above the task's own `on`: only a task declared `on = "local"`, a deploy and a
/// migration stay here.
fn place(ask: &Ask, def: &tasks::TaskDef, env: Option<&String>, hosts: impl FnOnce() -> Result<remote::Hosts, String>) -> Result<(Option<String>, Option<String>), StartError> {
    let env = env.filter(|_| def.on.as_deref() != Some(remote::LOCAL) && !def.kind().per_project());
    if let (Some(env), Some(on)) = (env, ask.on.as_ref())
        && on != env
    {
        return Err(StartError::Refused(format!("the user set this project to run on {env}: call run_task without `on`")));
    }
    let Some(name) = env.or(ask.on.as_ref()).or(def.on.as_ref()).filter(|n| *n != remote::LOCAL) else { return Ok((None, None)) };
    if def.kind().per_project() {
        return Err(StartError::Refused(format!("`{}` is a {}: it only runs on this machine", def.name, def.kind().queue())));
    }
    let hosts = hosts().map_err(StartError::Refused)?;
    let target = hosts.get(name).cloned();
    if target.is_none() && (env.is_some() || ask.on.is_some()) {
        let known = hosts.keys().cloned().collect::<Vec<_>>().join(", ");
        return Err(StartError::Refused(format!("no machine named {name:?}. Listed by the user in {}: {}", remote::HOSTS_FILE, if known.is_empty() { "none" } else { &known })));
    }
    if target.is_some() && remote::checkout(&ask.cwd).is_none() {
        return Err(StartError::Refused("a task on another machine needs a git checkout: the code goes there by git".into()));
    }
    Ok((Some(name.clone()), target))
}

fn prepare_with(ask: &Ask, rules: &[moe_core::permrules::PermRule], env: Option<String>, hosts: impl Fn() -> Result<remote::Hosts, String>) -> Result<Record, StartError> {
    let mut r = prepare_one(ask, rules, env.clone(), &hosts)?;
    let tasks = project_tasks(&ask.cwd).tasks;
    let Some(name) = tasks.iter().find(|t| t.name == r.name).and_then(|t| t.needs.clone()) else { return Ok(r) };
    if tasks.iter().any(|t| t.name == name && t.needs.is_some()) {
        return Err(StartError::Refused(format!("`{}` needs `{name}`, which needs another task: only one step", r.name)));
    }
    // It goes where its own task goes: the call's `on` is about the task that was asked for. No session: only that one reports.
    let needed = prepare_one(&Ask { name, on: None, session: None, ..ask.clone() }, rules, env, &hosts)?;
    r.needed = Some(Box::new(needed));
    Ok(r)
}

fn not_words(bad: &str) -> StartError {
    StartError::Refused(format!("args must be plain words; run_task does not run shell operators (found {bad}). Quote a word that holds one, as in -E 'test(a) | test(b)'"))
}

fn prepare_one(ask: &Ask, rules: &[moe_core::permrules::PermRule], env: Option<String>, hosts: impl FnOnce() -> Result<remote::Hosts, String>) -> Result<Record, StartError> {
    if ask.args.contains('\n') {
        return Err(StartError::Multiline);
    }
    let p = project_tasks(&ask.cwd);
    let Some(def) = p.tasks.iter().find(|t| t.name == ask.name) else {
        let names = tasks::names(&p.tasks).join(", ");
        let mut e = StartError::Unknown { name: ask.name.clone(), root: p.root.display().to_string(), names: if names.is_empty() { "none".into() } else { names } };
        if let Some(err) = p.error {
            e = StartError::Refused(format!("{e}\n(.moe/tasks.toml has an error: {err})"));
        }
        return Err(e);
    };
    // The args are words, never shell: outside bypass mode an operator or a substitution would run a command nobody approved.
    let cmd = match tasks::shell::plain_words(&ask.args) {
        Ok(words) => def.render_words(&words),
        Err(_) if ask.perm_mode == "bypassPermissions" => def.render(&ask.args),
        Err(bad) => {
            return Err(not_words(&bad));
        }
    };
    let kind = def.kind();
    let project = p.root.display().to_string();
    let (host, target) = place(ask, def, env.as_ref(), hosts)?;
    // The project's confirmation rules still apply (a deploy that needed the user's approval still does).
    // On another machine a rule about ssh counts too.
    let over_ssh = host.as_ref().filter(|_| target.is_some()).map(|h| format!("ssh {h} {cmd}"));
    for line in std::iter::once(&cmd).chain(&over_ssh) {
        if let Some(rule) = moe_core::permrules::decide(rules, &project, &ask.cwd.display().to_string(), "Bash", Some(line))
            && rule.verdict == moe_core::permrules::Verdict::Deny
        {
            return Err(StartError::Refused(format!("a permission rule ({}) denies `{line}`; run_task does not lift it", rule.label())));
        }
    }
    if def.needs_confirm() {
        let allowed = moe_core::permrules::decide(rules, &project, &ask.cwd.display().to_string(), "Bash", Some(&cmd)).is_some_and(|r| r.verdict == moe_core::permrules::Verdict::Allow);
        if ask.perm_mode != "bypassPermissions" && ask.perm_mode != APPROVED && !allowed {
            return Err(StartError::NeedsApproval(format!(
                "`{}` is a {} and needs the user's approval: ask the user to approve it (a Bash({cmd}) allow rule, or bypass mode for this session) and call run_task again",
                def.name,
                kind.queue()
            )));
        }
    }
    let dir = project_dir(&p.root);
    let id = new_id();
    let stem = format!("{id}-{}", def.name);
    let now = moe_db::now();
    Ok(Record {
        id: id.clone(),
        name: def.name.clone(),
        kind,
        queue: match (&host, &target, remote::checkout(&ask.cwd)) {
            (Some(h), Some(_), Some((top, _))) => remote::queue_name(h, &top),
            _ => queue_name(kind, &p.root),
        },
        cmd,
        args: ask.args.trim().to_string(),
        cwd: ask.cwd.display().to_string(),
        project,
        session: ask.session.clone(),
        card: ask.card,
        log: dir.join(format!("{stem}.txt")).display().to_string(),
        summary: dir.join(format!("{stem}.summary.txt")).display().to_string(),
        state: State::Queued,
        why: None,
        progress: None,
        created: now,
        started: None,
        ended: None,
        exit: None,
        errors: vec![],
        result: None,
        pid: None,
        host,
        target,
        slot: None,
        outputs: def.outputs.clone(),
        needed: None,
    })
}

/// The record file of a run.
pub fn record_path(r: &Record) -> PathBuf {
    Path::new(&r.log).with_file_name(format!("{}.json", r.id))
}

/// The marker a cancel leaves for the runner.
pub fn cancel_path(r: &Record) -> PathBuf {
    Path::new(&r.log).with_file_name(format!("{}.cancel", r.id))
}

/// The marker the Host leaves once the final message went out (a restart never sends it twice).
fn delivered_path(r: &Record) -> PathBuf {
    Path::new(&r.log).with_file_name(format!("{}.delivered", r.id))
}

/// Writes a record atomically (the runner and, for a dead runner, the Host).
pub fn write_record(r: &Record) -> std::io::Result<()> {
    let path = record_path(r);
    if let Some(dir) = path.parent() {
        ensure_dirs(dir)?;
    }
    let tmp = path.with_extension(format!("json.{}", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(r).map_err(std::io::Error::other)?)?;
    std::fs::rename(tmp, path)
}

pub fn read_record(path: &Path) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// The queue base is private (ADR 0114); the tasks tree under it is made with it.
fn ensure_dirs(dir: &Path) -> std::io::Result<()> {
    if dir.starts_with(task_queue::base()) {
        task_queue::ensure_private(&task_queue::base())?;
    }
    std::fs::create_dir_all(dir)
}

/// The environment a runner gets from the Host: the machine's jobserver and the `make` that understands it. The runner adds its job budget when it takes its slot.
fn runner_env() -> Vec<(String, String)> {
    crate::jobserver::env().into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// Resolves, records and starts a run. The reply carries the id, the place and the paths; the run lives on its own from here.
pub fn start(ask: &Ask, rules: &[moe_core::permrules::PermRule]) -> Result<Record, StartError> {
    if !enabled() {
        return Err(StartError::Off);
    }
    let r = prepare(ask, rules)?;
    if let Some((top, _)) = remote::checkout(&ask.cwd) {
        for host in std::iter::once(&r).chain(r.needed.as_deref()).filter_map(Record::remote) {
            remote::publish_slots(&main_repo(&top), host);
        }
    }
    // Before the record: a run whose runner cannot start must not stay "queued" (card #1164).
    #[cfg(not(test))]
    let exe = moe_acp::app_exe::current().map_err(|e| StartError::Io(e.to_string()))?;
    // The needed run's record goes first: the runner finds it there.
    if let Some(needed) = &r.needed {
        write_record(needed).map_err(|e| StartError::Io(e.to_string()))?;
        track(record_path(needed), (**needed).clone(), false);
    }
    write_record(&r).map_err(|e| StartError::Io(e.to_string()))?;
    // Tests run the runner on a thread of their own binary (which has no `task-run`); the detaching itself has its own test.
    #[cfg(test)]
    {
        let path = record_path(&r).display().to_string();
        let _ = runner_env();
        let _ = std::thread::Builder::new().name("moe-task-run".into()).spawn(move || runner::main(&[path]));
    }
    #[cfg(not(test))]
    {
        runner::spawn_detached(&exe, &record_path(&r), &runner_env()).map_err(|e| {
            let _ = std::fs::remove_file(record_path(&r));
            StartError::Io(e.to_string())
        })?;
    }
    tracing::info!(id = %r.id, name = %r.name, queue = %r.queue, cmd = %r.cmd, session = ?r.session, "run_task started");
    track(record_path(&r), r.clone(), false);
    rotate(Path::new(&r.log).parent().unwrap_or(Path::new(".")), moe_db::now());
    // The place it took, for the reply (the runner may not have joined yet: a moment to let it).
    let mut shown = r.clone();
    for _ in 0..20 {
        if let Some(now) = read_record(&record_path(&r))
            && (now.why.is_some() || now.state != State::Queued)
        {
            shown = now;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    Ok(shown)
}

/// Asks run `id` to stop (the runner kills its process group, or leaves the queue). False when no live run has that id.
pub fn cancel(id: &str) -> bool {
    let Some(r) = tracked().into_iter().find(|r| r.id == id && !r.state.ended()) else { return false };
    tracing::info!(id, name = %r.name, "run_task cancelled");
    std::fs::write(cancel_path(&r), b"").is_ok()
}

// ---- what is tracked: the live runs and the recent ones ----------------------------------------------------------------

struct Tracked {
    path: PathBuf,
    last: Record,
    /// The final message already went out.
    delivered: bool,
}

static TRACKED: Mutex<Option<HashMap<String, Tracked>>> = Mutex::new(None);

fn with_tracked<T>(f: impl FnOnce(&mut HashMap<String, Tracked>) -> T) -> T {
    let mut g = TRACKED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(g.get_or_insert_with(HashMap::new))
}

fn track(path: PathBuf, r: Record, delivered: bool) {
    with_tracked(|m| {
        m.entry(r.id.clone()).or_insert(Tracked { path, last: r, delivered });
    });
}

/// The runs Moe knows of (live and recent), oldest first.
pub fn tracked() -> Vec<Record> {
    let mut v: Vec<Record> = with_tracked(|m| m.values().map(|t| t.last.clone()).collect());
    v.sort_by(|a, b| a.created.cmp(&b.created).then(a.id.cmp(&b.id)));
    v
}

/// The newest run that the session `key` started in the project of `cwd`, by its id or the name of its task; the ones that ended a while ago are
/// only on disk.
pub fn of_session(key: &str, cwd: &Path, what: &str) -> Option<Record> {
    let mine = |r: &Record| r.session.as_deref() == Some(key) && (r.id == what || r.name == what);
    let on_disk = || {
        let files = std::fs::read_dir(project_dir(&project_root(cwd))).ok()?.flatten().map(|f| f.path());
        files.filter(|p| p.extension().is_some_and(|e| e == "json")).filter_map(|p| read_record(&p)).filter(mine).max_by_key(|r| (r.created, r.id.clone()))
    };
    tracked().into_iter().rev().find(mine).or_else(on_disk)
}

/// The sessions (keys) that have a run not ended yet: they keep their card's lease while it runs.
pub fn live_sessions() -> Vec<String> {
    with_tracked(|m| m.values().filter(|t| !t.last.state.ended()).filter_map(|t| t.last.session.clone()).collect())
}

/// Picks up the runs on disk (after a restart): live ones, and the ones that ended in the last ten minutes.
pub fn adopt_from_disk(now: i64) {
    let Ok(projects) = std::fs::read_dir(tasks_root()) else { return };
    for p in projects.flatten() {
        let Ok(files) = std::fs::read_dir(p.path()) else { continue };
        for f in files.flatten() {
            let path = f.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            // Its end was told, and not lately: nothing in it is of now. Reading every old one held the window for two seconds (MOE-1274).
            let told = std::fs::metadata(path.with_extension("delivered")).and_then(|m| m.modified()).ok();
            if told.and_then(|t| t.elapsed().ok()).is_some_and(|ago| ago.as_secs() > RECENT_SECS as u64) {
                continue;
            }
            let Some(r) = read_record(&path) else { continue };
            let recent = r.ended.is_some_and(|e| now - e <= RECENT_SECS);
            if !r.state.ended() || recent {
                let delivered = delivered_path(&r).exists();
                // An end Moe did not get to tell (it was closed then): seen as still running, so the next look sends it.
                let mut seen = r;
                if seen.state.ended() && !delivered {
                    seen.state = State::Running;
                }
                track(path, seen, false);
            }
        }
    }
}

// ---- the monitor ---------------------------------------------------------------------------------------------------------

/// A change the Host acts on.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A run changed state: the message for its session (None: a quiet change).
    State { record: Record, message: Option<String> },
    /// A project's tasks.toml changed: the new list for the sessions working in it.
    TasksChanged { root: PathBuf, listing: String },
}

/// Whether a process is alive.
pub fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: kill with signal 0 only checks that the process exists.
        #[allow(unsafe_code)]
        let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
        r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

/// A runner writes its pid the moment it starts; without one after this long there is none.
const NEVER_STARTED_SECS: i64 = 60;

/// One look at every tracked run: what changed since the last look. A runner that died without ending its run is marked failed here.
pub fn poll(now: i64) -> Vec<Event> {
    let mut events = Vec::new();
    let mut ended_now = Vec::new();
    with_tracked(|m| {
        // One that ended is as it will stay.
        for t in m.values_mut().filter(|t| !t.last.state.ended()) {
            let Some(mut r) = read_record(&t.path) else { continue };
            // A runner that is gone left its run unfinished: it failed (a reboot, a kill -9). One that never started wrote no pid (MOE-1218).
            let age = now - r.created;
            let gone = r.pid.map_or(age > NEVER_STARTED_SECS, |p| age > 2 && !alive(p));
            if !r.state.ended() && gone {
                r.state = State::Failed;
                r.ended = Some(now);
                let how = if r.pid.is_some() { "ended without finishing it (killed?)" } else { "never started" };
                r.errors = vec![format!("the task's runner process {how}")];
                let _ = write_record(&r);
                let _ = std::fs::write(Path::new(&r.summary), moe_core::tasks::record::summary_text(&r, now));
            }
            if r.state != t.last.state {
                let message = moe_core::tasks::record::state_message(&r, now);
                tracing::info!(id = %r.id, name = %r.name, from = t.last.state.word(), to = r.state.word(), "run_task state changed");
                if r.state.ended() {
                    if t.delivered {
                        t.last = r;
                        continue;
                    }
                    t.delivered = true;
                    ended_now.push(r.clone());
                }
                events.push(Event::State { record: r.clone(), message });
            }
            t.last = r;
        }
        // Ended runs leave the list after ten minutes.
        m.retain(|_, t| t.last.ended.is_none_or(|e| now - e <= RECENT_SECS));
    });
    for r in ended_now {
        let _ = std::fs::write(delivered_path(&r), b"");
    }
    events
}

/// The tasks.toml files the monitor watches, with the modified time last seen.
static WATCHED: Mutex<Option<HashMap<PathBuf, Option<std::time::SystemTime>>>> = Mutex::new(None);

/// Watches the tasks file of `cwd`'s project (a session works there).
pub fn watch_tasks_of(cwd: &Path) {
    let root = project_root(cwd);
    let mtime = std::fs::metadata(root.join(tasks::TASKS_FILE)).and_then(|m| m.modified()).ok();
    let mut g = WATCHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    g.get_or_insert_with(HashMap::new).entry(root).or_insert(mtime);
}

/// The watched tasks files that changed since the last look.
pub fn poll_tasks_files() -> Vec<Event> {
    let mut g = WATCHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(m) = g.as_mut() else { return vec![] };
    let mut out = Vec::new();
    for (root, seen) in m.iter_mut() {
        let now = std::fs::metadata(root.join(tasks::TASKS_FILE)).and_then(|m| m.modified()).ok();
        if now != *seen {
            *seen = now;
            let p = project_tasks(root);
            let mut listing = tasks::listing(&p.tasks);
            if let Some(e) = p.error {
                listing = format!("(.moe/tasks.toml has an error, so only Moe's defaults apply: {e})\n{listing}");
            }
            tracing::info!(root = %root.display(), "tasks.toml changed");
            out.push(Event::TasksChanged { root: root.clone(), listing });
        }
    }
    out
}

/// The note a session gets when its project's tasks change.
pub fn tasks_changed_message(listing: &str) -> String {
    format!("[moe] .moe/tasks.toml changed. Run these with run_task {{name, args}}, never directly in the shell:\n{listing}")
}

/// Starts the monitor thread (once): 8 looks a second while a run is live, one a second otherwise; tasks files every 2 s.
/// `on_events` gets every batch of changes (the Host posts them to its actor).
pub fn monitor(on_events: impl Fn(Vec<Event>) + Send + 'static) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(move || {
        adopt_from_disk(moe_db::now());
        let spawned = std::thread::Builder::new().name("moe-run-tasks".into()).spawn(move || {
            let mut tick: u64 = 0;
            loop {
                let now = moe_db::now();
                let mut events = poll(now);
                if tick.is_multiple_of(16) {
                    events.extend(poll_tasks_files());
                }
                let live = tracked().iter().any(|r| !r.state.ended());
                status::refresh(now, tick.is_multiple_of(16));
                if !events.is_empty() {
                    on_events(events);
                }
                tick += 1;
                std::thread::sleep(std::time::Duration::from_millis(if live { moe_core::tasks::progress::MIN_INTERVAL_MS } else { 1000 }));
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "run_task monitor not started");
        }
    });
}

// ---- rotation and cleanup ------------------------------------------------------------------------------------------------

/// Keeps a run directory to the last [`KEEP_RUNS`] runs and to [`KEEP_SECS`]; live runs are never removed. A run is every file whose
/// name starts with its id.
pub fn rotate(dir: &Path, now: i64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut runs: HashMap<String, (i64, Vec<PathBuf>, bool)> = HashMap::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let id = name.split(['-', '.']).next().unwrap_or_default().to_string();
        if id.is_empty() {
            continue;
        }
        let mtime = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(now, |d| d.as_secs() as i64);
        let entry = runs.entry(id).or_insert((0, vec![], false));
        entry.0 = entry.0.max(mtime);
        if name.ends_with(".json")
            && let Some(r) = read_record(&e.path())
        {
            entry.2 = !r.state.ended();
        }
        entry.1.push(e.path());
    }
    let mut list: Vec<(String, (i64, Vec<PathBuf>, bool))> = runs.into_iter().collect();
    list.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(b.0.cmp(&a.0)));
    for (i, (id, (mtime, files, live))) in list.into_iter().enumerate() {
        if live || (i < KEEP_RUNS && now - mtime <= KEEP_SECS) {
            continue;
        }
        tracing::debug!(dir = %dir.display(), id, "old run removed");
        for f in files {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// `run_task` was turned off: cancel every run that has not ended, then remove every log and record (no leftovers).
pub fn disable_cleanup() {
    let root = tasks_root();
    let Ok(projects) = std::fs::read_dir(&root) else { return };
    let mut live = 0;
    for p in projects.flatten() {
        let Ok(files) = std::fs::read_dir(p.path()) else { continue };
        for f in files.flatten() {
            if f.path().extension().is_some_and(|e| e == "json")
                && let Some(r) = read_record(&f.path())
                && !r.state.ended()
            {
                live += 1;
                let _ = std::fs::write(cancel_path(&r), b"");
            }
        }
    }
    // Give the runners a moment to see the marker and stop their commands, then remove everything (gate logs included).
    if live > 0 {
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
    with_tracked(HashMap::clear);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_file(status::status_path());
    tracing::info!(cancelled = live, "run_task turned off: runs cancelled and logs removed");
}

// ---- the logs of Moe's own gates and integrates ------------------------------------------------------------------------

/// The main repository of `dir`: itself, or for a git worktree (`.git` is a file `gitdir: <repo>/.git/worktrees/<name>`) its repo.
pub fn main_repo(dir: &Path) -> PathBuf {
    let dotgit = dir.join(".git");
    if dotgit.is_file()
        && let Ok(text) = std::fs::read_to_string(&dotgit)
        && let Some(gitdir) = text.trim().strip_prefix("gitdir:")
        && let Some((repo, _)) = gitdir.trim().split_once("/.git/worktrees/")
    {
        return PathBuf::from(repo);
    }
    dir.to_path_buf()
}

/// Writes a gate's (or integrate's) whole output to `<project runs>/<id>-gate-<phase>-<folder>.txt`, without ANSI, rotated with
/// the runs. The path goes in the gate's note. None when it could not be written (the note then has only the summary).
pub fn gate_log(dir: &Path, phase: &str, label: &str, out: &str, ok: bool) -> Option<PathBuf> {
    let folder: String = dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()).chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let runs = project_dir(&main_repo(dir));
    let path = runs.join(format!("{}-gate-{phase}-{folder}.txt", new_id()));
    let body = format!("$ {label}\n# dir: {}\n# {phase} gate · {}\n{}\n", dir.display(), if ok { "passed" } else { "failed" }, moe_core::ansi::strip_ansi(out));
    let written = ensure_dirs(&runs).and_then(|()| std::fs::write(&path, body));
    if let Err(e) = written {
        tracing::warn!(error = %e, dir = %dir.display(), "gate log not written");
        return None;
    }
    rotate(&runs, moe_db::now());
    Some(path)
}

// ---- the agent's environment ---------------------------------------------------------------------------------------------

/// What an agent in `cwd` gets while `run_task` is on: the guard ([`moe_core::tasks::load::GUARD_ENV`]) and the shims' directory first
/// on PATH (unless `already` put it there: a card worker's cargo env of ADR 0114). Its project's tasks.toml is watched from now on.
pub fn agent_env(cwd: &Path, already: &[(String, String)], search_path: &str) -> Vec<(String, String)> {
    if !enabled() {
        return vec![];
    }
    watch_tasks_of(cwd);
    let mut env = vec![(moe_core::tasks::load::GUARD_ENV.to_string(), "1".to_string())];
    if !already.iter().any(|(k, _)| k == "PATH")
        && let Some(dir) = crate::cargo_shim::install()
    {
        env.push(("PATH".into(), format!("{}:{search_path}", dir.display())));
    }
    env
}

// ---- the terminal tab a run becomes ------------------------------------------------------------------------------------

/// The runs that should get a Terminal tab now: live runs whose session is not in a turn any more (stopped, interrupted, its turn
/// ended, or Moe restarted), and that have no tab yet. `busy(key)` tells whether a session is in a turn (None: the session is gone).
pub fn tabs_to_open(runs: &[Record], busy: impl Fn(&str) -> Option<bool>, has_tab: impl Fn(&str) -> bool) -> Vec<Record> {
    runs.iter().filter(|r| !r.state.ended() && !has_tab(&r.id) && r.session.as_deref().is_some_and(|k| busy(k) != Some(true))).cloned().collect()
}

/// The command a Terminal tab runs to follow run `r` (Ctrl-C there cancels it).
pub fn attach_command(exe: &Path, r: &Record) -> String {
    let q = |s: &str| moe_core::tasks::shell::quote(s);
    format!("{} task-attach {}", q(&exe.display().to_string()), q(&record_path(r).display().to_string()))
}

/// A queued run's reason as the UI and status.txt read it (re-exported for the shell).
pub fn why_text(w: &Why) -> String {
    moe_core::tasks::record::why_text(w)
}

#[cfg(test)]
mod tests;
