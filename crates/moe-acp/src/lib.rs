#![cfg_attr(test, allow(clippy::disallowed_methods))] // tests may spawn unnamed threads
//! Agent Client Protocol (v1) client: newline-delimited JSON-RPC over an agent's stdio.
//!
//! Plain threads and channels, no async runtime, so the GPUI app can await the
//! oneshots on its own executor. Updates are handed over as raw JSON; parsing them
//! into chat items is moe-core's job.

pub mod app_exe;
pub mod attribution;
pub mod hold;
mod platform;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures::channel::{mpsc, oneshot};
pub use platform::UnixStream;
use serde_json::{Value, json};

pub use attribution::Attribution;
pub use platform::{UnixListener, configure_background_command, home_dir, restrict_dir_permissions, search_path, which};
pub use platform::{ProcessGroup, configure_child};
#[cfg(unix)]
pub use platform::{run_in_process_group, run_in_process_group_observed, run_in_process_group_with_input};
#[cfg(target_os = "macos")]
pub use platform::macos as launchd;
pub use moe_db::logs_dir;

#[derive(Debug, thiserror::Error)]
pub enum AcpError {
    #[error("working directory {cwd} is unavailable: {source}")]
    WorkingDirectory { cwd: PathBuf, source: std::io::Error },
    #[error("{0} not found (looked in PATH, ~/.local/bin, Homebrew, mise)")]
    NotFound(String),
    #[error("could not start {bin}: {source}")]
    Spawn { bin: String, source: std::io::Error },
    #[error("the agent process has no {0} pipe")]
    Pipe(&'static str),
    #[error("agent exited")]
    Exited,
    #[error("the agent did not answer within {0} s")]
    Timeout(u64),
    #[error("{message}")]
    Rpc { code: i64, message: String },
    #[error("unexpected reply: {0}")]
    Protocol(&'static str),
    #[error("could not select model {model}: {reason}")]
    ModelChoice { model: String, reason: String },
    /// The binary holders, MCP servers and task runners start from cannot run (card #1164). In the user's words: it is shown as it is.
    #[error("o app em dist está quebrado; rode a task bundle ({}: {why})", exe.display())]
    BrokenApp { exe: PathBuf, why: String },
    #[error("agent holder: {0}")]
    Hold(String),
    #[error("holder socket: {0}")]
    Socket(#[from] std::io::Error),
}

pub type Result<T, E = AcpError> = std::result::Result<T, E>;

/// The agents Moe can drive on day 1.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum AgentKind {
    Agy,
    Claude,
    Codex,
}

impl AgentKind {
    pub const ALL: [AgentKind; 3] = [AgentKind::Claude, AgentKind::Codex, AgentKind::Agy];

    pub fn name(self) -> &'static str {
        match self {
            AgentKind::Agy => "Antigravity",
            AgentKind::Claude => "Claude Code",
            AgentKind::Codex => "Codex",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            AgentKind::Agy => "agy",
            AgentKind::Claude => "claude",
            AgentKind::Codex => "codex",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.code() == s)
    }

    /// Program and arguments that start the agent's ACP server on stdio.
    /// `MOE_ACP_<CODE>` (e.g. `MOE_ACP_CLAUDE="my-acp --flag"`) overrides it.
    pub fn command(self) -> (String, Vec<String>) {
        if let Ok(custom) = std::env::var(format!("MOE_ACP_{}", self.code().to_uppercase())) {
            let mut parts = custom.split_whitespace().map(str::to_string);
            if let Some(bin) = parts.next() {
                return (bin, parts.collect());
            }
        }
        // Moe's own adapters (crate moe-adapters), run as `moe acp <agent>`.
        let exe = std::env::current_exe().map_or_else(|_| "moe".into(), |p| p.display().to_string());
        (exe, vec!["acp".into(), self.code().into()])
    }
}

/// What the agent sends without being asked.
#[derive(Debug)]
pub enum Event {
    /// `session/update` params: `{sessionId, update: {sessionUpdate, ...}}`.
    Update(Value),
    /// `session/request_permission`; answer with [`Client::respond`] using `id`.
    Permission { id: Value, params: Value },
    /// The process ended; the text is the tail of its stderr.
    Exited(String),
    /// A response to a request id this client never sent (e.g. the `session/prompt`
    /// result of a turn that ended while Moe was away).
    Orphan(Value),
    /// Holder sequence of the last line handled: sent after the event(s) that line produced, so
    /// whoever applies events can persist the replay point only once they are really applied.
    Seq(u64),
}

type Reply = oneshot::Receiver<Result<Value>>;
type Pending = Mutex<HashMap<u64, oneshot::Sender<Result<Value>>>>;

pub struct Client {
    /// Lines for the writer thread. Sending never blocks, so a peer that stops reading cannot
    /// stall the caller (or cancel/respond/steer, which share this path). Dropping the client closes
    /// the channel; the thread still writes what was queued before it exits.
    outbox: std::sync::mpsc::Sender<String>,
    /// Set by the writer thread after a failed write: later requests fail at once.
    broken: std::sync::atomic::AtomicBool,
    /// The agent process when this client owns it; None when attached to a holder.
    child: Mutex<Option<Child>>,
    sock: Option<UnixStream>,
    next: AtomicU64,
    seq: AtomicU64,
    /// Events this client put on its channel (card #650): the Host compares it with the events it took, so a turn's end waits for
    /// the last chunks the reader dispatched before the reply.
    emitted: AtomicU64,
    pending: Pending,
    /// Set once the agent is gone: later requests fail at once instead of waiting for a reply that cannot come.
    closed: AtomicBool,
}

/// First request id of a client attached to a holder: microseconds since the epoch
/// (stays below 2^53, so JS agents keep it exact), so ids never repeat across restarts of Moe.
fn id_base() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_micros() as u64)
}

