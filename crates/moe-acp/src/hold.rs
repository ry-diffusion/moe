//! Detached agent holder ("dtach for ACP"): one `moe hold` process per agent session owns the
//! agent, journals its stdout with sequence numbers and replays to whichever Moe attaches over
//! a Unix socket, so Moe can restart without killing the agent.
//!
//! Wire format, one JSON object per line. Client to holder: `{"moe_hold":"attach","from":N}`
//! first, then raw lines for the agent's stdin (or `{"moe_hold":"kill"}`). Holder to client:
//! `{"seq":N,"line":"<agent line>"}` and finally `{"exit":"<stderr tail>"}`.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::platform::{self, ProcessGroup, SocketId, UnixListener, UnixStream};
use crate::{AcpError, AgentKind, Result, start_child, tail_collector};

const JOURNAL_CAP: usize = 64 << 20;
/// How long a holder whose agent exited waits for a Moe to collect the exit notice.
const GRACE: Duration = Duration::from_secs(600);
/// After the agent exits, how long its stdout gets to reach EOF before the exit is delivered anyway.
const STDOUT_DRAIN: Duration = Duration::from_secs(2);
/// An agent nobody is attached to and that said nothing for this long is stopped
/// (`MOE_HOLD_IDLE_TTL`, seconds, overrides it).
const IDLE_TTL: Duration = Duration::from_hours(2);

pub fn run_dir() -> PathBuf {
    moe_db::data_dir().join("run")
}

pub fn sock_path(key: &str) -> PathBuf {
    run_dir().join(format!("{key}.sock"))
}

fn version_path(key: &str) -> PathBuf {
    run_dir().join(format!("{key}.version"))
}

/// Which Moe started the holder of `key`: it goes on when another one takes the place of that Moe. `None`: nobody wrote it down.
pub fn started_by(key: &str) -> Option<String> {
    std::fs::read_to_string(version_path(key)).ok().map(|v| v.trim().to_string())
}

/// Writes it down, right after [`spawn_with_env`].
pub fn note_version(key: &str, version: &str) {
    if let Err(e) = std::fs::write(version_path(key), version) {
        tracing::warn!(key, error = %e, "the version of an agent was not written down");
    }
}

pub(crate) fn alive_at(sock: &Path) -> bool {
    UnixStream::connect(sock).is_ok()
}

/// A holder answers on that session's socket.
pub fn alive(key: &str) -> bool {
    alive_at(&sock_path(key))
}

/// Stops the agent behind a holder Moe has no client for. Blocks up to 3 s: the connection stays
/// open until the holder is gone, since a kill sent into a connection the holder hasn't accepted
/// yet is dropped by macOS when the client closes right away.
pub fn kill(key: &str) {
    kill_at(&sock_path(key));
}

