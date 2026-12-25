//! Card #608 (ADR 0049 section 6, ADR 0078): the remote terminal, a `term` stream over a real WebSocket, with the client half
//! (`moe_proto::mux::ClientMux`) driving it.
//!
//! The store is in memory, the shell is a plain `/bin/sh` with a disposable HOME and cwd (never the user's rc files), the port is asked of
//! the OS as 0, and every wait has a ceiling: a socket read with a short timeout inside a loop that gives up after `WAIT`.
// The shell under test is /bin/sh: unix only.
#![cfg(unix)]

use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use moe_daemon::auth::{Actor, Auth, AuthConfig, Clock};
use moe_daemon::net::{self, Config, Role, Server};
use moe_daemon::policy::Scope;
use moe_daemon::streams::{Backend, Builtin, Kinds, StreamsConfig};
use moe_host::hub::Hub;
use moe_proto::mux::{ClientMux, Out, term_open, term_tab};
use moe_proto::wire::Frame;
use moe_proto::{
    ClientKind, Command, CommandFrame, Envelope, ErrorCode, Event, Hello, HelloFrame, PROTOCOL,
    ProtoError, ProtoVersion, Reply, RequestId, WelcomeFrame,
};
use std::path::PathBuf;
use tungstenite::client::IntoClientRequest as _;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Message, WebSocket};

const WAIT: Duration = Duration::from_secs(15);
const TICK: Duration = Duration::from_millis(50);

/// The normal kinds, but the terminal runs a plain shell with a disposable HOME.
struct PlainShell {
    home: PathBuf,
}

impl Kinds for PlainShell {
    fn need(&self, kind: &str) -> Option<Scope> {
        Builtin.need(kind)
    }
    fn open(&self, kind: &str, port: u16) -> Result<Box<dyn Backend>, ProtoError> {
        Builtin.open(kind, port)
    }
    fn open_in(
        &self,
        kind: &str,
        port: u16,
        roots: &[PathBuf],
    ) -> Result<Box<dyn Backend>, ProtoError> {
        if kind == "term" {
            let env = [
                ("HOME".to_string(), self.home.display().to_string()),
                // The prompt ends its own line: dash does not redraw input, so the answer to a line typed before the prompt came out
                // glued to it (`$ pid=1`), and the waits for a line that starts with the answer never ended (card #1141).
                ("PS1".to_string(), "$ \n".to_string()),
                ("ENV".to_string(), String::new()),
            ];
            return moe_daemon::term_stream::open_with(roots, "/bin/sh", &[], &env);
        }
        Builtin.open_in(kind, port, roots)
    }
}

struct Rig {
    server: Server,
    auth: Arc<Auth>,
    /// The project folder and HOME of the terminals; removed with the rig.
    _dir: moe_tmp::TempPath,
}