/// Collects the tail (last ~4 KB) of a pipe on its own thread.
pub(crate) fn tail_collector(mut stderr: impl Read + Send + 'static) -> Arc<Mutex<String>> {
    let tail = Arc::new(Mutex::new(String::new()));
    let tail_w = tail.clone();
    std::thread::Builder::new().name("moe-acp-stderr-tail".into()).spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut t = tail_w.lock().unwrap();
            t.push_str(&String::from_utf8_lossy(&buf[..n]));
            let len = t.len();
            if len > 4000 {
                let cut = t.char_indices().map(|(i, _)| i).find(|&i| i >= len - 4000).unwrap_or(0);
                t.drain(..cut);
            }
        }
    }).expect("thread spawn");
    tail
}

/// Starts the agent process with piped stdio and the usual PATH.
/// `own_group`: the agent leads its own process group, so its descendants can be killed with it.
pub(crate) fn start_child(bin: &str, args: &[String], cwd: &Path, own_group: bool) -> Result<Child> {
    start_child_with_env(bin, args, cwd, own_group, &[])
}

pub(crate) fn start_child_with_env(bin: &str, args: &[String], cwd: &Path, own_group: bool, extra_env: &[(String, String)]) -> Result<Child> {
    let metadata = std::fs::metadata(cwd).map_err(|source| AcpError::WorkingDirectory { cwd: cwd.to_path_buf(), source })?;
    if !metadata.is_dir() {
        return Err(AcpError::WorkingDirectory { cwd: cwd.to_path_buf(), source: std::io::Error::new(std::io::ErrorKind::NotADirectory, "not a directory") });
    }
    let exe = which(bin).ok_or_else(|| AcpError::NotFound(bin.to_string()))?;
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(cwd)
        .env("PATH", search_path())
        .envs(extra_env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    platform::configure_child(&mut cmd, own_group);
    let child = cmd
        .spawn()
        .map_err(|source| AcpError::Spawn { bin: bin.to_string(), source })?;
    tracing::info!(bin = %bin, ?args, cwd = %cwd.display(), "agent process started");
    Ok(child)
}

/// Reserved `from_seq`: no replay.
const NO_REPLAY: u64 = u64::MAX;

impl Client {
    /// Starts the agent in `cwd` with extra environment variables (e.g. profile config dirs); updates
    /// and permission requests go to `events`.
    pub fn spawn_with_env(kind: AgentKind, cwd: &Path, events: mpsc::UnboundedSender<Event>, extra_env: &[(String, String)]) -> Result<Arc<Self>> {
        let (bin, args) = kind.command();
        // Moe's own adapters run from this binary; without the check a broken one shows as a bare OS error.
        if std::env::current_exe().is_ok_and(|exe| exe == Path::new(&bin)) {
            app_exe::current()?;
        }
        tracing::info!(agent = kind.code(), "spawning agent");
        Self::spawn_command_with_env(&bin, &args, cwd, events, extra_env)
    }

    fn new(writer: Box<dyn Write + Send>, child: Option<Child>, sock: Option<UnixStream>, first_id: u64, seq: u64) -> Arc<Self> {
        let (outbox, queue) = std::sync::mpsc::channel();
        let client = Arc::new(Client { outbox, broken: std::sync::atomic::AtomicBool::new(false), child: Mutex::new(child), sock, next: AtomicU64::new(first_id), seq: AtomicU64::new(seq), emitted: AtomicU64::new(0), pending: Mutex::new(HashMap::new()), closed: AtomicBool::new(false) });
        let weak = Arc::downgrade(&client);
        let sock = client.sock.as_ref().and_then(|s| s.try_clone().ok());
        std::thread::Builder::new().name("moe-acp-write".into()).spawn(move || {
            write_loop(&weak, writer, &queue);
            if let Some(s) = sock {
                let _ = s.shutdown(std::net::Shutdown::Write);
            }
        }).expect("thread spawn");
        client
    }

    /// Starts any ACP agent program with extra environment variables.
    pub fn spawn_command_with_env(bin: &str, args: &[String], cwd: &Path, events: mpsc::UnboundedSender<Event>, extra_env: &[(String, String)]) -> Result<Arc<Self>> {
        let mut child = start_child_with_env(bin, args, cwd, false, extra_env)?;
        let stdin = child.stdin.take().ok_or(AcpError::Pipe("stdin"))?;
        let stdout = child.stdout.take().ok_or(AcpError::Pipe("stdout"))?;
        let stderr = child.stderr.take().ok_or(AcpError::Pipe("stderr"))?;
        let client = Self::new(Box::new(stdin), Some(child), None, 1, 0);
        let tail = tail_collector(stderr);
        let weak = Arc::downgrade(&client);
        std::thread::Builder::new().name("moe-acp-pump".into()).spawn(move || {
            pump(&weak, &events, BufReader::new(stdout), false);
            let tail = tail.lock().unwrap().trim().to_string();
            finish(&weak, &events, tail);
        }).expect("thread spawn");
        Ok(client)
    }

    /// Connects to a holder (see [`hold`]) and gets every agent line after `from_seq`
    /// replayed, then the live ones. Pass the last [`Client::seq`] you persisted (0 for all).
    ///
    /// `u64::MAX` is refused: it is the "skip the replay" marker only [`Client::attach_no_replay`]
    /// (used to stop a holder) may send, so a stray sequence can never attach a live session blind (card #318).
    pub fn attach(sock: &Path, from_seq: u64) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Event>)> {
        if from_seq == NO_REPLAY {
            tracing::warn!(sock = %sock.display(), "refusing attach with the no-replay sequence");
            return Err(AcpError::Hold("attach from_seq u64::MAX is reserved".into()));
        }
        Self::attach_from(sock, from_seq)
    }

    /// Attach that replays nothing; only for sending a terminate to a holder.
    pub(crate) fn attach_no_replay(sock: &Path) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Event>)> {
        Self::attach_from(sock, NO_REPLAY)
    }

    fn attach_from(sock: &Path, from_seq: u64) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Event>)> {
        let stream = UnixStream::connect(sock)?;
        let mut writer = stream.try_clone()?;
        writeln!(writer, "{}", json!({"moe_hold": "attach", "from": from_seq}))?;
        let client = Self::new(Box::new(writer), None, Some(stream.try_clone()?), id_base(), from_seq);
        let (tx, rx) = mpsc::unbounded();
        let weak = Arc::downgrade(&client);
        tracing::info!(sock = %sock.display(), from_seq, "attached to holder");
        std::thread::Builder::new().name("moe-acp-attach-pump".into()).spawn(move || {
            let tail = pump(&weak, &tx, BufReader::new(stream), true).unwrap_or_default();
            finish(&weak, &tx, tail);
        }).expect("thread spawn");
        Ok((client, rx))
    }

    /// Sequence of the last agent line delivered as an [`Event`]; persist it and pass it to [`Client::attach`].
    pub fn seq(&self) -> u64 {
        self.seq.load(Ordering::Relaxed)
    }

    /// Ends the agent process (dropping an attached client leaves it running).
    pub fn terminate(&self) {
        if self.sock.is_some() {
            self.send(&json!({"moe_hold": "kill"}));
        } else if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }

    fn dead_reply() -> Reply {
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(Err(AcpError::Exited));
        rx
    }

    /// Queues a line for the writer thread; returns at once. Write failures fail the pending requests.
    fn send(&self, v: &Value) {
        let _ = self.outbox.send(v.to_string());
    }

    /// Sends a request; the receiver resolves with `result` or the error message.
    pub fn request(&self, method: &str, params: Value) -> Reply {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        if self.closed.load(Ordering::SeqCst) {
            return Self::dead_reply();
        }
        let (tx, rx) = oneshot::channel();
        if self.broken.load(Ordering::Relaxed) {
            let _ = tx.send(Err(AcpError::Socket(std::io::ErrorKind::BrokenPipe.into())));
            return rx;
        }
        self.pending.lock().unwrap().insert(id, tx);
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        // finish() or the writer thread may have drained `pending` between the checks and the insert
        // (both set their flag before draining, so the flag is visible here).
        let err = if self.closed.load(Ordering::SeqCst) {
            Some(AcpError::Exited)
        } else if self.broken.load(Ordering::Relaxed) {
            Some(AcpError::Socket(std::io::ErrorKind::BrokenPipe.into()))
        } else {
            None
        };
        if let Some(err) = err
            && let Some(tx) = self.pending.lock().unwrap().remove(&id) {
                let _ = tx.send(Err(err));
            }
        rx
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Answers a request the agent made (permission prompts).
    pub fn respond(&self, id: Value, result: Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    /// `initialize` then `session/new` (or `session/load` to resume an agent that
    /// supports it); returns the agent's session id and the result (models, modes).
    /// `meta` goes in `_meta.moe` (model, effort, resume token).
    pub async fn open_session(&self, cwd: &Path, mcp_servers: Vec<Value>, meta: Value) -> Result<(String, Value)> {
        let caps = json!({"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false});
        let init = flat(self.request("initialize", json!({"protocolVersion": 1, "clientCapabilities": caps, "clientInfo": {"name": "moe", "title": "Moe", "version": moe_db::version::short()}})).await)?;
        let can_load = init["agentCapabilities"]["loadSession"] == true;
        if let (true, Some(id)) = (can_load, meta["resume"].as_str()) {
            tracing::info!(session = id, "session/load");
            let r = flat(self.request("session/load", json!({"sessionId": id, "cwd": cwd, "mcpServers": mcp_servers})).await)?;
            return Ok((id.to_string(), r));
        }
        let s = flat(self.request("session/new", json!({"cwd": cwd, "mcpServers": mcp_servers, "_meta": {"moe": meta}})).await)?;
        let id = s["sessionId"].as_str().map(str::to_string).ok_or(AcpError::Protocol("session/new returned no sessionId"))?;
        Ok((id, s))
    }

    /// `open_session` that gives up after `limit`: an agent that never answers `initialize`
    /// (e.g. waiting on auth) would otherwise leave the session connecting forever.
    pub async fn open_session_within(&self, limit: Duration, cwd: &Path, mcp_servers: Vec<Value>, meta: Value) -> Result<(String, Value)> {
        let (stop, alarm) = std::sync::mpsc::channel::<()>();
        let (fire, fired) = oneshot::channel::<()>();
        // The timer thread ends as soon as `stop` drops (the open finished first).
        std::thread::Builder::new().name("moe-acp-open-timer".into()).spawn(move || {
            if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = alarm.recv_timeout(limit) {
                let _ = fire.send(());
            }
        }).expect("thread spawn");
        let open = std::pin::pin!(self.open_session(cwd, mcp_servers, meta));
        let out = match futures::future::select(open, fired).await {
            futures::future::Either::Left((r, _)) => r,
            futures::future::Either::Right(_) => {
                tracing::warn!(secs = limit.as_secs(), "agent did not answer while opening the session");
                self.terminate();
                Err(AcpError::Timeout(limit.as_secs()))
            }
        };
        drop(stop);
        out
    }

    /// Plain ACP agents do not read Moe's model metadata. Ask for the model before prompting.
    pub async fn set_model_config(&self, session_id: &str, model: &str) -> Result<()> {
        let failure = |reason| AcpError::ModelChoice { model: model.to_owned(), reason };
        let result = flat(self.request("session/set_config_option", json!({"sessionId": session_id, "configId": "model", "value": model})).await)
            .map_err(|e| failure(e.to_string()))?;
        if model_config_matches(&result, model) {
            Ok(())
        } else {
            Err(failure("the agent did not confirm the requested model".into()))
        }
    }

    /// `session/prompt`; resolves when the turn ends with `{stopReason, usage?}`.
    pub fn prompt(&self, session_id: &str, blocks: Vec<Value>, meta: Value) -> Reply {
        self.request("session/prompt", json!({"sessionId": session_id, "prompt": blocks, "_meta": {"moe": meta}}))
    }

    /// Moe's `_moe/steer`: `blocks` join the running turn. Errors when there is
    /// no turn to join or the agent can't steer (agy, which speaks plain ACP).
    pub fn steer(&self, session_id: &str, blocks: &[Value], message: u64, now: bool) -> Reply {
        self.request("_moe/steer", json!({"sessionId": session_id, "prompt": blocks, "messageId": message, "now": now}))
    }

    pub fn change_steer(&self, session_id: &str, message: u64, now: bool) -> Reply {
        self.request("_moe/change_steer", json!({"sessionId": session_id, "messageId": message, "now": now}))
    }

    /// Moe's `_moe/contract`: what the agent may change, from its next step on (null: as the person's own).
    pub fn contract(&self, session_id: &str, contract: &Value) -> Reply {
        self.request("_moe/contract", json!({"sessionId": session_id, "contract": contract}))
    }

    /// How many events this client has put on its channel so far.
    pub fn events_emitted(&self) -> u64 {
        self.emitted.load(Ordering::SeqCst)
    }

    pub fn cancel(&self, session_id: &str) {
        self.notify("session/cancel", json!({"sessionId": session_id}));
    }
}

/// Writes queued lines in order. After a failed write the client is marked broken and every
/// pending request fails with the I/O error; the rest of the queue is discarded.
fn write_loop(weak: &Weak<Client>, mut writer: Box<dyn Write + Send>, queue: &std::sync::mpsc::Receiver<String>) {
    while let Ok(line) = queue.recv() {
        let r = writeln!(writer, "{line}").and_then(|()| writer.flush());
        let Err(e) = r else { continue };
        tracing::warn!(error = %e, "writing to the agent failed");
        if let Some(c) = weak.upgrade() {
            c.broken.store(true, Ordering::Relaxed);
            for (_, tx) in c.pending.lock().unwrap().drain() {
                let _ = tx.send(Err(AcpError::Socket(std::io::Error::new(e.kind(), e.to_string()))));
            }
        }
        return;
    }
}

/// Flattens a cancelled oneshot into the same error type.
pub fn flat(r: std::result::Result<Result<Value>, oneshot::Canceled>) -> Result<Value> {
    r.map_err(|_| AcpError::Exited)?
}

fn model_config_matches(result: &Value, requested: &str) -> bool {
    let Some(options) = result["configOptions"].as_array() else { return false };
    let current = |id| options.iter().find(|option| option["id"] == id).and_then(|option| option["currentValue"].as_str());
    let Some(model) = current("model") else { return false };
    // Antigravity's model list includes effort in the ID, but the reply reports it separately.
    model == requested || current("thought_level").is_some_and(|effort| requested.strip_prefix(model).and_then(|suffix| suffix.strip_prefix('-')) == Some(effort))
}

/// The lines of a program, to the end of what it writes. A byte that is no UTF-8 is shown as a mark in its line: `BufRead::lines` ends there, and
/// the program would be silent from then on.
pub fn lines(mut from: impl BufRead) -> impl Iterator<Item = String> {
    std::iter::from_fn(move || {
        let mut line = Vec::new();
        if from.read_until(b'\n', &mut line).ok()? == 0 {
            return None;
        }
        line.pop_if(|end| *end == b'\n');
        line.pop_if(|end| *end == b'\r');
        Some(String::from_utf8(line).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
    })
}

/// Reads agent lines until the stream ends, dispatching each. `framed` lines come from a
/// holder (`{"seq", "line"}` or `{"exit"}`); returns the exit notice text if one arrived.
fn pump(weak: &Weak<Client>, events: &mpsc::UnboundedSender<Event>, reader: impl BufRead, framed: bool) -> Option<String> {
    for line in lines(reader) {
        let (seq, raw) = if framed {
            let Ok(env) = serde_json::from_str::<Value>(&line) else { continue };
            if let Some(t) = env["exit"].as_str() {
                return Some(t.to_string());
            }
            (env["seq"].as_u64(), env["line"].as_str().unwrap_or_default().to_string())
        } else {
            (None, line)
        };
        let Some(client) = weak.upgrade() else { break };
        let open = if let Ok(msg) = serde_json::from_str::<Value>(raw.trim()) { dispatch(weak, events, msg) } else {
            tracing::debug!(line = %raw, "non-JSON line from agent");
            true
        };
        match seq {
            Some(s) => {
                client.seq.store(s, Ordering::Relaxed);
                emit(&client, events, Event::Seq(s));
            }
            None => {
                client.seq.fetch_add(1, Ordering::Relaxed);
            }
        }
        if !open {
            break;
        }
    }
    None
}

/// The agent is gone: fail what is pending and tell the app.
fn finish(weak: &Weak<Client>, events: &mpsc::UnboundedSender<Event>, tail: String) {
    if let Some(c) = weak.upgrade() {
        c.closed.store(true, Ordering::SeqCst);
        for (_, tx) in c.pending.lock().unwrap().drain() {
            let _ = tx.send(Err(AcpError::Exited));
        }
    }
    tracing::info!(stderr_tail = %tail.lines().last().unwrap_or_default(), "agent exited");
    match weak.upgrade() {
        Some(c) => {
            emit(&c, events, Event::Exited(tail));
        }
        None => {
            let _ = events.unbounded_send(Event::Exited(tail));
        }
    }
}

/// Puts `ev` on the channel and counts it (card #650). False when nobody listens anymore.
fn emit(client: &Client, events: &mpsc::UnboundedSender<Event>, ev: Event) -> bool {
    let sent = events.unbounded_send(ev).is_ok();
    if sent {
        client.emitted.fetch_add(1, Ordering::SeqCst);
    }
    sent
}

/// Routes one message from the agent. Returns false when nobody listens anymore.
fn dispatch(weak: &Weak<Client>, events: &mpsc::UnboundedSender<Event>, msg: Value) -> bool {
    let Some(client) = weak.upgrade() else { return false };
    let method = msg.get("method").and_then(Value::as_str);
    match (method, msg.get("id")) {
        (Some("session/update"), None) => emit(&client, events, Event::Update(msg["params"].clone())),
        (Some("session/request_permission"), Some(id)) => emit(&client, events, Event::Permission { id: id.clone(), params: msg["params"].clone() }),
        // We advertise no fs/terminal capabilities, so anything else is unexpected.
        (Some(m), Some(id)) => {
            tracing::warn!(method = m, "agent made a request moe does not handle");
            client.send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("moe does not handle {m}")}}));
            true
        }
        (Some(_), None) => true,
        (None, Some(id)) => {
            let Some(tx) = id.as_u64().and_then(|id| client.pending.lock().unwrap().remove(&id)) else {
                return emit(&client, events, Event::Orphan(msg));
            };
            let r = match msg.get("error") {
                Some(e) => Err(AcpError::Rpc { code: e["code"].as_i64().unwrap_or(0), message: error_text(e) }),
                None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
            };
            let _ = tx.send(r);
            true
        }
        (None, None) => true,
    }
}

