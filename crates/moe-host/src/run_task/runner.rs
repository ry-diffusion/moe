//! The runner of one run (`moe task-run <record.json>`, card #824): a detached process (its own session, no terminal), so the task
//! outlives the agent that asked for it and Moe itself. It
//!
//! 1. waits in the queue of its kind (`Queue::named`), then, for builds and tests, in the machine's heavy queue (ADR 0114), writing
//!    the typed reason it waits ([`Why`]) into its record;
//! 2. runs the command in its own process group with the job budget and `CARGO_TERM_PROGRESS_WHEN=always`, so cargo prints its bar;
//! 3. writes the output without ANSI to the log, the progress at most 8 times a second, and at the end the summary with the first
//!    error lines;
//! 4. stops when `<id>.cancel` appears (the composer's cancel, Ctrl-C in its Terminal tab, the setting turned off).
//!
//! `moe task-attach <record.json>` is what a Terminal tab runs: it prints the log as it grows and turns Ctrl-C into a cancel.

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::time::{Duration, Instant};

use moe_core::tasks::progress::{Parser, Throttle};
use moe_core::tasks::record::{Record, State, Why, summary_text};

use super::{cancel_path, read_record, write_record};
use crate::saved_views;
use crate::task_queue::{self, Hold, Priority, Queue, Refusal};

/// How long the output of a command is waited for once it ended, when something it left running holds it open.
const LEFT_OPEN: Duration = Duration::from_secs(3);

/// Starts `exe task-run <record>` detached: a new session, no terminal, stdio to /dev/null. The child is not waited for.
pub fn spawn_detached(exe: &Path, record: &Path, env: &[(String, String)]) -> std::io::Result<u32> {
    let mut c = std::process::Command::new(exe);
    c.arg("task-run").arg(record).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    for (k, v) in env {
        c.env(k, v);
    }
    // A runner is not an agent: it never refuses its own command, and never waits again in the cargo shim for a slot it holds.
    c.env_remove("MOE_TASK_GUARD");
    own_session(&mut c);
    let child = c.spawn()?;
    let pid = child.id();
    // Reap it when it ends so no zombie stays under Moe.
    std::thread::Builder::new().name("moe-task-reap".into()).spawn(move || {
        let mut child = child;
        let _ = child.wait();
    })?;
    Ok(pid)
}

