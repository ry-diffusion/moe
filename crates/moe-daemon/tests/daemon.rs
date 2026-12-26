//! Card #487 (ADR 0062): the daemon is a real process over a temporary HOME. A test never opens the user's `moe.db`: the child gets a
//! temporary HOME, a temporary `MOE_SOCK`, and `--expect-data-dir-under` so it refuses anything outside; the seeded database is written
//! under that HOME by this test, which first asserts the path is not the real data directory.
// The daemon process is reached over a Unix socket here: unix only.
#![cfg(unix)]

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Names a daemon built apart from the tests (its absolute path, or one relative to this crate).
const REAL: &str = "MOE_TEST_DAEMON_BIN";

fn bin() -> std::ffi::OsString {
    std::env::var_os(REAL).unwrap_or_else(|| env!("CARGO_BIN_EXE_moe-daemon").into())
}

/// A test build of the daemon has `moe-host/test-support` in it (from the shell's dev-dependency, and from this crate's own), and the daemon
/// then refuses to run: its store would be in memory. These tests need the real binary, so without [`REAL`] they say so and stop. For real:
/// build the `moe-daemon` package with `--target-dir target/real`, then run them with `MOE_TEST_DAEMON_BIN=../../target/real/debug/moe-daemon`.
fn real_binary() -> bool {
    if std::env::var_os(REAL).is_none() && moe_host::IN_MEMORY_STORE {
        eprintln!("SKIPPED: moe-daemon is built with moe-host/test-support in this run; set {REAL} to a real build for the process tests");
        return false;
    }
    true
}

/// A temporary HOME. The name is short on purpose: a unix socket path may not pass ~100 bytes and the holders' sockets live under it.
struct Home {
    root: moe_tmp::TempPath,
}

impl Home {
    /// `tag` keeps the tests of one binary (run in parallel, one pid) out of each other's directory.
    fn new(tag: &str) -> Self {
        let root = moe_tmp::TempPath::new(&format!("m{tag}"), "");
        std::fs::create_dir_all(&root).unwrap();
        let home = Self { root };
        let real = moe_db::data_dir();
        assert!(!home.data_dir().starts_with(&real) && home.data_dir().starts_with(std::env::temp_dir()), "the test data dir must be a temporary one: {}", home.data_dir().display());
        home
    }

    /// Where the daemon puts its data for this HOME (the XDG variables are removed from the child, so Linux uses `~/.local/share`).
    fn data_dir(&self) -> PathBuf {
        if cfg!(target_os = "macos") { self.root.join("Library/Application Support/Moe") } else { self.root.join(".local/share/moe") }
    }

    fn sock(&self) -> PathBuf {
        self.root.join("mcp.sock")
    }

    fn command(&self) -> Command {
        let mut c = Command::new(bin());
        c.args(["run", "--expect-data-dir-under"]).arg(&*self.root).env("HOME", &*self.root).env("MOE_SOCK", self.sock());
        for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "RUST_LOG"] {
            c.env_remove(var);
        }
        c.env("RUST_LOG", "info").stdin(Stdio::null());
        c
    }

    fn db_path(&self) -> PathBuf {
        self.data_dir().join("moe.db")
    }

    /// A database with one chat session that has a token, so it is a caller the sessions MCP trusts.
    fn seed_chat(&self, key: &str, token: &str) {
        let db = moe_db::Db::open(&self.db_path()).expect("seed db");
        let transcript = serde_json::to_string(&moe_core::Transcript::default()).unwrap();
        db.save_session(&moe_db::SessionRow { key: key.into(), agent: "claude".into(), cwd: self.root.display().to_string(), title: "seed".into(), role: "chat".into(), perm_mode: "default".into(), last_activity: moe_db::now(), transcript, ..Default::default() }).expect("seed session");
        db.ensure_session_token(key, token).expect("seed token");
    }
}