fn error_text(e: &Value) -> String {
    let msg = e["message"].as_str().unwrap_or("error");
    match e.get("data") {
        Some(Value::String(d)) => format!("{msg}: {d}"),
        Some(d) if !d.is_null() => format!("{msg}: {d}"),
        _ => msg.to_string(),
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
        // Only the read side: the writer thread still owes the peer what was queued (e.g. a kill),
        // and closes the write side itself once the queue is empty.
        if let Some(s) = &self.sock {
            let _ = s.shutdown(std::net::Shutdown::Read);
        }
    }
}

/// Permission answer for the option the user picked.
pub fn permission_selected(option_id: &str) -> Value {
    json!({"outcome": {"outcome": "selected", "optionId": option_id}})
}

/// Answer to an `AskUserQuestion` prompt: allowed, with `{question: label}` answers.
pub fn permission_answered(answers: &Value) -> Value {
    json!({"outcome": {"outcome": "selected", "optionId": "allow"}, "_meta": {"moe": {"answers": answers}}})
}

#[cfg(test)]
mod tests {
    #[test]
    fn attach_refuses_the_no_replay_sequence() {
        assert!(crate::Client::attach(std::path::Path::new("/nonexistent.sock"), u64::MAX).is_err());
    }


    #[test]
    fn search_path_includes_the_login_shell_path() {
        let all: Vec<PathBuf> = std::env::split_paths(&search_path()).collect();
        assert!(std::env::split_paths(platform::login_path()).filter(|d| d.is_absolute()).all(|d| all.contains(&d)));
    }
    use super::*;