/// The child gets a session of its own: it does not end with Moe's.
pub(crate) fn own_session(c: &mut std::process::Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // SAFETY: setsid in the child before exec; it only detaches the child from Moe's session and terminal.
        #[allow(unsafe_code)]
        unsafe {
            c.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    #[cfg(not(unix))]
    let _ = c;
}

fn now() -> i64 {
    moe_db::now()
}

fn save(r: &Record) {
    if let Err(e) = write_record(r) {
        tracing::warn!(id = %r.id, error = %e, "run record not written");
    }
}

pub fn why_of(queue: &str, hold: &Hold) -> Why {
    match hold {
        Hold::Behind { ahead, head } => Why::Behind { queue: queue.to_string(), place: ahead + 1, head: head.as_ref().map(|h| h.card.map_or_else(|| h.label.clone(), crate::store::code_of)), head_card: head.as_ref().and_then(|h| h.card) },
        Hold::Full { held, cap } => Why::Full { queue: queue.to_string(), held: *held, cap: *cap },
        Hold::Refused(Refusal::Load { load, max, .. }) => Why::Cpu { load: *load, max: *max },
        Hold::Refused(Refusal::Ram { free, min }) => Why::Ram { free: *free, min: *min },
        Hold::Refused(Refusal::Disk { free, need }) => Why::Disk { free: *free, need: *need },
    }
}

/// `moe task-run <record.json>`: runs the run to its end. The exit code is the command's (or 1).
pub fn main(args: &[String]) -> i32 {
    let Some(path) = args.first().map(std::path::PathBuf::from) else {
        eprintln!("usage: moe task-run <record.json>");
        return 2;
    };
    let Some(mut r) = read_record(&path) else {
        eprintln!("moe task-run: no record at {}", path.display());
        return 2;
    };
    r.pid = Some(std::process::id());
    save(&r);
    // What it needs runs first (ADR 0150), with a record of its own: it takes its own queues and goes where its task goes, so this run
    // holds nothing while it waits. Cancelling this run cancels it.
    let needed = r.needed.as_deref().map(|n| read_record(&super::record_path(n)).unwrap_or_else(|| n.clone()));
    if let Some(mut needed) = needed {
        needed.pid = r.pid;
        save(&needed);
        let code = run(&mut needed, Some(&cancel_path(&r)));
        if needed.state != State::Done {
            let why = format!("`{}`, which `{}` needs, ended {}: {}", needed.name, r.name, needed.state.word(), needed.log);
            let _ = std::fs::write(&r.log, format!("Error: {why}\n{}\n", needed.errors.join("\n")));
            if needed.state == State::Cancelled {
                return end(&mut r, State::Cancelled, None, None);
            }
            let text = format!("Error: {why}\n{}", needed.errors.join("\n"));
            return end(&mut r, State::Failed, Some(code), Some(&text));
        }
    }
    run(&mut r, None)
}


fn end(r: &mut Record, state: State, exit: Option<i32>, log_text: Option<&str>) -> i32 {
    r.state = state;
    r.exit = exit;
    r.ended = Some(now());
    r.why = None;
    if let Some(text) = log_text {
        r.errors = moe_core::tasks::summary::errors(text, state == State::Failed);
        r.result = moe_core::tasks::summary::result_line(text);
    }
    let _ = std::fs::write(&r.summary, summary_text(r, now()));
    save(r);
    let _ = std::fs::remove_file(cancel_path(r));
    tracing::info!(id = %r.id, name = %r.name, state = state.word(), ?exit, "run ended");
    exit.unwrap_or(1)
}

/// `also` is one more cancel marker: the one of the run that needs this one.
fn run(r: &mut Record, also: Option<&Path>) -> i32 {
    let cancelled = |r: &Record| cancel_path(r).exists() || also.is_some_and(Path::exists);
    let label = format!("{} ({})", r.name, Path::new(&r.project).file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()));
    // 1. The queue of the kind.
    let q = Queue::named(&r.queue);
    // On another machine a project has the slots the user gave it (Moe wrote the cap), else one (ADR 0124).
    let cap = q.cap().unwrap_or_else(|| if r.remote().is_some() { 1 } else { r.kind.default_cap() });
    if q.cap().is_none() {
        let _ = q.set_cap(cap);
    }
    // 0. One task of a card at a time in this queue (card #837): the others wait here, outside the line, so they take no slot and
    //    do not hold up other cards. Tasks without a card (chat) skip this.
    let mut _card_lock = None;
    if let Some(card) = r.card {
        let mut shown = false;
        loop {
            match q.try_card(card) {
                Ok(Some(l)) => {
                    _card_lock = Some(l);
                    break;
                }
                Ok(None) => {
                    if cancelled(r) {
                        return end(r, State::Cancelled, None, None);
                    }
                    if !shown {
                        shown = true;
                        r.why = Some(Why::SameCard { card });
                        save(r);
                    }
                    std::thread::sleep(task_queue::POLL.min(Duration::from_millis(500)));
                }
                Err(e) => {
                    tracing::warn!(error = %e, card, "the card lock is unavailable; the run goes on without it");
                    break;
                }
            }
        }
    }
    let waiter = match q.enqueue(Priority::Worker, &label, r.card) {
        Ok(w) => w,
        Err(e) => {
            let _ = std::fs::write(&r.log, format!("moe: the {} queue cannot be used: {e}\n", r.queue));
            return end(r, State::Failed, None, Some(&format!("Error: the {} queue cannot be used: {e}", r.queue)));
        }
    };
    let queue_name = r.remote().unwrap_or(r.kind.queue()).to_string();
    let rr = std::cell::RefCell::new(r.clone());
    let kind_slot = waiter.wait(
        task_queue::POLL.min(Duration::from_millis(500)),
        || q.cap().unwrap_or(cap),
        |_| Ok(()),
        |hold| {
            let mut x = rr.borrow_mut();
            x.why = Some(why_of(&queue_name, hold));
            save(&x);
        },
        || cancelled(r),
    );
    *r = rr.into_inner();
    let Some(kind_slot) = kind_slot else { return end(r, State::Cancelled, None, None) };
    r.slot = r.remote().is_some().then(|| kind_slot.index() + 1);
    // 2. The machine's heavy queue for what compiles or runs tests (ADR 0114): gates and integrates go first.
    let heavy_cmd = moe_core::tasks::shell::commands(&r.cmd).iter().any(|w| w.first().is_some_and(|p| moe_core::tasks::shell::basename(p) == "cargo") && crate::cargo_shim::is_heavy(&w[1..], false));
    let mut _heavy = None;
    if r.remote().is_none() && (r.kind.heavy() || heavy_cmd) {
        let hq = Queue::named(task_queue::HEAVY);
        let cores = task_queue::cores();
        let hcap = || hq.cap().unwrap_or_else(|| task_queue::default_heavy_slots(cores));
        match hq.enqueue(Priority::Worker, &label, r.card) {
            Ok(w) => {
                // Only runs of this machine get here (`r.remote()` is None), so the disk reserved is this one's (card #1087).
                let cwd = std::path::PathBuf::from(&r.cwd);
                let reserve = crate::orchestra::gate_disk::task_reservation(&cwd);
                let rr = std::cell::RefCell::new(r.clone());
                let slot = w.wait(
                    task_queue::POLL.min(Duration::from_millis(500)),
                    hcap,
                    |held| task_queue::admit_load(&task_queue::machine(), held).and_then(|()| crate::orchestra::gate_disk::admit_task(reserve, held, || crate::orchestra::autopilot::free_bytes(&cwd))),
                    |hold| {
                        let mut x = rr.borrow_mut();
                        x.why = Some(why_of("heavy", hold));
                        save(&x);
                    },
                    || cancelled(r),
                );
                *r = rr.into_inner();
                let Some(slot) = slot else { return end(r, State::Cancelled, None, None) };
                _heavy = Some(slot);
            }
            Err(e) => tracing::warn!(error = %e, "heavy queue unavailable; the run goes on without a slot"),
        }
    }
    // 3. Run it.
    r.state = State::Running;
    r.why = None;
    r.started = Some(now());
    let mut parser = Parser::new(r.kind, &r.cmd);
    r.progress = Some(parser.progress().clone());
    save(r);
    let mut log = match std::fs::File::create(&r.log) {
        Ok(f) => f,
        Err(e) => return end(r, State::Failed, None, Some(&format!("Error: cannot write the log: {e}"))),
    };
    let _ = writeln!(log, "$ {}\n# cwd: {}\n# run_task {} `{}` ({} queue)", r.cmd, r.cwd, r.id, r.name, r.kind.queue());
    // `MOE_PREBUILT`: the task it needs ran (ADR 0150).
    let prebuilt = if r.needed.is_some() { "export MOE_PREBUILT=1; " } else { "" };
    let (mut line, mut dir, mut stdin) = (format!("{prebuilt}{}", r.cmd), std::path::PathBuf::from(&r.cwd), std::process::Stdio::null());
    match (&r.host, &r.target, super::remote::checkout(&dir)) {
        (Some(host), Some(target), Some((top, sub))) => {
            let slot = r.slot.unwrap_or(1);
            let _ = writeln!(log, "# on {host}, slot {slot}: sending the working tree by git, then running there");
            // What a build that comes back may need to know of this checkout: there the commit has no history and the path differs.
            let from = if r.outputs.is_empty() {
                String::new()
            } else {
                let head = std::process::Command::new("git").args(["rev-parse", "--short=9", "HEAD"]).current_dir(&top).output().ok().filter(|o| o.status.success());
                let head = head.map_or_else(String::new, |o| format!(" MOE_GIT={}", String::from_utf8_lossy(&o.stdout).trim()));
                format!("export MOE_LOCAL_TOP={}{head}; ", moe_core::tasks::shell::quote(&top.display().to_string()))
            };
            let ssh = super::remote::ssh_program();
            let views = format!("export {}=\"$HOME/{}\"; ", saved_views::ENV, super::remote::views(&r.id));
            line = super::remote::script(&ssh, target, &top, &sub, &format!("{}{views}{from}{line}", super::remote::MOE_THERE), None, slot);
            line.push_str(&super::remote::fetch(&ssh, target, &top, slot, &r.outputs));
            dir = top;
            // Held open by `child` until the run ends: closing it is what stops the command on the host.
            stdin = std::process::Stdio::piped();
        }
        (Some(host), Some(_), None) => return end(r, State::Failed, None, Some(&format!("Error: {} is not a git checkout any more; nothing ran on {host}", r.cwd))),
        (Some(host), None, _) => {
            let _ = writeln!(log, "# {host} is not in the user's {}: running on this machine", super::remote::HOSTS_FILE);
        }
        _ => {}
    }
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.arg("-c").arg(format!("exec 2>&1\n{line}")).current_dir(&dir).stdin(stdin).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let shim = crate::cargo_shim::shim_dir();
    let path = std::env::split_paths(&std::ffi::OsString::from(moe_acp::search_path())).filter(|d| *d != shim).chain(crate::cargo_shim::for_runs()).collect::<Vec<_>>();
    if let Ok(p) = std::env::join_paths(path) {
        cmd.env("PATH", p);
    }
    cmd.env("CARGO_TERM_PROGRESS_WHEN", "always").env("CARGO_TERM_PROGRESS_WIDTH", "120").env("MOE_TASK_RUNNER", &r.id).env_remove("MOE_TASK_GUARD");
    let views = saved_views::folder(Path::new(&r.log), &r.id);
    cmd.env(saved_views::ENV, &views);
    if let Some(c) = r.card {
        cmd.env("MOE_CARD", c.to_string());
    }
    if _heavy.is_some() {
        // The cargo it starts holds our slot (the shim passes it through) and uses our share of the cores.
        cmd.env("MOE_HEAVY_HELD", "1");
        let held = Queue::named(task_queue::HEAVY).held().max(1);
        for (k, v) in task_queue::budget_env(task_queue::cores(), held, |k| std::env::var(k).ok().filter(|_| std::env::var_os("MOE_HEAVY_BUDGET").is_none())) {
            cmd.env(k, v);
        }
    }
    for (k, v) in crate::orchestra::gates::cargo_worker_env(Path::new(&r.cwd)) {
        if std::env::var_os(k).is_none() {
            cmd.env(k, v);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        cmd.process_group(0);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return end(r, State::Failed, None, Some(&format!("Error: cannot start /bin/sh: {e}"))),
    };
    let pgid = child.id();
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let mut out = child.stdout.take();
    let reads = std::thread::Builder::new().name("moe-task-read".into());
    let reads = reads.spawn(move || {
        let mut buf = [0u8; 16 * 1024];
        if let Some(o) = out.as_mut() {
            while let Ok(n) = o.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        }
    });
    if let Err(e) = reads {
        tracing::error!(id = %r.id, error = %e, "no thread to read what a run says");
    }
    let started = Instant::now();
    let mut throttle = Throttle::default();
    let mut carry: Vec<u8> = Vec::new();
    let mut killed_at: Option<Instant> = None;
    let status = loop {
        // Output: whole pieces (up to the last \n or \r) are decoded and stripped; the rest waits for the next read, so an escape
        // sequence or a UTF-8 character cut by the pipe is never broken.
        let mut got = false;
        while let Ok(chunk) = rx.try_recv() {
            got = true;
            carry.extend_from_slice(&chunk);
        }
        if got && let Some(cut) = carry.iter().rposition(|b| *b == b'\n' || *b == b'\r') {
            let whole: Vec<u8> = carry.drain(..=cut).collect();
            write_lines(&mut parser, &mut log, &String::from_utf8_lossy(&whole));
        }
        let p = parser.progress().clone();
        if r.progress.as_ref() != Some(&p) && throttle.pass(&p, started.elapsed().as_millis() as u64) {
            r.progress = Some(p);
            save(r);
        }
        if killed_at.is_none() && cancelled(r) {
            tracing::info!(id = %r.id, "run cancelled: stopping its process group");
            kill_group(pgid, false);
            killed_at = Some(Instant::now());
        }
        if killed_at.is_some_and(|t| t.elapsed() > Duration::from_secs(5)) {
            kill_group(pgid, true);
        }
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    // What it said comes until its output closes. A process that it left running may hold that open for hours, and with it the run's slots
    // (MOE-1426): then what came until now is all.
    let until = Instant::now() + LEFT_OPEN;
    let mut closed = false;
    while !closed && Instant::now() < until {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(chunk) => carry.extend_from_slice(&chunk),
            Err(e) => closed = e == std::sync::mpsc::RecvTimeoutError::Disconnected,
        }
    }
    write_lines(&mut parser, &mut log, &String::from_utf8_lossy(&carry));
    if let Some(rest) = parser.finish() {
        let _ = writeln!(log, "{rest}");
    }
    if !closed {
        let _ = writeln!(log, "# the command ended and left something running, which still holds its output");
        tracing::warn!(id = %r.id, "a run left something running that holds its output");
    }
    r.progress = Some(parser.progress().clone());
    let code = status.and_then(|s| s.code());
    let text = read_for_summary(Path::new(&r.log));
    if killed_at.is_some() {
        let _ = writeln!(log, "\n# cancelled");
        return end(r, State::Cancelled, code, None);
    }
    // Whatever the end: a test that failed is the one to look at.
    if let Some(target) = r.target.as_ref().filter(|_| r.remote().is_some() && text.contains(saved_views::KEPT)) {
        super::remote::fetch_views(target, &r.id, &views);
    }
    let ok = status.is_some_and(|s| s.success());
    if let (Some(host), Some(target)) = (r.remote().filter(|_| ok), &r.target) {
        super::remote::learn_name(host, target);
    }
    let _ = writeln!(log, "\n# exit {}", code.map_or_else(|| "signal".to_string(), |c| c.to_string()));
    end(r, if ok { State::Done } else { State::Failed }, code, Some(&text))
}

/// The log as the summary reads it: all of it up to 16 MB, else its first 8 MB and last 1 MB.
fn read_for_summary(path: &Path) -> String {
    const MAX: u64 = 16 << 20;
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let len = f.metadata().map_or(0, |m| m.len());
    let mut buf = Vec::new();
    if len <= MAX {
        let _ = f.read_to_end(&mut buf);
    } else {
        use std::io::Seek as _;
        let _ = (&mut f).take(8 << 20).read_to_end(&mut buf);
        buf.extend_from_slice(b"\n...\n");
        let _ = f.seek(std::io::SeekFrom::End(-(1 << 20)));
        let _ = f.read_to_end(&mut buf);
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn write_lines(parser: &mut Parser, log: &mut std::fs::File, text: &str) {
    if text.is_empty() {
        return;
    }
    let clean = moe_core::ansi::strip_ansi(text);
    for line in parser.feed(&clean) {
        let _ = writeln!(log, "{line}");
    }
}

fn kill_group(pgid: u32, hard: bool) {
    #[cfg(unix)]
    {
        // SAFETY: signals the process group this runner made for its command (process_group(0): its id is the child's pid).
        #[allow(unsafe_code)]
        unsafe {
            libc::kill(-(pgid as libc::pid_t), if hard { libc::SIGKILL } else { libc::SIGTERM });
        }
    }
    #[cfg(not(unix))]
    let _ = (pgid, hard);
}

// ---- moe task-attach ------------------------------------------------------------------------------------------------------

static INTERRUPTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_sigint(_: libc::c_int) {
    INTERRUPTED.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// `moe task-attach <record.json>`: prints the run's log as it grows and its end. Ctrl-C cancels the run (the tab stays to show it
/// end); a second Ctrl-C only leaves.
pub fn attach_main(args: &[String]) -> i32 {
    let Some(path) = args.first().map(std::path::PathBuf::from) else {
        eprintln!("usage: moe task-attach <record.json>");
        return 2;
    };
    #[cfg(unix)]
    // SAFETY: installs a handler that only stores to an atomic.
    #[allow(unsafe_code)]
    unsafe {
        libc::signal(libc::SIGINT, on_sigint as *const () as libc::sighandler_t);
    }
    follow(&path, &mut std::io::stdout())
}

/// Writes the run of this record to `out` until it ends; its exit code.
pub(super) fn follow(path: &std::path::Path, out: &mut impl std::io::Write) -> i32 {
    let mut titled = false;
    let mut offset = 0u64;
    let mut asked = false;
    let mut shown_why: Option<String> = None;
    loop {
        let Some(r) = read_record(path) else {
            eprintln!("moe: no task at {}", path.display());
            return 1;
        };
        // Once: a run waits in the queue for hours with no log yet (MOE-1218).
        if !std::mem::replace(&mut titled, true) {
            let _ = writeln!(out, "\x1b[2mmoe · run_task {} `{}` · {}\x1b[0m", r.id, r.name, r.cmd);
        }
        if r.state == State::Queued
            && let Some(w) = r.why.as_ref().map(moe_core::tasks::record::why_text)
            && shown_why.as_ref() != Some(&w)
        {
            let _ = writeln!(out, "\x1b[2m{w}\x1b[0m");
            shown_why = Some(w);
        }
        if let Ok(mut f) = std::fs::File::open(&r.log) {
            use std::io::Seek as _;
            if f.seek(std::io::SeekFrom::Start(offset)).is_ok() {
                let mut buf = Vec::new();
                if f.read_to_end(&mut buf).is_ok() && !buf.is_empty() {
                    offset += buf.len() as u64;
                    let _ = out.write_all(&String::from_utf8_lossy(&buf).replace('\n', "\r\n").into_bytes());
                }
            }
        }
        let _ = out.flush();
        if INTERRUPTED.swap(false, std::sync::atomic::Ordering::SeqCst) {
            if asked {
                return 130;
            }
            asked = true;
            let _ = std::fs::write(cancel_path(&r), b"");
            let _ = writeln!(out, "\r\n\x1b[2mmoe: cancelling {}… (Ctrl-C again to leave)\x1b[0m\r", r.id);
        }
        if r.state.ended() {
            let mark = match r.state {
                State::Done => "\x1b[32m✓\x1b[0m",
                State::Failed => "\x1b[31m✗\x1b[0m",
                _ => "■",
            };
            let _ = writeln!(out, "\r\n{mark} {} {} in {} · summary: {}\r", r.name, r.state.word(), moe_core::tasks::record::duration(r.secs(now())), r.summary);
            return r.exit.unwrap_or(0);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