impl Home {
    /// A card leased to a worker session that is a child of the chat `parent`, with no holder alive: the shape of a worker the daemon finds on launch.
    fn seed_worker_card(&self, key: &str, parent: &str) -> i64 {
        let db = moe_db::Db::open(&self.db_path()).expect("seed db");
        let id = db.add_card(&moe_db::NewCard { project: self.root.display().to_string(), title: "seeded".into(), ..Default::default() }).expect("seed card");
        db.lease(id, key, None, None, Duration::from_secs(600)).expect("seed lease");
        let transcript = serde_json::to_string(&moe_core::Transcript::default()).unwrap();
        db.save_session(&moe_db::SessionRow { key: key.into(), agent: "claude".into(), cwd: self.root.display().to_string(), title: "worker".into(), role: "worker".into(), parent: Some(parent.into()), card_id: Some(id), perm_mode: "default".into(), last_activity: moe_db::now(), transcript, ..Default::default() }).expect("seed worker");
        id
    }
}

/// A running daemon: its stdout lines arrive on a channel.
struct Daemon {
    child: Child,
    lines: Receiver<Value>,
    stderr: PathBuf,
}

impl Daemon {
    fn start(home: &Home, tag: &str) -> Self {
        Self::start_with(home, tag, &[])
    }

    fn start_with(home: &Home, tag: &str, extra: &[&str]) -> Self {
        let stderr = home.root.join(format!("{tag}.stderr"));
        let mut cmd = home.command();
        cmd.args(extra);
        cmd.stdout(Stdio::piped()).stderr(Stdio::from(std::fs::File::create(&stderr).unwrap()));
        let mut child = cmd.spawn().expect("start moe-daemon");
        let out = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        std::thread::Builder::new()
            .name("moe-test-daemon-stdout".into())
            .spawn(move || {
                for l in BufReader::new(out).lines().map_while(Result::ok) {
                    if let Ok(v) = serde_json::from_str::<Value>(&l) {
                        let _ = tx.send(v);
                    }
                }
            })
            .unwrap();
        Self { child, lines, stderr }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(&self.stderr).unwrap_or_default()
    }