impl Rig {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        // One directory per rig: a temp path is named by the process only, and the tests of a binary run in parallel.
        let dir = moe_tmp::TempPath::dir(&format!(
            "moe-term-608-{}",
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let project = dir.path().join("project");
        let home = dir.path().join("home");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let streams = StreamsConfig {
            kinds: Arc::new(PlainShell { home }),
            ..StreamsConfig::default()
        };
        Self::with(streams, AuthConfig::default(), vec![project], dir)
    }

    fn with(
        streams: StreamsConfig,
        auth_cfg: AuthConfig,
        roots: Vec<PathBuf>,
        dir: moe_tmp::TempPath,
    ) -> Self {
        let now = Arc::new(AtomicU64::new(1_800_000_000_000));
        let clock: Clock = Arc::new(move || now.load(Ordering::SeqCst));
        let auth = Auth::new(moe_db::Db::memory().unwrap(), clock, auth_cfg, None);
        let mut cfg = Config::new(auth.clone(), Role::Main);
        cfg.streams = streams;
        cfg.project_roots = Some(Arc::new(move || roots.clone()));
        let server = net::start(Hub::default(), 0, cfg).expect("the listener binds");
        Self {
            server,
            auth,
            _dir: dir,
        }
    }

    /// A paired device: its id and token.
    fn pair(&self, scope: Scope, name: &str) -> (String, String) {
        let (code, _) = self.auth.issue_code(scope).unwrap();
        let p = self
            .auth
            .pair(IpAddr::V4(Ipv4Addr::LOCALHOST), &code.expose(), name)
            .unwrap();
        (p.device_id, p.token.expose().to_string())
    }

    fn connect(&self, token: &str) -> Conn {
        let tcp = TcpStream::connect(self.server.addr()).unwrap();
        // A long wait for the upgrade (a loaded machine is slow); the short tick comes after it.
        tcp.set_read_timeout(Some(WAIT)).unwrap();
        let mut req = format!("ws://{}/v1", self.server.addr())
            .into_client_request()
            .unwrap();
        req.headers_mut()
            .insert("Authorization", format!("Bearer {token}").parse().unwrap());
        let (ws, _) = tungstenite::client(req, tcp).expect("upgrade on /v1");
        ws.get_ref().set_read_timeout(Some(TICK)).unwrap();
        let mut c = Conn {
            ws,
            mux: ClientMux::default(),
            next_id: 1,
            log: Vec::new(),
            closed: None,
        };
        c.send(
            HelloFrame {
                hello: Hello {
                    protocol: ProtoVersion(1),
                    client: ClientKind::Desktop,
                    resume_from: None,
                },
            }
            .to_wire()
            .unwrap(),
        );
        // The welcome.
        loop {
            if let Some(Got::Welcome) = c.read_one() {
                break;
            }
        }
        c
    }
}

enum Got {
    Welcome,
    Other,
}

/// A connection with the client half of the multiplexer. Everything it reads goes through `ClientMux`; what is not the multiplexer's
/// (replies, errors) is kept in `log`.
struct Conn {
    ws: WebSocket<TcpStream>,
    mux: ClientMux,
    next_id: u64,
    log: Vec<Envelope>,
    closed: Option<(CloseCode, String)>,
}

impl Conn {
    fn send(&mut self, bytes: Vec<u8>) {
        let _ = self.ws.send(Message::Binary(bytes.into()));
    }

    fn command(&mut self, command: Command) -> RequestId {
        let id = RequestId(self.next_id);
        self.next_id += 1;
        self.send(
            CommandFrame {
                v: PROTOCOL,
                id,
                command,
            }
            .to_wire()
            .unwrap(),
        );
        id
    }

    /// Puts on the socket what the multiplexer has to send.
    fn flush(&mut self) {
        for out in self.mux.take_out() {
            match out {
                Out::Frame(f) => self.send(f.encode()),
                Out::Command(c) => {
                    self.command(c);
                }
            }
        }
    }

    /// Reads at most one frame (waiting up to `TICK`) and feeds it to the multiplexer.
    fn read_one(&mut self) -> Option<Got> {
        match self.ws.read() {
            Ok(Message::Binary(b)) => match Frame::parse(&b) {
                Ok(Frame::Stream(f)) => {
                    let _ = self.mux.on_frame(f);
                    Some(Got::Other)
                }
                Ok(Frame::Message(_)) => {
                    if let Ok(w) = WelcomeFrame::from_wire(&b) {
                        let _ = w;
                        return Some(Got::Welcome);
                    }
                    let env = Envelope::from_wire(&b).expect("an envelope");
                    self.mux.on_event(&env.event);
                    self.log.push(env);
                    Some(Got::Other)
                }
                Err(e) => panic!("bad frame from the daemon: {e}"),
            },
            Ok(Message::Close(Some(f))) => {
                self.closed = Some((f.code, f.reason.to_string()));
                None
            }
            Ok(_) => Some(Got::Other),
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
                ) =>
            {
                None
            }
            Err(_) => {
                self.closed
                    .get_or_insert((CloseCode::Abnormal, "gone".into()));
                None
            }
        }
    }