    #[test]
    fn a_byte_that_is_no_text_does_not_end_the_lines() {
        let said: Vec<String> = lines(&b"um\r\nd\xffis\n\ntr\xc3\xaas"[..]).collect();
        assert_eq!(said, ["um", "d\u{fffd}is", "", "três"]);
    }

    #[test]
    fn a_missing_cwd_is_reported_as_the_directory_instead_of_the_executable() {
        let dir = moe_tmp::TempPath::new("moe-missing-cwd", "").join("missing");
        assert!(matches!(start_child("not-a-real-command", &[], &dir, false), Err(AcpError::WorkingDirectory { .. })));
    }

    #[test]
    fn agents_have_commands_and_codes_round_trip() {
        for a in AgentKind::ALL {
            assert_ne!(a.command().0, "");
            assert_eq!(AgentKind::from_code(a.code()), Some(a));
        }
    }

    use futures::StreamExt;

    fn fake(bin: &str, args: &[&str]) -> (Arc<Client>, mpsc::UnboundedReceiver<Event>) {
        let (tx, rx) = mpsc::unbounded();
        let args: Vec<String> = args.iter().map(ToString::to_string).collect();
        (Client::spawn_command_with_env(bin, &args, &std::env::temp_dir(), tx, &[]).unwrap(), rx)
    }