    fn event(&mut self, name: &str, secs: u64) -> Value {
        let until = Instant::now() + Duration::from_secs(secs);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match self.lines.recv_timeout(left) {
                Ok(v) if v["event"] == name => return v,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        panic!("no `{name}` event from the daemon in {secs}s. log:\n{}", self.log());
    }

    fn wait_exit(&mut self, secs: u64) -> std::process::ExitStatus {
        let until = Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                return s;
            }
            if Instant::now() > until {
                let _ = self.child.kill();
                panic!("the daemon did not exit in {secs}s. log:\n{}", self.log());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn sigterm(&self) {
        assert!(Command::new("kill").args(["-TERM", &self.child.id().to_string()]).status().unwrap().success());
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn mcp(sock: &Path, request: &Value) -> Value {
    let mut c = UnixStream::connect(sock).expect("connect to the sessions socket");
    c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    writeln!(c, "{request}").unwrap();
    let mut line = String::new();
    BufReader::new(c).read_line(&mut line).expect("the daemon answers");
    serde_json::from_str(&line).unwrap_or_else(|e| panic!("reply {line:?}: {e}"))
}

/// The network sockets (TCP and UDP, any state) a process has open. A unix socket is not one.
fn network_sockets(pid: u32) -> Vec<String> {
    #[allow(clippy::single_match_else)]
    match Command::new("lsof").args(["-nP", "-a", "-p", &pid.to_string(), "-i"]).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).lines().skip(1).map(str::to_string).collect(),
        // No lsof (a minimal devbox): the process's socket inodes against the kernel's tables.
        Err(_) => {
            let inodes: Vec<String> = std::fs::read_dir(format!("/proc/{pid}/fd"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| std::fs::read_link(e.path()).ok())
                .filter_map(|l| l.to_string_lossy().strip_prefix("socket:[").and_then(|s| s.strip_suffix(']')).map(str::to_string))
                .collect();
            ["tcp", "tcp6", "udp", "udp6"]
                .iter()
                .flat_map(|t| std::fs::read_to_string(format!("/proc/net/{t}")).unwrap_or_default().lines().skip(1).map(str::to_string).collect::<Vec<_>>())
                .filter(|l| l.split_whitespace().nth(9).is_some_and(|inode| inodes.iter().any(|i| i == inode)))
                .collect()
        }
    }
}

/// A fake holder: a listener on the holder socket of `key` that counts what any client sends it (a kill is a message).
struct FakeHolder {
    received: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    sock: PathBuf,
}

impl FakeHolder {
    fn start(home: &Home, key: &str) -> Self {
        let sock = home.data_dir().join("run").join(format!("{key}.sock"));
        std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
        let listener = UnixListener::bind(&sock).expect("bind the fake holder (is the path short enough?)");
        let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = received.clone();
        std::thread::Builder::new()
            .name("moe-test-fake-holder".into())
            .spawn(move || {
                for conn in listener.incoming().map_while(Result::ok) {
                    let sink = sink.clone();
                    std::thread::Builder::new()
                        .name("moe-test-fake-holder-conn".into())
                        .spawn(move || {
                            let mut conn = conn;
                            let mut buf = [0u8; 256];
                            while let Ok(n) = conn.read(&mut buf) {
                                if n == 0 {
                                    break;
                                }
                                sink.lock().unwrap().extend_from_slice(&buf[..n]);
                            }
                        })
                        .unwrap();
                }
            })
            .unwrap();
        Self { received, sock }
    }

    fn answers(&self) -> bool {
        UnixStream::connect(&self.sock).is_ok()
    }
}

/// The acceptance test: a daemon on a temporary HOME creates a session over the MCP socket, binds no network listener, stops on SIGTERM,
/// saves inside the quit budget, leaves the holder running, and the state is in the database.
#[test]
fn the_daemon_creates_a_session_over_mcp_and_saves_it_on_sigterm() {
    if !real_binary() {
        return;
    }
    let home = Home::new("a");
    home.seed_chat("h", "seedtoken");
    let holder = FakeHolder::start(&home, "h");
    let mut d = Daemon::start(&home, "run");
    let ready = d.event("ready", 60);
    assert!(ready["data_dir"].as_str().unwrap().starts_with(home.root.to_str().unwrap()), "{ready}");
    assert_eq!(ready["remote_enabled"], false);

    // The sessions socket answers a trusted caller: it starts a session (no prompt, so no agent is launched), and lists it.
    let cwd = home.root.display().to_string();
    let started = mcp(&home.sock(), &json!({"tool": "start_session", "args": {"title": "made over mcp", "cwd": cwd}, "from": "h", "token": "seedtoken"}));
    let key = serde_json::from_str::<Value>(started["ok"].as_str().unwrap_or_else(|| panic!("start_session failed: {started}\n{}", d.log()))).unwrap()["session_id"].as_str().unwrap().to_string();
    let listed = mcp(&home.sock(), &json!({"tool": "list_sessions", "args": {"all": true}, "from": "h", "token": "seedtoken"}));
    assert!(listed["ok"].as_str().unwrap().contains(&key), "the new session is listed: {listed}");
    // The tools the desktop and the daemon share (card #541): an in-session tool edits the caller's transcript, and dismiss_task deletes a child.
    let plan = mcp(&home.sock(), &json!({"tool": "update_plan", "args": {"items": [{"content": "one", "status": "pending"}]}, "from": "h", "token": "seedtoken"}));
    assert_eq!(plan["ok"], "ok", "{plan}\n{}", d.log());
    let art = mcp(&home.sock(), &json!({"tool": "artifact", "args": {"title": "T", "content": "body"}, "from": "h", "token": "seedtoken"}));
    assert!(art["ok"].as_str().is_some_and(|t| t.contains("Artifact T v1")), "{art}");
    let outsider = mcp(&home.sock(), &json!({"tool": "update_plan", "args": {}}));
    assert!(outsider["err"].is_string(), "a caller with no proof is refused: {outsider}");
    let child = mcp(&home.sock(), &json!({"tool": "start_session", "args": {"title": "to dismiss", "cwd": cwd}, "from": "h", "token": "seedtoken"}));
    let child_key = serde_json::from_str::<Value>(child["ok"].as_str().unwrap()).unwrap()["session_id"].as_str().unwrap().to_string();
    let dismissed = mcp(&home.sock(), &json!({"tool": "dismiss_task", "args": {"session_id": child_key}, "from": "h", "token": "seedtoken"}));
    assert!(dismissed["ok"].as_str().is_some_and(|t| t.ends_with("dismissed")), "{dismissed}");
    let after = mcp(&home.sock(), &json!({"tool": "list_sessions", "args": {"all": true}, "from": "h", "token": "seedtoken"}));
    assert!(!after["ok"].as_str().unwrap().contains(&child_key), "the dismissed session is gone: {after}");
    // A caller with no proof is the untrusted role: it cannot start one. A tool the daemon does not serve says so.
    let refused = mcp(&home.sock(), &json!({"tool": "start_session", "args": {"title": "x", "prompt": "y"}}));
    assert!(refused["err"].as_str().unwrap().contains("cannot call start_session"), "{refused}");
    let missing = mcp(&home.sock(), &json!({"tool": "spawn_worker", "args": {}, "from": "h", "token": "seedtoken"}));
    assert!(missing["err"].as_str().unwrap().contains("not available in the daemon yet"), "{missing}");

    // Nothing listens on the network (ADR 0049 section 7.1: remote.enabled is false and has no override).
    assert_eq!(network_sockets(d.child.id()), Vec::<String>::new(), "the daemon must open no TCP/UDP socket");

    // SIGTERM: it saves like the app's quit and exits; the holder was not touched.
    let before = Instant::now();
    d.sigterm();
    let stopped = d.event("stopped", 30);
    let status = d.wait_exit(30);
    assert!(status.success(), "clean exit: {status:?}\n{}", d.log());
    let save_ms = stopped["save_ms"].as_u64().unwrap();
    assert!(save_ms < 500, "the save took {save_ms} ms; the app's quit target is 0.5 s (ADR 0055)");
    assert!(before.elapsed() < Duration::from_secs(10), "the whole stop takes seconds, not a hang");
    assert!(holder.answers(), "the holder is still alive after the daemon stopped (ADR 0003)");
    assert!(holder.received.lock().unwrap().is_empty(), "the daemon sent nothing to the holder, so it never asked it to stop");

    // The state is on disk, in the temporary database.
    let db = rusqlite::Connection::open(home.db_path()).unwrap();
    let parent: Option<String> = db.query_row("SELECT parent FROM sessions WHERE key = ?1 AND title = 'made over mcp'", [&key], |r| r.get(0)).expect("the session started over MCP was saved");
    assert_eq!(parent.as_deref(), Some("h"), "it is a child of the caller");
    assert!(!home.sock().exists(), "the socket is removed on a clean stop");
}

/// ADR 0062 item 2: one owner of the store. A second daemon on the same data directory refuses, and so does a daemon while the desktop holds it.
#[test]
fn only_one_process_owns_the_store() {
    if !real_binary() {
        return;
    }
    let home = Home::new("b");
    let mut first = Daemon::start(&home, "first");
    first.event("ready", 60);
    let mut second = Daemon::start(&home, "second");
    let status = second.wait_exit(30);
    assert!(!status.success());
    assert!(second.log().contains("held by the daemon"), "{}", second.log());
    first.sigterm();
    first.wait_exit(30);

    let desktop = moe_host::ownership::acquire(&home.data_dir(), moe_host::ownership::Owner::Desktop).expect("the data dir is free again");
    let mut third = Daemon::start(&home, "third");
    assert!(!third.wait_exit(30).success());
    assert!(third.log().contains("held by the desktop"), "{}", third.log());
    drop(desktop);
}

/// ADR 0062 item 3a: outside the expected directory nothing is opened, not even the data directory.
#[test]
fn a_data_dir_outside_the_expected_one_opens_nothing() {
    let home = Home::new("c");
    let elsewhere = moe_tmp::TempPath::new("m-else", "");
    let mut cmd = home.command();
    cmd.args(["--expect-data-dir-under"]).arg(&*elsewhere);
    // A later --expect-data-dir-under replaces the first.
    let out = cmd.output().expect("run");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("nothing was opened"), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!home.data_dir().exists(), "the data directory was not even created");
}

impl Home {
    /// A `moe-daemon` subcommand (`pair`, `devices`, `revoke`, ...) on this HOME.
    fn cli(&self, args: &[&str]) -> Command {
        let mut c = Command::new(bin());
        c.args(args).env("HOME", &*self.root).env("MOE_SOCK", self.sock());
        for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME"] {
            c.env_remove(var);
        }
        c.stdin(Stdio::null());
        c
    }

    /// Pairs a device straight into this HOME's store: its token.
    fn seed_device(&self, name: &str, scope: &str) -> String {
        let db = moe_db::Db::open(&self.db_path()).expect("seed db");
        let token = moe_daemon::secret::Token::generate().unwrap();
        let now = moe_db::now();
        db.add_device(&moe_db::DeviceRow { id: format!("d-{name}"), name: name.into(), token_hash: token.hash().as_hex().into(), scope: scope.into(), created_at: now, last_seen: now, last_addr: None }).unwrap();
        token.expose().to_string()
    }
}

fn upgrade(addr: &str, path: &str, token: Option<&str>) -> Result<tungstenite::WebSocket<std::net::TcpStream>, u16> {
    use tungstenite::client::IntoClientRequest as _;
    let tcp = std::net::TcpStream::connect(addr).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let mut req = format!("ws://{addr}{path}").into_client_request().unwrap();
    if let Some(t) = token {
        req.headers_mut().insert("Authorization", format!("Bearer {t}").parse().unwrap());
    }
    tungstenite::client(req, tcp).map(|(ws, _)| ws).map_err(|e| match e {
        tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r)) => r.status().as_u16(),
        other => panic!("{other:?}"),
    })
}