    /// Reads and sends until `done` holds (checked after each step) or `WAIT` runs out.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Conn) -> bool) {
        let end = Instant::now() + WAIT;
        loop {
            self.flush();
            if done(self) {
                return;
            }
            assert!(Instant::now() < end, "timed out waiting for {what}");
            if self.closed.is_some() {
                // Nothing more will come; one last look.
                assert!(
                    done(self),
                    "the connection closed ({:?}) while waiting for {what}",
                    self.closed
                );
                return;
            }
            self.read_one();
        }
    }

    fn reply_to(&mut self, id: RequestId) -> Result<Reply, ProtoError> {
        let mut at = 0;
        let mut found = None;
        self.until("a reply", |c| {
            while at < c.log.len() {
                match &c.log[at].event {
                    Event::Reply { id: i, reply } if *i == id => found = Some(Ok(reply.clone())),
                    Event::Error { id: Some(i), error } if *i == id => {
                        found = Some(Err(error.clone()));
                    }
                    _ => {}
                }
                at += 1;
            }
            found.is_some()
        });
        found.unwrap()
    }

    fn open_term(&mut self) -> Result<u32, ProtoError> {
        let id = self.command(term_open());
        match self.reply_to(id)? {
            Reply::StreamOpened(o) => {
                self.mux.opened(o.stream, o.window);
                self.flush();
                Ok(o.stream)
            }
            other => panic!("expected stream_opened, got {other:?}"),
        }
    }

    fn errors(&self) -> Vec<ProtoError> {
        self.log
            .iter()
            .filter_map(|e| match &e.event {
                Event::Error { error, .. } => Some(error.clone()),
                _ => None,
            })
            .collect()
    }

    fn closes(&self) -> Vec<(u32, Option<String>)> {
        self.log
            .iter()
            .filter_map(|e| match &e.event {
                Event::StreamClosed { stream, reason } => Some((*stream, reason.clone())),
                _ => None,
            })
            .collect()
    }
}

/// Everything the terminal has printed so far, as text, until `done` accepts it.
fn read_until(
    c: &mut Conn,
    stream: u32,
    seen: &mut String,
    what: &str,
    done: impl Fn(&str) -> bool,
) {
    c.until(what, |c| {
        let new = c.mux.read(stream, usize::MAX);
        if !new.is_empty() {
            // Shown only when the test fails: what the terminal gave back until then.
            eprintln!("terminal: {:?}", String::from_utf8_lossy(&new[..new.len().min(400)]));
        }
        seen.push_str(&String::from_utf8_lossy(&new));
        done(seen)
    });
}

fn type_line(c: &mut Conn, stream: u32, line: &str) {
    assert_eq!(
        c.mux.write(stream, format!("{line}\n").as_bytes()).unwrap(),
        line.len() + 1
    );
    c.flush();
}

/// The number after `key` on a line of its own, such as `pid=123`.
fn number_after(seen: &str, key: &str) -> Option<u32> {
    seen.split("\r\n")
        .find_map(|l| l.strip_prefix(key)?.trim().parse().ok())
}