    #[test]
    fn a_request_after_the_agent_ended_resolves_with_exited() {
        let (c, mut events) = fake("true", &[]);
        futures::executor::block_on(async { while !matches!(events.next().await, Some(Event::Exited(_)) | None) {} });
        let r = futures::executor::block_on(c.request("initialize", json!({})));
        assert!(matches!(flat(r), Err(AcpError::Exited)));
    }

    #[test]
    fn a_failed_write_fails_the_request() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> { Err(std::io::ErrorKind::BrokenPipe.into()) }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        let c = Client::new(Box::new(Broken), None, None, 1, 0);
        let r = futures::executor::block_on(c.request("x", json!({})));
        assert!(matches!(flat(r), Err(AcpError::Socket(_) | AcpError::Exited)));
        assert!(c.pending.lock().unwrap().is_empty());
    }

    #[test]
    fn a_request_after_the_writer_broke_fails_instead_of_hanging() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> { Err(std::io::ErrorKind::BrokenPipe.into()) }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        let c = Client::new(Box::new(Broken), None, None, 1, 0);
        let _ = futures::executor::block_on(c.request("first", json!({})));
        while !c.broken.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let r = futures::executor::block_on(c.request("second", json!({})));
        assert!(matches!(flat(r), Err(AcpError::Socket(_))));
        assert!(c.pending.lock().unwrap().is_empty());
    }

    #[test]
    fn open_session_times_out_against_an_agent_that_never_answers() {
        let (c, _events) = fake("sleep", &["30"]);
        let r = futures::executor::block_on(c.open_session_within(Duration::from_millis(200), &std::env::temp_dir(), vec![], json!({})));
        assert!(matches!(r, Err(AcpError::Timeout(_))), "{r:?}");
    }

    #[test]
    fn id_base_is_time_based_and_js_safe() {
        let (a, b) = (id_base(), id_base());
        assert!(a > 1_000_000_000_000_000 && a < (1 << 53) && b >= a);
    }

    #[test]
    fn unknown_response_ids_become_orphans() {
        let c = Client::new(Box::new(std::io::sink()), None, None, 5, 0);
        let (tx, mut rx) = mpsc::unbounded();
        let mut mine = c.request("ping", json!({}));
        let weak = Arc::downgrade(&c);
        assert!(dispatch(&weak, &tx, json!({"id": 5, "result": {"ok": 1}})));
        assert_eq!(futures::executor::block_on(&mut mine).unwrap().unwrap()["ok"], 1);
        assert!(rx.try_recv().is_err(), "a known id is not an orphan");
        assert!(dispatch(&weak, &tx, json!({"id": 99, "result": {"stopReason": "end_turn"}})));
        assert!(matches!(rx.try_recv(), Ok(Event::Orphan(v)) if v["id"] == 99));
    }

    /// The replay point follows its event: a holder line produces the event, then `Seq`.
    #[test]
    fn framed_lines_report_their_seq_after_the_event() {
        let c = Client::new(Box::new(std::io::sink()), None, None, 1, 0);
        let (tx, mut rx) = mpsc::unbounded();
        let frame = json!({"seq": 7, "line": json!({"jsonrpc": "2.0", "method": "session/update", "params": {"n": 1}}).to_string()});
        pump(&Arc::downgrade(&c), &tx, std::io::Cursor::new(format!("{frame}\n")), true);
        assert!(matches!(rx.try_recv(), Ok(Event::Update(v)) if v["n"] == 1));
        assert!(matches!(rx.try_recv(), Ok(Event::Seq(7))));
    }

    /// A connected pair of byte streams: a Unix socket pair, and on Windows (no std Unix sockets) a loopback TCP pair.
    #[cfg(unix)]
    fn stream_pair() -> (std::os::unix::net::UnixStream, std::os::unix::net::UnixStream) {
        std::os::unix::net::UnixStream::pair().unwrap()
    }

    #[cfg(not(unix))]
    fn stream_pair() -> (std::net::TcpStream, std::net::TcpStream) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let a = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
        (a, l.accept().unwrap().0)
    }

    #[test]
    fn send_returns_at_once_when_the_peer_does_not_read() {
        let (a, _b) = stream_pair();
        let c = Client::new(Box::new(a), None, None, 1, 0);
        let big = "x".repeat(1 << 20);
        let start = std::time::Instant::now();
        for _ in 0..64 {
            c.notify("m", json!({"big": big}));
            c.cancel("s");
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(2), "send blocked on a peer that is not reading");
    }

    #[test]
    fn queued_writes_keep_their_order() {
        use std::io::BufRead;
        let (a, b) = stream_pair();
        let c = Client::new(Box::new(a), None, None, 1, 0);
        for n in 0..200 {
            c.notify("m", json!({"n": n}));
        }
        let mut lines = std::io::BufReader::new(b).lines();
        for n in 0..200 {
            let v: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
            assert_eq!(v["params"]["n"], n);
        }
    }

    #[test]
    fn queued_writes_are_flushed_when_the_client_is_dropped() {
        use std::io::BufRead;
        let (a, b) = stream_pair();
        let c = Client::new(Box::new(a), None, None, 1, 0);
        c.notify("last", json!({}));
        drop(c);
        let line = std::io::BufReader::new(b).lines().next().unwrap().unwrap();
        assert!(line.contains("last"));
    }

    #[test]
    fn a_dead_peer_fails_the_pending_request() {
        let (a, b) = stream_pair();
        drop(b);
        let c = Client::new(Box::new(a), None, None, 1, 0);
        let rx = c.request("ping", json!({}));
        let r = futures::executor::block_on(rx).unwrap();
        assert!(matches!(r, Err(AcpError::Socket(_))), "{r:?}");
        let again = futures::executor::block_on(c.request("ping", json!({}))).unwrap();
        assert!(matches!(again, Err(AcpError::Socket(_))));
    }

    #[test]
    fn errors_keep_their_data() {
        assert_eq!(error_text(&json!({"code": -32000, "message": "Authentication required"})), "Authentication required");
        assert_eq!(error_text(&json!({"message": "bad", "data": "why"})), "bad: why");
    }

    #[test]
    fn antigravity_model_choice_requires_confirmation_of_model_and_effort() {
        let client = Client::new(Box::new(std::io::sink()), None, None, 1, 0);
        let (tx, _) = mpsc::unbounded();
        futures::executor::block_on(async {
            let confirmed = json!({"configOptions": [
                {"id": "model", "currentValue": "claude-sonnet-5-5"},
                {"id": "thought_level", "currentValue": "medium"}
            ]});
            for (id, requested) in [
                (1, "claude-sonnet-5-5-medium"),
                (2, "claude-sonnet-5-5-high"),
                (3, "gemini-4-neon-medium"),
            ] {
                let mut choice = std::pin::pin!(client.set_model_config("session", requested));
                assert!(futures::poll!(&mut choice).is_pending());
                assert!(dispatch(&Arc::downgrade(&client), &tx, json!({"id": id, "result": confirmed})));
                let result = choice.await;
                if id == 1 {
                    assert!(result.is_ok());
                } else {
                    assert!(matches!(result, Err(AcpError::ModelChoice { model, .. }) if model == requested));
                }
            }
        });
    }

    /// A fake agent: answers initialize, session/new and one prompt,
    /// streaming an update in between.
    #[test]
    fn talks_to_a_stdio_agent() {
        let (tx, mut rx) = mpsc::unbounded();
        let dir = moe_tmp::TempPath::new("moe-acp", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        let c = {
            let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read l; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
read l; echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hi"}}}}'
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'"#;
            let file = dir.join("agent.sh");
            std::fs::write(&file, script).unwrap();
            Client::spawn_command_with_env("/bin/sh", &[file.display().to_string()], &dir, tx, &[]).unwrap()
        };
        #[cfg(windows)]
        let c = {
            let script = r#"$null = [Console]::In.ReadLine()
[Console]::Out.WriteLine('{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}')
$null = [Console]::In.ReadLine()
[Console]::Out.WriteLine('{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}')
$null = [Console]::In.ReadLine()
[Console]::Out.WriteLine('{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hi"}}}}')
[Console]::Out.WriteLine('{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}')"#;
            let file = dir.join("agent.ps1");
            std::fs::write(&file, script).unwrap();
            Client::spawn_command_with_env("powershell.exe", &["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), file.display().to_string()], &dir, tx, &[]).unwrap()
        };
        let (sid, _) = futures::executor::block_on(c.open_session(&dir, vec![], json!({}))).unwrap();
        assert_eq!(sid, "s1");
        let done = futures::executor::block_on(c.prompt(&sid, vec![json!({"type": "text", "text": "hello"})], json!({}))).unwrap().unwrap();
        assert_eq!(done["stopReason"], "end_turn");
        let first = futures::executor::block_on(futures::StreamExt::next(&mut rx)).unwrap();
        assert!(matches!(first, Event::Update(v) if v["update"]["content"]["text"] == "hi"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn which_resolves_windows_pathext_executables() {
        let dir = moe_tmp::TempPath::new("moe-acp-which", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cmd_file = dir.join("fake-cli.cmd");
        std::fs::write(&cmd_file, "@echo off\r\n").unwrap();
        let found = which(dir.join("fake-cli").to_str().unwrap());
        assert_eq!(found, Some(cmd_file));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