pub(crate) fn kill_at(sock: &Path) {
    let Ok((c, _rx)) = crate::Client::attach_no_replay(sock) else { return };
    c.terminate();
    let t = Instant::now();
    while alive_at(sock) && t.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn check_key(key: &str) -> Result<()> {
    if key.is_empty() || key.contains(['/', '\\', '\0']) {
        return Err(AcpError::Hold(format!("bad key {key:?}")));
    }
    Ok(())
}

fn close_and_remove(listener: &Mutex<Option<UnixListener>>, sock: &Path, id: SocketId) {
    // Drop the listener before unlinking: on Windows AF_UNIX, an open listener blocks removal/rebind.
    drop(listener.lock().unwrap().take());
    platform::remove_if_same_id(sock, id);
}

/// Starts `<current_exe> hold ...` fully detached and waits until its socket answers.
/// Any existing holder for `key` (e.g. a dead one lingering in `GRACE` or dying after `/clear`)
/// is cleared first so `connect()` never attaches to an exiting agent.
///
/// `extra_env` (e.g. `CLAUDE_CONFIG_DIR` / `CODEX_HOME`) goes to the holder and its child agent process.
pub fn spawn_with_env(key: &str, kind: AgentKind, cwd: &Path, extra_env: &[(String, String)]) -> Result<PathBuf> {
    check_key(key)?;
    // Before anything is stopped: launchd would only report an exit code for a binary that cannot run.
    let exe = crate::app_exe::current()?;
    let sock = sock_path(key);
    if alive_at(&sock) {
        tracing::info!(key, "clearing existing holder before spawning a fresh one");
        kill_at(&sock);
    }
    let (program, args) = kind.command();
    let logs = moe_db::logs_dir();
    std::fs::create_dir_all(&logs)?;
    let log = logs.join(format!("hold-{key}.log"));
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["hold", "--key", key, "--cwd"])
        .arg(cwd)
        .arg("--")
        .arg(program)
        .args(args)
        .envs(extra_env.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    let mut child = platform::spawn_detached(cmd, &log)?;
    tracing::info!(key, pid = child.id(), "holder started");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if alive_at(&sock) {
            // Reap it when it ends, without ever killing it, and release its launchd job entry.
            std::thread::Builder::new().name("moe-hold-reap".into()).spawn(move || {
                drop(child.wait());
                child.cleanup();
            }).expect("thread spawn");
            return Ok(sock);
        }
        if let Some(status) = child.try_wait()? {
            child.cleanup();
            return Err(AcpError::Hold(format!("holder exited early ({status}); see hold-{key}.log")));
        }
        if Instant::now() > deadline {
            return Err(AcpError::Hold(format!("holder socket did not come up; see hold-{key}.log")));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `moe hold --key K --cwd DIR -- PROGRAM ARGS...`
pub fn run_cli(args: &[String]) -> Result<()> {
    let usage = || AcpError::Hold("usage: moe hold --key K --cwd DIR -- PROGRAM [ARGS...]".into());
    let (mut key, mut cwd, mut it) = (None, None, args.iter());
    while let Some(a) = it.next() {
        match a.as_str() {
            "--key" => key = it.next(),
            "--cwd" => cwd = it.next(),
            "--" => {
                let rest: Vec<String> = it.cloned().collect();
                let (program, args) = rest.split_first().ok_or_else(usage)?;
                let key = key.ok_or_else(usage)?;
                let served = serve(key, Path::new(cwd.ok_or_else(usage)?), program, args);
                // The agent has exited and serve returned: drop our own finished launchd job. A failed serve keeps
                // the job so the app can read its exit status (it boots the job out itself).
                #[cfg(target_os = "macos")]
                if served.is_ok() {
                    platform::macos::bootout_self(key);
                }
                return served;
            }
            _ => return Err(usage()),
        }
    }
    Err(usage())
}

/// Agent lines by sequence number, oldest dropped past a byte cap.
struct Journal {
    lines: VecDeque<(u64, String)>,
    bytes: usize,
    cap: usize,
    last: u64,
}

impl Journal {
    fn new(cap: usize) -> Self {
        Journal { lines: VecDeque::new(), bytes: 0, cap, last: 0 }
    }

    fn push(&mut self, line: String) -> u64 {
        self.last += 1;
        self.bytes += line.len();
        self.lines.push_back((self.last, line));
        while self.bytes > self.cap && self.lines.len() > 1 {
            if let Some((_, old)) = self.lines.pop_front() {
                self.bytes -= old.len();
            }
        }
        self.last
    }

    fn since(&self, seq: u64) -> impl Iterator<Item = &(u64, String)> {
        self.lines.iter().filter(move |(s, _)| *s > seq)
    }
}

fn frame(seq: u64, line: &str) -> String {
    json!({"seq": seq, "line": line}).to_string()
}

fn exit_frame(tail: &str) -> String {
    json!({"exit": tail}).to_string()
}

/// The attached Moe. Writes go through `writer` and never under `State`'s lock, so a client that
/// stops reading (5 s write timeout) cannot delay anything else; `ctl` closes the socket without
/// needing the writer's lock, which also unblocks a stuck write at once.
struct ClientConn {
    generation: u64,
    writer: Arc<Mutex<UnixStream>>,
    ctl: UnixStream,
}

type Target = Option<(u64, Arc<Mutex<UnixStream>>)>;

struct State {
    journal: Journal,
    client: Option<ClientConn>,
    generation: u64,
    exit: Option<(String, Instant)>,
    delivered: bool,
    /// Last line to or from the agent: the idle TTL counts from here.
    last_activity: Instant,
}

impl State {
    /// Who a frame produced right now goes to; take it under the lock, write after releasing it.
    fn target(&self) -> Target {
        self.client.as_ref().map(|c| (c.generation, c.writer.clone()))
    }
}

/// Detaches the client of `generation` (if it is still the attached one) and closes its socket.
fn drop_client(state: &Mutex<State>, generation: u64) {
    let old = {
        let mut st = state.lock().unwrap();
        if st.client.as_ref().is_some_and(|c| c.generation == generation) { st.client.take() } else { None }
    };
    if let Some(c) = old {
        let _ = c.ctl.shutdown(std::net::Shutdown::Both);
    }
}

/// Writes to a client taken with [`State::target`], without holding `state`; one that cannot keep up
/// is dropped (the journal still has it).
fn write_client(state: &Mutex<State>, target: Target, text: &str) -> bool {
    let Some((generation, writer)) = target else { return false };
    if writeln!(writer.lock().unwrap(), "{text}").is_ok() {
        return true;
    }
    tracing::warn!("client write failed; detaching it");
    // Close it too: otherwise Moe stays attached to a holder that no longer sends it anything.
    drop_client(state, generation);
    false
}

/// Body of `moe hold`: runs until the agent exits and the exit was delivered (or the grace passed).
pub fn serve(key: &str, cwd: &Path, program: &str, args: &[String]) -> Result<()> {
    check_key(key)?;
    let dir = run_dir();
    std::fs::create_dir_all(&dir)?;
    platform::restrict_dir_permissions(&dir)?;
    serve_at(&sock_path(key), cwd, program, args, GRACE)
}

fn serve_at(sock: &Path, cwd: &Path, program: &str, args: &[String], grace: Duration) -> Result<()> {
    if alive_at(sock) {
        return Err(AcpError::Hold(format!("{} already has a holder", sock.display())));
    }
    // Bind before the agent starts: a failed bind must not leave an agent running with no holder.
    // Connections that arrive before the accept loop starts wait in the listen backlog.
    let _ = std::fs::remove_file(sock); // stale socket of a dead holder
    let raw_listener = UnixListener::bind(sock)?;
    let bound = || -> Result<platform::SocketId> {
        raw_listener.set_nonblocking(true)?;
        platform::socket_id(sock).ok_or_else(|| AcpError::Hold(format!("missing socket {}", sock.display())))
    };
    let my_id = match bound() {
        Ok(id) => id,
        Err(e) => {
            let _ = std::fs::remove_file(sock);
            return Err(e);
        }
    };
    let mut child = match start_child(program, args, cwd, true) {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(sock);
            return Err(e);
        }
    };
    let group = Arc::new(ProcessGroup::attach(&child));
    // Only this thread ever writes the agent's stdin: an agent that stops reading blocks it and
    // nothing else, so a connection can still read (and act on) a kill.
    let (stdin_tx, stdin_rx) = std::sync::mpsc::channel::<String>();
    let (Some(mut stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        // A started agent with a missing pipe must not outlive this holder.
        group.kill_tree(&mut child);
        let _ = child.wait();
        let _ = std::fs::remove_file(sock);
        return Err(AcpError::Pipe("stdio"));
    };
    {
        std::thread::Builder::new().name("moe-hold-stdin".into()).spawn(move || {
            for line in stdin_rx {
                if let Err(error) = writeln!(stdin, "{line}").and_then(|()| stdin.flush()) {
                    tracing::debug!(%error, "agent stdin closed");
                    break;
                }
            }
        }).expect("thread spawn");
    }
    let tail = tail_collector(stderr);
    let child = Arc::new(Mutex::new(child));
    let listener = Arc::new(Mutex::new(Some(raw_listener)));
    tracing::info!(sock = %sock.display(), "holder listening");

    let state = Arc::new(Mutex::new(State { journal: Journal::new(JOURNAL_CAP), client: None, generation: 0, exit: None, delivered: false, last_activity: Instant::now() }));
    let (eof_tx, eof_rx) = std::sync::mpsc::channel::<()>();
    {
        let state = state.clone();
        std::thread::Builder::new().name("moe-hold-stdout".into()).spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let (seq, target) = {
                    let mut st = state.lock().unwrap();
                    if st.exit.is_some() {
                        break;
                    }
                    st.last_activity = Instant::now();
                    (st.journal.push(line.clone()), st.target())
                };
                write_client(&state, target, &frame(seq, &line));
            }
            let _ = eof_tx.send(());
        }).expect("thread spawn");
    }
    {
        let (state, child, group, listener, sock) = (state.clone(), child.clone(), group.clone(), listener.clone(), sock.to_path_buf());
        std::thread::Builder::new().name("moe-hold-watch".into()).spawn(move || {
            // Watch the process, not stdout's EOF: anything else holding the pipe (a background child
            // the agent left, or a spawn elsewhere that inherited the fd) would hide the exit forever.
            let status = loop {
                {
                    let mut child = child.lock().unwrap();
                    match child.try_wait() {
                        Ok(None) => {}
                        Ok(Some(status)) => {
                            // Stop the remaining group promptly, before waiting for buffered output.
                            group.kill_descendants_after_exit(child.id());
                            break Some(status);
                        }
                        Err(error) => {
                            tracing::warn!(%error, "could not observe agent process");
                            break None;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            if eof_rx.recv_timeout(STDOUT_DRAIN).is_err() {
                tracing::warn!("agent exited but its stdout is still held open by another process");
            }
            let tail = tail.lock().unwrap().trim().to_string();
            tracing::info!(?status, "agent exited");
            let target = {
                let mut st = state.lock().unwrap();
                st.exit = Some((tail.clone(), Instant::now()));
                // Unlinked before the notice goes out, so `alive()` right after it sees the agent as gone.
                // With no client the socket stays: a Moe that comes back can still collect the end.
                if st.client.is_some() {
                    close_and_remove(&listener, &sock, my_id);
                }
                st.target()
            };
            let sent = write_client(&state, target, &exit_frame(&tail));
            // `|=`: a kill from Moe already counts as delivered (see handle).
            state.lock().unwrap().delivered |= sent;
        }).expect("thread spawn");
    }

    // TTL: with no Moe attached and nothing said either way for this long, the agent is
    // abandoned (Moe was quit and never came back): stop it instead of keeping it forever.
    let idle_ttl = std::env::var("MOE_HOLD_IDLE_TTL").ok().and_then(|s| s.parse().ok()).map_or(IDLE_TTL, Duration::from_secs);
    let mut expired = false;
    loop {
        let accepted = listener.lock().unwrap().as_ref().map(UnixListener::accept);
        match accepted {
            Some(Ok((conn, _))) => {
                let _ = conn.set_nonblocking(false);
                let (state, stdin, child, group, listener, sock) = (state.clone(), stdin_tx.clone(), child.clone(), group.clone(), listener.clone(), sock.to_path_buf());
                std::thread::Builder::new().name("moe-hold-conn".into()).spawn(move || {
                    if let Err(e) = handle(conn, &state, &stdin, &child, &group, &listener, &sock, my_id) {
                        tracing::debug!(error = %e, "client connection ended");
                    }
                }).expect("thread spawn");
            }
            Some(Err(e)) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(20)),
            Some(Err(e)) => tracing::warn!(error = %e, "accept failed"),
            None => std::thread::sleep(Duration::from_millis(20)),
        }
        let st = state.lock().unwrap();
        if st.exit.as_ref().is_some_and(|(_, at)| st.delivered || expired || at.elapsed() > grace) {
            break;
        }
        if !expired && st.exit.is_none() && st.client.is_none() && st.last_activity.elapsed() > idle_ttl {
            tracing::info!(idle_secs = st.last_activity.elapsed().as_secs(), "idle TTL reached with no client; stopping the agent");
            expired = true;
            kill_agent(&child, &group);
        }
    }
    close_and_remove(&listener, sock, my_id);
    tracing::info!("holder done");
    Ok(())
}

/// Ends the agent and everything it started (`claude`, its MCP servers): killing only the adapter
/// leaves them behind.
fn kill_agent(child: &Mutex<std::process::Child>, group: &ProcessGroup) {
    let mut c = child.lock().unwrap();
    // Already gone: its pid (and group id) may belong to another process by now.
    if c.try_wait().ok().flatten().is_some() {
        return;
    }
    group.kill_tree(&mut c);
}

fn handle(
    conn: UnixStream,
    state: &Mutex<State>,
    stdin: &std::sync::mpsc::Sender<String>,
    child: &Mutex<std::process::Child>,
    group: &ProcessGroup,
    listener: &Mutex<Option<UnixListener>>,
    sock: &Path,
    my_id: SocketId,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(conn.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let hello: Value = serde_json::from_str(first.trim()).unwrap_or_default();
    if hello["moe_hold"] != "attach" {
        return Ok(()); // a liveness probe, or noise
    }
    let from = hello["from"].as_u64().unwrap_or(0);
    let live = conn.try_clone()?;
    live.set_write_timeout(Some(Duration::from_secs(5)))?;
    let writer = Arc::new(Mutex::new(live));
    let ctl = conn.try_clone()?;
    // Everything is decided under `state`; the writes happen after releasing it. The writer's lock is
    // taken first (nobody else has it yet) so live frames queue behind the replay and stay in order.
    let (mine, replay, exit, old, mut out) = {
        let mut st = state.lock().unwrap();
        let old = st.client.take();
        st.generation += 1;
        let generation = st.generation;
        let replay: Vec<String> = st.journal.since(from).map(|(seq, line)| frame(*seq, line)).collect();
        tracing::info!(from, last = st.journal.last, "client attached");
        let exit = st.exit.as_ref().map(|(tail, _)| tail.clone());
        if exit.is_some() {
            close_and_remove(listener, sock, my_id); // before the notice: see the stdout thread
        }
        let out = writer.lock().unwrap();
        st.client = Some(ClientConn { generation, writer: writer.clone(), ctl });
        (generation, replay, exit, old, out)
    };
    if let Some(old) = old {
        let _ = old.ctl.shutdown(std::net::Shutdown::Both);
    }
    let sent = replay.iter().all(|f| writeln!(out, "{f}").is_ok()) && exit.as_ref().is_none_or(|tail| writeln!(out, "{}", exit_frame(tail)).is_ok());
    drop(out);
    if exit.is_some() {
        // The socket was unlinked above, so nobody can attach again to collect the exit: even if this
        // write failed (the client already hung up, e.g. `kill_at` returning), lingering GRACE is pointless.
        state.lock().unwrap().delivered = true;
    }
    if !sent {
        drop_client(state, mine); // Moe sees EOF instead of waiting on nothing
        return Ok(());
    }
    for line in reader.lines() {
        let line = line?;
        if serde_json::from_str::<Value>(&line).is_ok_and(|v| v["moe_hold"] == "kill") {
            tracing::info!("kill requested");
            // Unlink right away so a quick reconnect (e.g. right after /clear) never attaches to
            // this dying holder; `remove_if_same_id` ensures our exit won't unlink a newer one.
            close_and_remove(listener, sock, my_id);
            // Moe asked for it, so it already knows: without this the holder lingers GRACE with a live socket
            // and the next connect attaches to the dead agent ("agent exited" on the first message).
            state.lock().unwrap().delivered = true;
            kill_agent(child, group);
            continue;
        }
        state.lock().unwrap().last_activity = Instant::now();
        stdin.send(line).map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
    }
    let mut st = state.lock().unwrap();
    if st.client.as_ref().is_some_and(|c| c.generation == mine) {
        st.client = None;
        tracing::info!("client detached; the agent keeps running");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Client, Event};
    use futures::channel::mpsc::UnboundedReceiver;

    #[test]
    fn journal_replays_from_a_seq_and_drops_the_oldest() {
        let mut j = Journal::new(10);
        for l in ["aaaa", "bbbb", "cccc"] {
            j.push(l.into());
        }
        assert_eq!(j.since(0).map(|(s, _)| *s).collect::<Vec<_>>(), [2, 3], "oldest dropped past the cap");
        assert_eq!(j.since(2).map(|(_, l)| l.as_str()).collect::<Vec<_>>(), ["cccc"]);
        assert_eq!(j.since(3).count(), 0);
    }

    /// Bounded: a holder thread that panicked (e.g. bind failed) must fail the test, not hang the gates.
    fn wait_alive(sock: &Path, holder: &std::thread::JoinHandle<()>) {
        let end = Instant::now() + Duration::from_secs(15);
        while !alive_at(sock) {
            assert!(!holder.is_finished(), "holder exited before listening");
            assert!(Instant::now() < end, "holder never listened");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn join_within(holder: std::thread::JoinHandle<()>, what: &str) {
        let end = Instant::now() + Duration::from_secs(15);
        while !holder.is_finished() {
            assert!(Instant::now() < end, "{what} never finished");
            std::thread::sleep(Duration::from_millis(10));
        }
        holder.join().unwrap();
    }

    /// A Windows of the CI that just started took more than 10 s to open the first PowerShell (2026-12-31).
    const FIRST: Duration = Duration::from_secs(60);

    fn next(rx: &mut UnboundedReceiver<Event>) -> Event {
        let end = Instant::now() + FIRST;
        while Instant::now() < end {
            match rx.try_recv() {
                Ok(Event::Seq(_)) => {}
                Ok(e) => return e,
                Err(futures::channel::mpsc::TryRecvError::Empty) => {}
                Err(e) => panic!("channel closed: {e:?}"),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no event in {FIRST:?}");
    }

    #[cfg(unix)]
    fn shell_inline(script: &str) -> (&'static str, Vec<String>) {
        ("/bin/sh", vec!["-c".into(), script.into()])
    }

    #[cfg(windows)]
    fn shell_inline(script: &str) -> (&'static str, Vec<String>) {
        ("powershell.exe", vec!["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-Command".into(), script.into()])
    }

    #[cfg(unix)]
    fn shell_file(dir: &Path, name: &str, script: &str) -> (&'static str, Vec<String>) {
        let p = dir.join(format!("{name}.sh"));
        std::fs::write(&p, script).unwrap();
        ("/bin/sh", vec![p.display().to_string()])
    }

    #[cfg(windows)]
    fn shell_file(dir: &Path, name: &str, script: &str) -> (&'static str, Vec<String>) {
        let p = dir.join(format!("{name}.ps1"));
        std::fs::write(&p, script).unwrap();
        ("powershell.exe", vec!["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), p.display().to_string()])
    }

    #[cfg(unix)]
    fn stream_pair(dir: &Path) -> (UnixStream, UnixStream) {
        let _ = dir;
        UnixStream::pair().unwrap()
    }

    #[cfg(windows)]
    fn stream_pair(dir: &Path) -> (UnixStream, UnixStream) {
        let sock = dir.join("pair.sock");
        let _ = std::fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();
        let client = UnixStream::connect(&sock).unwrap();
        let (server, _) = listener.accept().unwrap();
        drop(listener);
        let _ = std::fs::remove_file(&sock);
        (server, client)
    }

    #[cfg(windows)]
    fn pid_alive(pid: u32) -> bool {
        let out = std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&format!(r#""{pid}""#))
    }

    #[cfg(windows)]
    fn kill_pid(pid: u32) {
        let _ = std::process::Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).status();
    }

    /// A fake agent behind a real socket: replay from a seq, an orphan response, the exit notice.
    #[test]
    fn holder_replays_and_survives_a_client() {
        let dir = moe_tmp::TempPath::new("moe-hold", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        let (prog, args) = shell_file(
            &dir,
            "agent",
            r#"echo '{"jsonrpc":"2.0","method":"session/update","params":{"n":1}}'
echo '{"jsonrpc":"2.0","method":"session/update","params":{"n":2}}'
read l
echo '{"jsonrpc":"2.0","id":99,"result":{"stopReason":"end_turn"}}'"#,
        );
        #[cfg(windows)]
        let (prog, args) = shell_file(
            &dir,
            "agent",
            r#"[Console]::Out.WriteLine('{"jsonrpc":"2.0","method":"session/update","params":{"n":1}}')
[Console]::Out.WriteLine('{"jsonrpc":"2.0","method":"session/update","params":{"n":2}}')
$null = [Console]::In.ReadLine()
[Console]::Out.WriteLine('{"jsonrpc":"2.0","id":99,"result":{"stopReason":"end_turn"}}')"#,
        );
        let sock = dir.join("h.sock");
        let server = {
            let (sock, dir) = (sock.clone(), dir.to_path_buf());
            std::thread::spawn(move || serve_at(&sock, &dir, prog, &args, Duration::from_secs(5)).unwrap())
        };
        while !alive_at(&sock) {
            std::thread::sleep(Duration::from_millis(20));
        }

        let (c1, mut rx1) = Client::attach(&sock, 0).unwrap();
        for n in 1..=2 {
            assert!(matches!(next(&mut rx1), Event::Update(v) if v["n"] == n));
        }
        while c1.seq() < 2 {
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(c1); // Moe goes away; the agent keeps running

        let (c2, mut rx2) = Client::attach(&sock, 1).unwrap();
        assert!(matches!(next(&mut rx2), Event::Update(v) if v["n"] == 2), "only lines after seq 1 are replayed");
        drop(c2.request("ping", json!({})));
        assert!(matches!(next(&mut rx2), Event::Orphan(v) if v["id"] == 99));
        assert!(matches!(next(&mut rx2), Event::Exited(_)));
        assert!(!sock.exists(), "the socket is gone before Moe sees the exit, so alive() says dead");
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A client that can't keep up is closed, not left attached to nothing.
    #[test]
    fn dropped_slow_client_gets_eof() {
        use std::io::Read;
        let dir = moe_tmp::TempPath::new("moe-hold-pair", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (a, mut b) = stream_pair(&dir);
        a.set_write_timeout(Some(Duration::from_millis(100))).unwrap();
        let ctl = a.try_clone().unwrap(); // like handle's reader: dropping the writer alone doesn't close it
        let state = Mutex::new(State { journal: Journal::new(10), client: Some(ClientConn { generation: 1, writer: Arc::new(Mutex::new(a)), ctl }), generation: 1, exit: None, delivered: false, last_activity: Instant::now() });
        b.set_read_timeout(Some(Duration::from_secs(2))).unwrap(); // macOS refuses it once the pair is shut down
        let target = state.lock().unwrap().target();
        assert!(!write_client(&state, target, &"x".repeat(16 << 20)), "nobody reads: the write times out");
        assert!(state.lock().unwrap().client.is_none());
        assert!(b.read_to_end(&mut Vec::new()).is_ok(), "the peer sees EOF");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Killing an agent that already exited must not signal its (possibly reused) process group.
    #[test]
    fn kill_agent_skips_an_exited_agent() {
        #[cfg(unix)]
        {
            // Not the other test's length: both pgrep/pkill by it while running in parallel.
            let secs = 6001 + std::process::id() % 3000;
            let dir = std::env::temp_dir();
            let (prog, args) = shell_inline(&format!("sleep {secs} & exit 0"));
            let mut c = start_child(prog, &args, &dir, true).unwrap();
            let group = ProcessGroup::attach(&c);
            while c.try_wait().unwrap().is_none() {
                std::thread::sleep(Duration::from_millis(10));
            }
            let alive = || std::process::Command::new("pgrep").args(["-f", &format!("sleep {secs}")]).output().unwrap().status.success();
            // The shell can exit before its background job has exec'd `sleep`: wait for it, or a busy machine fails the test.
            let end = Instant::now() + Duration::from_secs(10);
            while !alive() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
            kill_agent(&Mutex::new(c), &group);
            let survived = alive();
            let _ = std::process::Command::new("pkill").args(["-f", &format!("sleep {secs}")]).status();
            assert!(survived, "the group of an exited agent was signalled");
        }
        #[cfg(windows)]
        {
            let dir = moe_tmp::TempPath::new("moe-hold-exited", "");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let pid_file = dir.join("bg.pid");
            let script = format!(
                "$p = Start-Process -WindowStyle Hidden -PassThru powershell.exe -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 60'; [IO.File]::WriteAllText('{}', $p.Id); exit 0",
                pid_file.display()
            );
            let (prog, args) = shell_inline(&script);
            let mut c = start_child(prog, &args, &dir, true).unwrap();
            let group = ProcessGroup::attach(&c);
            while c.try_wait().unwrap().is_none() {
                std::thread::sleep(Duration::from_millis(10));
            }
            let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
            kill_agent(&Mutex::new(c), &group);
            let survived = pid_alive(pid);
            drop(group);
            kill_pid(pid);
            let _ = std::fs::remove_dir_all(&dir);
            assert!(survived, "the group of an exited agent was signalled");
        }
    }

    /// Moe kills the agent and drops the client before the exit arrives (`/clear`): the holder
    /// must not linger its grace with a live socket, or the next connect attaches to a dead agent.
    #[test]
    fn killed_agent_does_not_leave_a_live_holder() {
        let dir = moe_tmp::TempPath::new("moe-hold-kill", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("h.sock");
        let server = {
            let (sock, dir) = (sock.clone(), dir.to_path_buf());
            #[cfg(unix)]
            let (prog, args) = shell_inline(r#"echo '{"jsonrpc":"2.0","method":"session/update","params":{"n":1}}'; read l"#);
            #[cfg(windows)]
            let (prog, args) = shell_inline(r#"[Console]::Out.WriteLine('{"jsonrpc":"2.0","method":"session/update","params":{"n":1}}'); $null = [Console]::In.ReadLine()"#);
            std::thread::spawn(move || serve_at(&sock, &dir, prog, &args, Duration::from_secs(600)).unwrap())
        };
        while !alive_at(&sock) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let (c, mut rx) = Client::attach(&sock, 0).unwrap();
        // The replayed line proves the holder accepted us: a kill sent into an unaccepted connection can be lost.
        assert!(matches!(next(&mut rx), Event::Update(v) if v["n"] == 1));
        c.terminate();
        drop(c);
        let t = Instant::now();
        while !server.is_finished() {
            assert!(t.elapsed() < Duration::from_secs(20), "holder still up after the kill");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!sock.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A kill must end the agent's descendants too (`claude`, MCP servers), not only the adapter,
    /// even when SIGTERM is ignored in the environment (the grandchild inherits that).
    #[test]
    fn kill_ends_the_agents_descendants() {
        let dir = moe_tmp::TempPath::new("moe-hold-group", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("h.sock");
        #[cfg(unix)]
        {
            // A sleep length unique to this run, so a leftover from another run is not mistaken for ours.
            let secs = 1000 + std::process::id() % 5000;
            let server = {
                let (sock, dir) = (sock.clone(), dir.to_path_buf());
                // `trap '' TERM`: the grandchild ignores SIGTERM, as under a runner that does. The second leads a group of its own, as what
                // Claude leaves in the background (MOE-1475).
                let (prog, args) = shell_inline(&format!(r#"trap '' TERM; echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"n":1}}}}'; sleep {secs} & perl -e 'setpgrp(0, 0); exec @ARGV' sleep {secs} & read l"#));
                std::thread::spawn(move || serve_at(&sock, &dir, prog, &args, Duration::from_secs(600)).unwrap())
            };
            while !alive_at(&sock) {
                std::thread::sleep(Duration::from_millis(20));
            }
            let (c, mut rx) = Client::attach(&sock, 0).unwrap();
            assert!(matches!(next(&mut rx), Event::Update(v) if v["n"] == 1));
            let grandchildren = || String::from_utf8(std::process::Command::new("pgrep").args(["-f", &format!("^sleep {secs}")]).output().unwrap().stdout).unwrap().lines().count();
            let t = Instant::now();
            while grandchildren() < 2 {
                assert!(t.elapsed() < Duration::from_secs(20), "the agent's grandchildren never started");
                std::thread::sleep(Duration::from_millis(20));
            }
            c.terminate();
            drop(c);
            let t = Instant::now();
            while grandchildren() > 0 || !server.is_finished() {
                assert!(t.elapsed() < Duration::from_secs(20), "a grandchild or the holder survived the kill");
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(!sock.exists());
        }
        #[cfg(windows)]
        {
            let pid_file = dir.join("grand.pid");
            let server = {
                let (sock, dir, pid_file) = (sock.clone(), dir.to_path_buf(), pid_file.clone());
                let (prog, args) = shell_inline(&format!(
                    r#"$p = Start-Process -WindowStyle Hidden -PassThru powershell.exe -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 60'; [IO.File]::WriteAllText('{}', $p.Id); [Console]::Out.WriteLine('{{"jsonrpc":"2.0","method":"session/update","params":{{"n":1}}}}'); $null = [Console]::In.ReadLine()"#,
                    pid_file.display()
                ));
                std::thread::spawn(move || serve_at(&sock, &dir, prog, &args, Duration::from_secs(600)).unwrap())
            };
            while !alive_at(&sock) {
                std::thread::sleep(Duration::from_millis(20));
            }
            let (c, mut rx) = Client::attach(&sock, 0).unwrap();
            assert!(matches!(next(&mut rx), Event::Update(v) if v["n"] == 1));
            let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
            assert!(pid_alive(pid), "the agent's grandchild should be running");
            c.terminate();
            drop(c);
            let t = Instant::now();
            while pid_alive(pid) || !server.is_finished() {
                assert!(t.elapsed() < Duration::from_secs(20), "grandchild or holder survived the kill");
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(!sock.exists());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The agent crashes on its own, leaving children (claude, MCP servers): they die with it.
    #[test]
    fn a_crashed_agent_takes_its_children_along() {
        let dir = moe_tmp::TempPath::new("moe-hold-crash", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        {
            // Not the other tests' lengths: they pgrep/pkill by theirs while running in parallel.
            let secs = 9001 + std::process::id() % 2000;
            let (prog, args) = shell_inline(&format!("sleep {secs} >/dev/null 2>&1 </dev/null & sleep 0.3; exit 3"));
            let server = {
                let dir = dir.to_path_buf();
                std::thread::spawn(move || serve_at(&dir.join("h.sock"), &dir, prog, &args, Duration::from_secs(1)).unwrap())
            };
            let child = || std::process::Command::new("pgrep").args(["-f", &format!("sleep {secs}")]).output().unwrap().status.success();
            let t = Instant::now();
            while !server.is_finished() {
                assert!(t.elapsed() < Duration::from_secs(10), "holder never finished");
                std::thread::sleep(Duration::from_millis(20));
            }
            let t = Instant::now();
            while child() {
                assert!(t.elapsed() < Duration::from_secs(20), "the crashed agent's child survived");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        #[cfg(windows)]
        {
            let pid_file = dir.join("crash.pid");
            let (prog, args) = shell_inline(&format!(
                "$p = Start-Process -WindowStyle Hidden -PassThru powershell.exe -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 60'; [IO.File]::WriteAllText('{}', $p.Id); Start-Sleep -Milliseconds 300; exit 3",
                pid_file.display()
            ));
            let server = {
                let dir = dir.to_path_buf();
                std::thread::spawn(move || serve_at(&dir.join("h.sock"), &dir, prog, &args, Duration::from_secs(1)).unwrap())
            };
            let t = Instant::now();
            while !server.is_finished() {
                assert!(t.elapsed() < FIRST, "holder never finished");
                std::thread::sleep(Duration::from_millis(20));
            }
            let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
            let t = Instant::now();
            while pid_alive(pid) {
                assert!(t.elapsed() < Duration::from_secs(20), "the crashed agent's child survived");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `kill` right after the holder comes up, with no output to wait for: the agent still dies.
    #[test]
    fn kill_without_a_client_ends_the_holder() {
        let dir = moe_tmp::TempPath::new("moe-hold-kill2", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("h.sock");
        let server = {
            let (sock, dir) = (sock.clone(), dir.to_path_buf());
            #[cfg(unix)]
            let (prog, args) = shell_inline("read l");
            #[cfg(windows)]
            let (prog, args) = shell_inline("$null = [Console]::In.ReadLine()");
            std::thread::spawn(move || serve_at(&sock, &dir, prog, &args, Duration::from_secs(600)).unwrap())
        };
        while !alive_at(&sock) {
            std::thread::sleep(Duration::from_millis(5));
        }
        kill_at(&sock);
        let t = Instant::now();
        while !server.is_finished() {
            assert!(t.elapsed() < Duration::from_secs(20), "holder still up after kill");
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Moe restarts in the middle of a turn and the turn ends while no client is attached:
    /// the next attach, from the seq Moe saved, still gets the turn's end.
    #[test]
    fn turn_end_while_no_client_reaches_the_next_attach() {
        let dir = moe_tmp::TempPath::new("moe-hold-away", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (away, ended) = (dir.join("away"), dir.join("ended"));
        #[cfg(unix)]
        let (prog, args) = shell_file(
            &dir,
            "agent",
            &format!(
                r#"read l
echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"n":1}}}}'
while [ ! -e '{away}' ]; do sleep 0.02; done
echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"n":2}}}}'
echo '{{"jsonrpc":"2.0","id":99,"result":{{"stopReason":"end_turn"}}}}'
touch '{ended}'
read l"#,
                away = away.display(),
                ended = ended.display()
            ),
        );
        #[cfg(windows)]
        let (prog, args) = shell_file(
            &dir,
            "agent",
            &format!(
                r#"$null = [Console]::In.ReadLine()
[Console]::Out.WriteLine('{{"jsonrpc":"2.0","method":"session/update","params":{{"n":1}}}}')
while (-not (Test-Path '{away}')) {{ Start-Sleep -Milliseconds 20 }}
[Console]::Out.WriteLine('{{"jsonrpc":"2.0","method":"session/update","params":{{"n":2}}}}')
[Console]::Out.WriteLine('{{"jsonrpc":"2.0","id":99,"result":{{"stopReason":"end_turn"}}}}')
[IO.File]::WriteAllText('{ended}', '')
$null = [Console]::In.ReadLine()"#,
                away = away.display(),
                ended = ended.display()
            ),
        );
        let sock = dir.join("h.sock");
        let server = {
            let (sock, dir) = (sock.clone(), dir.to_path_buf());
            std::thread::spawn(move || serve_at(&sock, &dir, prog, &args, Duration::from_secs(5)).unwrap())
        };
        while !alive_at(&sock) {
            std::thread::sleep(Duration::from_millis(20));
        }

        let (c1, mut rx1) = Client::attach(&sock, 0).unwrap();
        let _turn = c1.request("session/prompt", json!({}));
        assert!(matches!(next(&mut rx1), Event::Update(v) if v["n"] == 1));
        let saved = c1.seq();
        assert_eq!(saved, 1);
        drop(c1); // restart: Moe is gone mid-turn
        std::fs::write(&away, "").unwrap();
        while !ended.exists() {
            std::thread::sleep(Duration::from_millis(10));
        }

        let (c2, mut rx2) = Client::attach(&sock, saved).unwrap();
        assert!(matches!(next(&mut rx2), Event::Update(v) if v["n"] == 2), "the rest of the turn is replayed");
        assert!(matches!(next(&mut rx2), Event::Orphan(v) if v["id"] == 99 && v["result"]["stopReason"] == "end_turn"), "and its end");
        c2.terminate();
        assert!(matches!(next(&mut rx2), Event::Exited(_)));
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Something still holding the agent's stdout (a background child it left, or a spawn elsewhere in
    /// the process that inherited the pipe) must not hide the exit, and what the agent left is stopped.
    #[cfg(unix)]
    #[test]
    fn exit_is_seen_while_a_leftover_holds_stdout() {
        let dir = moe_tmp::TempPath::new("moe-hold-leftover", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("h.sock");
        let server = {
            let (sock, dir) = (sock.clone(), dir.to_path_buf());
            let (prog, args) = shell_inline(
                r#"sleep 15 & echo '{"jsonrpc":"2.0","method":"session/update","params":{"n":1}}'; exit 0"#,
            );
            std::thread::spawn(move || serve_at(&sock, &dir, prog, &args, Duration::from_secs(600)).unwrap())
        };
        wait_alive(&sock, &server);
        let (_c, mut rx) = Client::attach(&sock, 0).unwrap();
        assert!(matches!(next(&mut rx), Event::Update(v) if v["n"] == 1), "the last update must arrive before exit");
        assert!(matches!(next(&mut rx), Event::Exited(_)), "the exit was hidden by the open stdout");
        join_within(server, "holder");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "subprocess fixture for exit_is_delivered_with_stdout_open_outside_the_agent_group"]
    // This process must exit first. The test releases the reparented writer.
    #[allow(clippy::zombie_processes)]
    fn agent_with_external_stdout_writer() {
        use std::os::unix::process::CommandExt;

        let _writer = std::process::Command::new("sh")
            .args(["-c", r#"i=0
while [ ! -e release ] && [ "$i" -lt 300 ]; do
    sleep 0.05
    i=$((i + 1))
done
touch writer-ended"#])
            .process_group(0)
            .spawn()
            .unwrap();
        println!(r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"n":1}}}}"#);
    }

    #[cfg(unix)]
    #[test]
    fn exit_is_delivered_with_stdout_open_outside_the_agent_group() {
        let dir = moe_tmp::TempPath::new("moe-hold-external-writer", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("h.sock");
        let server = {
            let (sock, dir) = (sock.clone(), dir.to_path_buf());
            let exe = std::env::current_exe().unwrap();
            let args = ["--exact", "hold::tests::agent_with_external_stdout_writer", "--ignored", "--nocapture"].map(str::to_string);
            std::thread::spawn(move || serve_at(&sock, &dir, exe.to_str().unwrap(), &args, Duration::from_secs(600)).unwrap())
        };
        wait_alive(&sock, &server);
        let (_client, mut rx) = Client::attach(&sock, 0).unwrap();
        assert!(matches!(next(&mut rx), Event::Update(v) if v["n"] == 1));
        assert!(matches!(next(&mut rx), Event::Exited(_)));
        assert!(!dir.join("writer-ended").exists(), "the exit arrived while stdout was still open");
        std::fs::write(dir.join("release"), "").unwrap();
        join_within(server, "holder");
        let end = Instant::now() + Duration::from_secs(10);
        while !dir.join("writer-ended").exists() {
            assert!(Instant::now() < end, "the external writer did not shut down");
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A holder whose agent exited while no Moe was attached lingers GRACE on its socket;
    /// `kill_at` clears it immediately so a fresh holder can bind the same path, and the
    /// old holder's shutdown must not unlink the new holder's socket.
    #[cfg(unix)]
    #[test]
    fn a_failed_bind_does_not_start_the_agent() {
        let dir = moe_tmp::TempPath::new("moe-hold-bindfail", "");
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("started");
        let script = format!("echo $$ > '{}'; sleep 300", marker.display());
        // The socket's parent directory does not exist, so bind fails.
        let sock = dir.join("missing").join("h.sock");
        let e = serve_at(&sock, &dir, "/bin/sh", &["-c".into(), script], Duration::from_secs(1));
        assert!(e.is_err());
        std::thread::sleep(Duration::from_millis(300));
        assert!(!marker.exists(), "the agent was started although bind failed");
    }

    #[test]
    fn dead_holder_in_grace_is_cleared_for_fresh_spawn() {
        let dir = moe_tmp::TempPath::new("moe-hold-grace", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("h.sock");
        // First holder's agent exits immediately with no client attached, leaving the socket in GRACE.
        let old = {
            let (sock, dir) = (sock.clone(), dir.to_path_buf());
            let (prog, args) = shell_inline("exit 0");
            std::thread::spawn(move || serve_at(&sock, &dir, prog, &args, Duration::from_secs(600)).unwrap())
        };
        wait_alive(&sock, &old);
        std::thread::sleep(Duration::from_millis(120));
        assert!(alive_at(&sock), "dead holder should still be lingering in GRACE");

        // Clearing before spawning a fresh holder removes the dead socket and lets a live one bind.
        kill_at(&sock);
        assert!(!alive_at(&sock));

        let fresh = {
            let (sock, dir) = (sock.clone(), dir.to_path_buf());
            #[cfg(unix)]
            let (prog, args) = shell_inline(r#"echo '{"jsonrpc":"2.0","method":"session/update","params":{"n":7}}'; read l"#);
            #[cfg(windows)]
            let (prog, args) = shell_inline(r#"[Console]::Out.WriteLine('{"jsonrpc":"2.0","method":"session/update","params":{"n":7}}'); $null = [Console]::In.ReadLine()"#);
            std::thread::spawn(move || serve_at(&sock, &dir, prog, &args, Duration::from_secs(600)).unwrap())
        };
        wait_alive(&sock, &fresh);
        join_within(old, "old holder");
        // Old holder finishing must not have unlinked the fresh holder's socket.
        assert!(alive_at(&sock), "old holder unlinked the new holder's socket");

        let (c, mut rx) = Client::attach(&sock, 0).unwrap();
        assert!(matches!(next(&mut rx), Event::Update(v) if v["n"] == 7));
        c.terminate();
        join_within(fresh, "fresh holder");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An agent that never reads stdin and a client that keeps writing into it: the stdin pipe fills,
    /// the write blocks, and a kill on that same connection must still be read and obeyed.
    #[cfg(unix)]
    #[test]
    fn kill_works_while_an_agent_stdin_write_is_blocked() {
        use std::io::Write as _;
        let dir = moe_tmp::TempPath::new("moe-hold-stuck", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("h.sock");
        let server = {
            let (sock, dir) = (sock.clone(), dir.to_path_buf());
            let (prog, args) = shell_inline(r#"echo '{"jsonrpc":"2.0","method":"session/update","params":{"n":1}}'; sleep 600"#);
            std::thread::spawn(move || serve_at(&sock, &dir, prog, &args, Duration::from_secs(600)).unwrap())
        };
        wait_alive(&sock, &server);
        // Raw connection: the kill must travel on the very connection whose lines are stuck.
        let mut raw = UnixStream::connect(&sock).unwrap();
        writeln!(raw, r#"{{"moe_hold":"attach","from":0}}"#).unwrap();
        let mut reader = BufReader::new(raw.try_clone().unwrap());
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        assert!(first.contains("session/update"), "attached: {first}");
        let big = "x".repeat(60_000);
        for _ in 0..40 {
            writeln!(raw, "{big}").unwrap(); // 2.4 MB: far past the pipe buffer, the agent never reads
        }
        std::thread::sleep(Duration::from_millis(300));
        writeln!(raw, r#"{{"moe_hold":"kill"}}"#).unwrap();
        join_within(server, "holder");
        assert!(!sock.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod dir_tests {
    /// Existing sockets and run dirs must still be found where they were before the dirs were shared.
    #[test]
    fn platform_dirs_keep_their_macos_locations() {
        let home = crate::home_dir();
        assert_eq!(super::run_dir(), home.join("Library/Application Support/Moe/run"));
        assert_eq!(crate::logs_dir(), home.join("Library/Logs/Moe"));
        assert_eq!(moe_db::data_dir().join("moe.sock"), home.join("Library/Application Support/Moe/moe.sock"));
    }
}