/// Cards #488 and #489: `--listen` is the only way to a listener. With no device paired the daemon refuses to open it and says why; with one it
/// binds 127.0.0.1 only, every request needs the device's token, and a `moe-daemon revoke` run from another process closes the open socket.
#[test]
fn listen_needs_a_paired_device_binds_loopback_only_and_a_revoke_from_the_shell_closes_the_socket() {
    use moe_proto::{ClientKind, Command as Cmd, CommandFrame, Envelope, ErrorCode, Event, Hello, HelloFrame, PROTOCOL, Reply, RequestId, WelcomeFrame};

    if !real_binary() {
        return;
    }
    // 1. No device: no listener, and the ready line says why. (The old `remote.enabled` setting opens nothing either.)
    let home = Home::new("n");
    {
        let db = moe_db::Db::open(&home.db_path()).expect("seed db");
        db.set_setting("remote.enabled", "true").unwrap();
    }
    {
        let mut d = Daemon::start(&home, "off");
        let ready = d.event("ready", 60);
        assert_eq!(ready["remote_enabled"], false, "{ready}");
        d.sigterm();
        d.event("stopped", 30);
        d.wait_exit(30);
    }
    {
        let mut d = Daemon::start_with(&home, "refused", &["--listen"]);
        let ready = d.event("ready", 60);
        assert_eq!(ready["remote_enabled"], false, "{ready}");
        assert!(ready["remote_refused"].as_str().is_some_and(|r| r.contains("no device is paired")), "{ready}");
        assert_eq!(network_sockets(d.child.id()), Vec::<String>::new(), "no device, no socket");
        d.sigterm();
        d.event("stopped", 30);
        d.wait_exit(30);
    }

    // 2. A paired device: the listener opens, on loopback.
    let token = home.seed_device("laptop", "control");
    let mut d = Daemon::start_with(&home, "net", &["--listen"]);
    let ready = d.event("ready", 60);
    assert_eq!(ready["remote_enabled"], true, "{ready}\n{}", d.log());
    let addr = ready["remote_addr"].as_str().expect("the ready line says where it listens").to_string();
    assert!(addr.starts_with("127.0.0.1:"), "{addr}");
    let socks = network_sockets(d.child.id());
    assert!(!socks.is_empty() && socks.iter().all(|l| l.contains("127.0.0.1") && !l.contains("*:") && !l.contains("0.0.0.0")), "{socks:?}");

    // Nothing is served without the token.
    assert_eq!(upgrade(&addr, "/v1", None).err(), Some(401));
    assert_eq!(upgrade(&addr, "/v1/pair", None).err(), Some(404), "the pairing handshake is not on the daemon's listener");
    assert_eq!(upgrade(&addr, "/", Some(&token)).err(), Some(404));

    let mut ws = upgrade(&addr, "/v1", Some(&token)).expect("upgrade with the device token");
    let send = |ws: &mut tungstenite::WebSocket<std::net::TcpStream>, bytes: Vec<u8>| ws.send(tungstenite::Message::Binary(bytes.into())).unwrap();
    send(&mut ws, HelloFrame { hello: Hello { protocol: PROTOCOL, client: ClientKind::Desktop, resume_from: None } }.to_wire().unwrap());
    let read = |ws: &mut tungstenite::WebSocket<std::net::TcpStream>| loop {
        if let tungstenite::Message::Binary(b) = ws.read().expect("a frame") {
            return b.to_vec();
        }
    };
    let welcome = WelcomeFrame::from_wire(&read(&mut ws)).unwrap().welcome;
    assert_eq!((welcome.protocol_min, welcome.protocol_max), (PROTOCOL, PROTOCOL));
    send(&mut ws, CommandFrame { v: PROTOCOL, id: RequestId(1), command: Cmd::Ping }.to_wire().unwrap());
    send(&mut ws, CommandFrame { v: PROTOCOL, id: RequestId(2), command: Cmd::SetGate { on: false } }.to_wire().unwrap());
    let mut got = std::collections::HashMap::new();
    while got.len() < 2 {
        let env = Envelope::from_wire(&read(&mut ws)).unwrap();
        match env.event {
            Event::Reply { id, reply } => drop(got.insert(id, Ok(reply))),
            Event::Error { id: Some(id), error } => drop(got.insert(id, Err(error))),
            _ => {}
        }
    }
    assert_eq!(got[&RequestId(1)], Ok(Reply::Pong));
    assert_eq!(got[&RequestId(2)].clone().unwrap_err().code, ErrorCode::Forbidden, "settings writes are local-only");

    // 3. `moe-daemon revoke` in another process: the open socket closes, and the token is dead.
    let out = home.cli(&["revoke", "laptop"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    loop {
        match ws.read() {
            Ok(tungstenite::Message::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }
    assert_eq!(upgrade(&addr, "/v1", Some(&token)).err(), Some(401));
    let audit = String::from_utf8_lossy(&home.cli(&["audit"]).output().unwrap().stdout).into_owned();
    assert!(audit.contains("revoke") && audit.contains("host") && audit.contains("set_gate") && audit.contains("denied"), "{audit}");
    assert!(!audit.contains(&token), "the audit never shows a token");

    d.sigterm();
    d.event("stopped", 30);
    assert!(d.wait_exit(30).success(), "clean exit\n{}", d.log());
    assert!(!d.log().contains(&token), "the token is not in the daemon's log");
}

/// ADR 0139: the local channel of a real daemon. No pairing and no network socket; the socket a killed daemon leaves does not stop the next one,
/// and the client that was connected comes back by itself.
#[test]
fn the_local_channel_opens_no_port_and_outlives_a_killed_daemon() {
    use moe_host::ws_client::{Link, WsClient, WsConfig};
    use std::os::unix::fs::PermissionsExt as _;

    if !real_binary() {
        return;
    }
    let home = Home::new("l");
    let sock = moe_host::local::socket_path(&home.data_dir());
    let mut d = Daemon::start(&home, "first");
    let ready = d.event("ready", 60);
    assert_eq!(ready["local_socket"].as_str(), sock.to_str(), "{ready}\n{}", d.log());
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(sock.parent().unwrap()), mode(&sock)), (0o700, 0o600));

    let app = WsClient::connect(WsConfig::local(sock.clone()), None);
    let until = |what: &str, ok: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(30);
        while !ok() {
            assert!(Instant::now() < end, "{what}: {:?}", app.link());
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    until("connected", &|| app.is_connected());
    assert_eq!(network_sockets(d.child.id()), Vec::<String>::new(), "a network socket with the local channel in use");

    d.child.kill().unwrap();
    d.child.wait().unwrap();
    until("nobody there", &|| app.link() == Link::Absent);
    assert!(sock.exists(), "a killed process leaves its socket");
    let mut d = Daemon::start(&home, "second");
    d.event("ready", 60);
    until("connected again", &|| app.is_connected());

    d.sigterm();
    d.event("stopped", 30);
    d.wait_exit(30);
    assert!(!sock.exists(), "a clean stop removes it");
}

/// `moe-daemon pair`: prints a code on the console, serves the handshake on loopback, and a device that sends the code gets a token and
/// control. The code works once; the process says who paired and exits; `devices` and `grant` act on the store.
#[test]
fn the_pair_command_prints_a_code_and_a_device_pairs_over_the_websocket() {
    use moe_proto::pair::{PairFrame, PairRequest, PairedFrame};

    if !real_binary() {
        return;
    }
    let home = Home::new("p");
    let mut child = home.cli(&["pair"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let (mut code, mut addr) = (None, None);
    while code.is_none() || addr.is_none() {
        let l = lines.next().expect("the pair command keeps talking").unwrap();
        if code.is_none()
            && let Some(rest) = l.strip_prefix("    ")
        {
            code = Some(rest.trim().to_string());
        }
        if let Some(i) = l.find("ws://") {
            addr = Some(l[i + 5..].split('/').next().unwrap().to_string());
        }
    }
    let (code, addr) = (code.unwrap(), addr.unwrap());
    assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_uppercase()), "six letters: {code}");
    assert!(addr.starts_with("127.0.0.1:"), "{addr}");

    let mut ws = upgrade(&addr, "/v1/pair", None).expect("the pairing route is open to the code holder");
    ws.send(tungstenite::Message::Binary(PairFrame { pair: PairRequest { code: code.clone(), name: "my phone".into() } }.to_wire().unwrap().into())).unwrap();
    let paired = loop {
        if let tungstenite::Message::Binary(b) = ws.read().unwrap() {
            break PairedFrame::from_wire(&b).unwrap().paired;
        }
    };
    assert_eq!(paired.scope, "control");
    let rest: Vec<String> = lines.map_while(Result::ok).collect();
    assert!(rest.iter().any(|l| l.starts_with("Paired: my phone")), "{rest:?}");
    assert!(child.wait().unwrap().success());
    let stdout_text = rest.join("\n");
    assert!(!stdout_text.contains(&paired.token), "the token is never printed on the host");

    // The host lists it, and `grant` changes its scope.
    let devices = String::from_utf8_lossy(&home.cli(&["devices"]).output().unwrap().stdout).into_owned();
    assert!(devices.contains("my phone") && devices.contains("control") && !devices.contains(&paired.token), "{devices}");
    assert!(home.cli(&["grant", "my phone", "read"]).status().unwrap().success());
    assert!(String::from_utf8_lossy(&home.cli(&["devices"]).output().unwrap().stdout).contains("read"));
    assert!(!home.cli(&["grant", "my phone", "root"]).status().unwrap().success());
    // The store holds the hash, not the token.
    let db = moe_db::Db::open(&home.db_path()).unwrap();
    let row = db.devices().unwrap().remove(0);
    assert_ne!(row.token_hash, paired.token);
    assert_eq!(row.token_hash, moe_daemon::secret::sha256_hex(paired.token.as_bytes()));
    // `pair --read` makes a read-only device (the second code, a second process).
    assert!(home.cli(&["revoke", "all"]).status().unwrap().success());
    assert_eq!(db.devices().unwrap().len(), 0);
}

/// Card #559: the daemon moves cards and ends workers with the same code as the desktop. A `board_move` over the socket changes the card (and the
/// log the coordinator reads), and `stop_session` with `end: true` archives the worker and sends its card back to the inbox. The state is read
/// from the temporary database after the daemon's clean stop, which saves everything the Host queued.
#[test]
fn the_daemon_moves_a_card_and_ends_a_worker() {
    if !real_binary() {
        return;
    }
    let home = Home::new("d");
    home.seed_chat("h", "seedtoken");
    let moved = home.seed_worker_card("w1", "h");
    let ended = home.seed_worker_card("w2", "h");
    let mut d = Daemon::start(&home, "run");
    d.event("ready", 60);
    let call = |tool: &str, args: Value| mcp(&home.sock(), &json!({"tool": tool, "args": args, "from": "h", "token": "seedtoken"}));

    let r = call("board_move", json!({"card": moved, "lane": "needs_you", "note": "a question"}));
    assert!(r["ok"].as_str().is_some_and(|t| t.starts_with("card ") && t.ends_with(&format!("-{moved} is now in needs_you"))), "{r}\n{}", d.log());
    let r = call("stop_session", json!({"session_id": "w2", "end": true, "reason": "not needed"}));
    assert!(r["ok"].as_str().is_some_and(|t| t.contains(&format!("-{ended} back to the inbox"))), "{r}\n{}", d.log());
    // A caller that proved nothing cannot move a card it does not own.
    let r = mcp(&home.sock(), &json!({"tool": "board_move", "args": {"card": ended, "lane": "ready"}}));
    assert!(r["err"].is_string(), "{r}");

    d.sigterm();
    d.event("stopped", 30);
    assert!(d.wait_exit(30).success(), "{}", d.log());
    let db = rusqlite::Connection::open(home.db_path()).unwrap();
    let lane = |id: i64| -> (String, Option<String>) { db.query_row("SELECT lane, note FROM cards WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap() };
    assert_eq!(lane(moved), ("needs_you".to_string(), Some("a question".to_string())));
    assert_eq!(lane(ended), ("inbox".to_string(), Some("worker ended: not needed".to_string())));
    let archived: bool = db.query_row("SELECT archived FROM sessions WHERE key = 'w2'", [], |r| r.get(0)).unwrap();
    assert!(archived, "the ended worker is archived");
}

/// Card #560: the daemon serves `send_message` with the desktop's handler. Its refusals are the app's, word for word (the app's
/// `send_message_agy_and_bad_input`), and the target and the message are checked before anything is queued. The deliveries themselves
/// (next, later, now, the loop guard and the question to the card) run on the Host and are compared in `moe-host`'s `send_message_560`;
/// a real delivery here would start an agent, so this process test stops at the checks.
#[test]
fn the_daemon_serves_send_message_with_the_desktops_refusals() {
    if !real_binary() {
        return;
    }
    let home = Home::new("e");
    home.seed_chat("h", "seedtoken");
    home.seed_worker_card("w1", "h");
    let mut d = Daemon::start(&home, "run");
    d.event("ready", 60);
    let call = |args: Value| mcp(&home.sock(), &json!({"tool": "send_message", "args": args, "from": "h", "token": "seedtoken"}));

    let r = call(json!({"session_id": "w1", "message": "x", "priority": "soon"}));
    assert_eq!(r["err"], "priority must be now, next or later, not \"soon\"", "{r}\n{}", d.log());
    assert_eq!(call(json!({"session_id": "w1"}))["err"], "message is required");
    assert_eq!(call(json!({"message": "x"}))["err"], "session_id is required");

    d.sigterm();
    d.event("stopped", 30);
    assert!(d.wait_exit(30).success(), "{}", d.log());
}