fn alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn wait_gone(pid: u32, what: &str) {
    let end = Instant::now() + WAIT;
    while alive(pid) {
        assert!(Instant::now() < end, "process {pid} outlived {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_streams(rig: &Rig, device: &str, n: usize) {
    let end = Instant::now() + WAIT;
    while rig.server.open_streams(device) != n {
        assert!(
            Instant::now() < end,
            "the device still has {} streams",
            rig.server.open_streams(device)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn audit_has(rig: &Rig, kind: &str, result: &str, target: &str) -> bool {
    rig.auth
        .audit_lines(200)
        .iter()
        .any(|l| l.kind == kind && l.result == result && l.target.as_deref() == Some(target))
}

/// Opens a terminal and learns its shell's pid.
fn open_with_pid(c: &mut Conn) -> (u32, u32, String) {
    let s = c.open_term().expect("a control device opens a terminal");
    let mut seen = String::new();
    type_line(c, s, "echo pid=$$");
    read_until(c, s, &mut seen, "the shell's pid", |t| {
        number_after(t, "pid=").is_some()
    });
    let pid = number_after(&seen, "pid=").unwrap();
    (s, pid, seen)
}

#[test]
fn open_type_see_the_output_resize_and_close() {
    let rig = Rig::new();
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let s = c.open_term().unwrap();
    let mut seen = String::new();

    type_line(&mut c, s, "echo oi");
    read_until(&mut c, s, &mut seen, "the output of echo oi", |t| {
        t.contains("\r\noi\r\n")
    });

    type_line(&mut c, s, "stty size");
    read_until(&mut c, s, &mut seen, "the starting size", |t| {
        t.contains("\r\n24 80\r\n")
    });

    c.mux.resize_term(s, 120, 40).unwrap();
    c.flush();
    // The resize command goes on the socket before the next input, and the daemon handles both in order (one socket loop, a synchronous
    // TIOCSWINSZ). What the test cannot see is the shell side, so it asks again each time an answer comes back with the old size, until
    // `WAIT` runs out: the claim is "the terminal ends up 40x120", not "the first stty after the resize sees it" (card #665).
    let mut asked = 1;
    type_line(&mut c, s, "stty size");
    c.until("the new size", |c| {
        seen.push_str(&String::from_utf8_lossy(&c.mux.read(s, usize::MAX)));
        if seen.contains("\r\n40 120\r\n") {
            return true;
        }
        // One answer per ask; every one so far was the old size, so ask once more.
        let answers = seen.matches("\r\n24 80\r\n").count();
        if answers > asked {
            asked += 1;
            type_line(c, s, "stty size");
        }
        false
    });

    assert!(c.errors().is_empty(), "{:?}", c.errors());
    c.mux.close(s);
    c.flush();
    wait_streams(&rig, &device, 0);
    c.until("the close to be audited", |_| {
        audit_has(&rig, "close_stream", "ok", &format!("stream:{s}"))
    });
    assert!(
        audit_has(&rig, "open_stream", "ok", "stream:term"),
        "{:?}",
        rig.auth.audit_lines(50)
    );
}

#[test]
fn closing_a_stream_whose_shell_floods_the_tty_finishes_in_under_two_seconds() {
    // Card #640: a shell with output queued on the tty cannot exit until it drains; the drop used to wait for it while holding the master.
    let rig = Rig::new();
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let (s, shell, mut seen) = open_with_pid(&mut c);
    type_line(&mut c, s, "yes");
    read_until(&mut c, s, &mut seen, "the flood", |t| t.contains("y\r\ny\r\ny\r\n"));
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    c.mux.close(s);
    c.flush();
    wait_streams(&rig, &device, 0);
    assert!(t.elapsed() < Duration::from_secs(2), "the close took {:?}", t.elapsed());
    wait_gone(shell, "the closed stream");
}

#[test]
fn a_read_device_is_refused_a_terminal_and_the_refusal_is_audited() {
    let rig = Rig::new();
    let (device, token) = rig.pair(Scope::Read, "watcher");
    let mut c = rig.connect(&token);
    let e = c.open_term().unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden, "{e}");
    assert!(e.message.contains("control"), "{e}");
    assert_eq!(rig.server.open_streams(&device), 0, "nothing was started");
    assert!(
        audit_has(&rig, "open_stream", "denied", "stream:term"),
        "{:?}",
        rig.auth.audit_lines(50)
    );
    assert!(
        !rig.auth
            .audit_lines(50)
            .iter()
            .any(|l| l.kind == "open_stream" && l.result == "ok"),
        "no open was recorded as done"
    );
    // A resize aimed at a terminal stream is a control command too, and refused on the daemon side whatever the client does.
    let id = c.command(Command::TermResize {
        tab: term_tab(1),
        cols: 100,
        rows: 30,
    });
    assert_eq!(c.reply_to(id).unwrap_err().code, ErrorCode::Forbidden);
    assert!(
        audit_has(&rig, "term_resize", "denied", "tab:stream:1"),
        "{:?}",
        rig.auth.audit_lines(50)
    );
}

#[test]
fn a_resize_outside_the_range_is_refused_and_the_terminal_goes_on() {
    let rig = Rig::new();
    let (_, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let s = c.open_term().unwrap();
    for (cols, rows) in [(0, 24), (80, 0), (1001, 24), (80, u16::MAX)] {
        let id = c.command(Command::TermResize {
            tab: term_tab(s),
            cols,
            rows,
        });
        assert_eq!(
            c.reply_to(id).unwrap_err().code,
            ErrorCode::BadRequest,
            "{cols}x{rows}"
        );
        assert!(
            c.mux.resize_term(s, cols, rows).is_err(),
            "the client refuses {cols}x{rows} too"
        );
    }
    // A stream that is not open is not found.
    let id = c.command(Command::TermResize {
        tab: term_tab(77),
        cols: 80,
        rows: 24,
    });
    assert_eq!(c.reply_to(id).unwrap_err().code, ErrorCode::NotFound);
    let mut seen = String::new();
    type_line(&mut c, s, "echo still");
    read_until(&mut c, s, &mut seen, "the terminal to answer", |t| {
        t.contains("\r\nstill\r\n")
    });
}

#[test]
fn closing_the_stream_kills_the_shell_and_what_it_is_running() {
    let rig = Rig::new();
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let (s, shell, mut seen) = open_with_pid(&mut c);
    // A foreground job and a background one.
    type_line(&mut c, s, "sleep 300 & echo bg=$!");
    read_until(&mut c, s, &mut seen, "the background pid", |t| {
        number_after(t, "bg=").is_some()
    });
    let bg = number_after(&seen, "bg=").unwrap();
    type_line(&mut c, s, "sh -c 'echo fg=$$; exec sleep 300'");
    read_until(&mut c, s, &mut seen, "the foreground pid", |t| {
        number_after(t, "fg=").is_some()
    });
    let fg = number_after(&seen, "fg=").unwrap();
    assert!(alive(shell) && alive(fg) && alive(bg));

    c.mux.close(s);
    c.flush();
    wait_streams(&rig, &device, 0);
    wait_gone(shell, "the closed stream");
    wait_gone(fg, "the closed stream");
    wait_gone(bg, "the closed stream");
}

#[test]
fn revoking_the_device_kills_the_terminal() {
    let rig = Rig::new();
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let (_, shell, _) = open_with_pid(&mut c);
    rig.auth.revoke(&device, &Actor::Host).unwrap();
    c.until("the socket to close", |c| c.closed.is_some());
    assert_eq!(
        c.closed.as_ref().map(|(code, why)| (*code, why.as_str())),
        Some((CloseCode::Policy, "revoked"))
    );
    wait_streams(&rig, &device, 0);
    wait_gone(shell, "the revoke");
    assert!(
        audit_has(&rig, "stream_close", "denied", "streams:1"),
        "{:?}",
        rig.auth.audit_lines(50)
    );
}

#[test]
fn a_downgrade_to_read_kills_the_terminal() {
    let rig = Rig::new();
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let (s, shell, _) = open_with_pid(&mut c);
    rig.auth.grant(&device, "read", &Actor::Host).unwrap();
    c.until("the terminal to be closed", |c| {
        c.closes()
            .iter()
            .any(|(id, r)| *id == s && r.as_deref() == Some("forbidden"))
    });
    wait_streams(&rig, &device, 0);
    wait_gone(shell, "the downgrade");
}

#[test]
fn the_terminal_dies_when_the_connection_drops() {
    let rig = Rig::new();
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let (s, shell, mut seen) = open_with_pid(&mut c);
    type_line(&mut c, s, "sh -c 'echo fg=$$; exec sleep 300'");
    read_until(&mut c, s, &mut seen, "the foreground pid", |t| {
        number_after(t, "fg=").is_some()
    });
    let fg = number_after(&seen, "fg=").unwrap();
    // No close, no goodbye: the socket just goes.
    drop(c);
    wait_streams(&rig, &device, 0);
    wait_gone(shell, "the dropped connection");
    wait_gone(fg, "the dropped connection");
    let end = Instant::now() + WAIT;
    while !audit_has(&rig, "stream_close", "ok", "streams:1") {
        assert!(Instant::now() < end, "{:?}", rig.auth.audit_lines(50));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_shell_that_exits_ends_its_stream() {
    let rig = Rig::new();
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let (s, shell, _) = open_with_pid(&mut c);
    type_line(&mut c, s, "exit");
    c.until("the stream to end", |c| {
        c.closes()
            .iter()
            .any(|(id, r)| *id == s && r.as_deref() == Some("exited"))
    });
    wait_streams(&rig, &device, 0);
    wait_gone(shell, "exit");
    let end = Instant::now() + WAIT;
    while !audit_has(&rig, "stream_close", "ok", "stream:term") {
        assert!(Instant::now() < end, "{:?}", rig.auth.audit_lines(50));
        c.read_one();
    }
}

#[test]
fn a_host_with_no_project_folder_refuses_to_open_a_terminal() {
    let dir = moe_tmp::TempPath::dir("moe-term-608-empty");
    let rig = Rig::with(
        StreamsConfig::default(),
        AuthConfig::default(),
        vec![dir.path().join("missing")],
        dir,
    );
    let (_, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    assert_eq!(c.open_term().unwrap_err().code, ErrorCode::NotAvailable);
}
