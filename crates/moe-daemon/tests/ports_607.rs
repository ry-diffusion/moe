//! Card #607 (ADR 0049 section 6, ADR 0078): port forwarding over the multiplexer, end to end on a real WebSocket.
//!
//! The "processes Moe started" are children of this test: the test binary run again with `MOE_607_CHILD=1` on `child_listener`, which
//! listens on port 0 (read from the socket after the bind, never "find a free one and release it") and answers HTTP. The stores are in
//! memory; nothing touches the user's HOME. Every wait has a ceiling: a socket read with a short timeout in a loop that gives up after
//! `WAIT`, never a bare sleep. Runs on Linux (`/proc`) and macOS (`lsof`), the two platforms that offer ports.

#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_daemon::auth::{Actor, Auth, AuthConfig, Clock};
use moe_daemon::net::{self, Config, Role, Server};
use moe_daemon::policy::Scope;
use moe_daemon::ports::{Ports, Proc, Root, Roots};
use moe_daemon::streams::StreamsConfig;
use moe_host::hub::Hub;
use moe_proto::forward::Forward;
use moe_proto::mux::{ClientMux, Out};
use moe_proto::wire::Frame;
use moe_proto::{
    ClientKind, Command, CommandFrame, Envelope, ErrorCode, Event, Hello, HelloFrame, PROTOCOL,
    ProtoError, ProtoVersion, Reply, RequestId, WelcomeFrame,
};
use tungstenite::client::IntoClientRequest as _;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Message, WebSocket};

const WAIT: Duration = Duration::from_secs(20);
const TICK: Duration = Duration::from_millis(20);
const BODY: &str = "hello from the devbox";

// ---- the process Moe "started" ---------------------------------------------------------------------------------------------------

/// Not a test: when `MOE_607_CHILD` is set this is the program of the children below (a fake dev server); otherwise it passes at once.
#[test]
fn child_listener() {
    if std::env::var("MOE_607_CHILD").as_deref() != Ok("1") {
        return;
    }
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    // The libtest line "test child_listener ... " is already on this line, so the marker starts a new one.
    println!("\nPORT {}", l.local_addr().unwrap().port());
    std::io::stdout().flush().unwrap();
    named("child-listener", move || serve_http(&l));
    // Lives until the parent closes its stdin or kills it.
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
}

/// Answers each connection with one fixed HTTP response (its first line echoed) and closes it.
fn serve_http(l: &TcpListener) {
    for tcp in l.incoming().flatten() {
        named("fake-http", move || {
            let mut tcp = tcp;
            let mut buf = [0u8; 4096];
            let Ok(n) = tcp.read(&mut buf) else { return };
            if n == 0 {
                return;
            }
            let head = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or("").to_string();
            let body = format!("{BODY} ({head})");
            let _ = write!(tcp, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = tcp.shutdown(std::net::Shutdown::Write);
        });
    }
}

fn named<T: Send + 'static>(name: &str, f: impl FnOnce() -> T + Send + 'static) -> std::thread::JoinHandle<T> {
    std::thread::Builder::new().name(format!("moe-607-{name}")).spawn(f).unwrap()
}

struct Proc607 {
    child: Child,
    _stdin: ChildStdin,
    pid: u32,
    port: u16,
}

impl Proc607 {
    fn start() -> Self {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "child_listener",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("MOE_607_CHILD", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        named("child-stdout", move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(p) = line.strip_prefix("PORT ") {
                    let _ = tx.send(p.trim().parse::<u16>().unwrap());
                }
            }
        });
        let port = rx.recv_timeout(WAIT).expect("the child listens");
        let _stdin = child.stdin.take().unwrap();
        Self {
            pid: child.id(),
            child,
            _stdin,
            port,
        }
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Proc607 {
    fn drop(&mut self) {
        self.kill();
    }
}

// ---- the daemon ------------------------------------------------------------------------------------------------------------------

struct Rig {
    server: Server,
    auth: Arc<Auth>,
    ports: Arc<Ports>,
    roots: Arc<Mutex<Vec<Root>>>,
}

impl Rig {
    /// The ports are on, with the given roots (what Moe started); `on` false is a daemon without `--forward-ports`.
    fn new(roots: Vec<Root>, on: bool) -> Self {
        let now = Arc::new(AtomicU64::new(1_800_000_000_000));
        let clock: Clock = Arc::new(move || now.load(Ordering::SeqCst));
        let auth = Auth::new(
            moe_db::Db::memory().unwrap(),
            clock,
            AuthConfig::default(),
            None,
        );
        let roots = Arc::new(Mutex::new(roots));
        let shared = roots.clone();
        let find: Roots = Arc::new(move |_: &[Proc]| shared.lock().unwrap().clone());
        let ports = if on {
            Ports::new(find, Duration::from_millis(50))
        } else {
            Ports::off()
        };
        let mut cfg = Config::new(auth.clone(), Role::Main);
        cfg.streams = StreamsConfig {
            ports: ports.clone(),
            ..StreamsConfig::default()
        };
        let server = net::start(Hub::default(), 0, cfg).expect("the listener binds");
        Self {
            server,
            auth,
            ports,
            roots,
        }
    }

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
            fed: 0,
            fwds: Vec::new(),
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
        loop {
            if c.read_one(true) {
                break;
            }
        }
        c
    }

    fn audit(&self) -> Vec<moe_db::AuditRow> {
        self.auth.audit_lines(200)
    }
}

// ---- a client: the connection, the multiplexer and the forwards -----------------------------------------------------------------

struct Conn {
    ws: WebSocket<TcpStream>,
    mux: ClientMux,
    next_id: u64,
    log: Vec<Envelope>,
    /// How much of `log` the forwards have seen.
    fed: usize,
    fwds: Vec<Forward>,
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

    /// Reads one frame (waiting up to `TICK`). `true` for the welcome when `welcome` is asked for, else for any frame.
    fn read_one(&mut self, welcome: bool) -> bool {
        match self.ws.read() {
            Ok(Message::Binary(b)) => match Frame::parse(&b) {
                Ok(Frame::Stream(f)) => {
                    let _ = self.mux.on_frame(f);
                    !welcome
                }
                Ok(Frame::Message(_)) => {
                    if WelcomeFrame::from_wire(&b).is_ok() {
                        return true;
                    }
                    let env = Envelope::from_wire(&b).expect("an envelope");
                    self.mux.on_event(&env.event);
                    self.log.push(env);
                    !welcome
                }
                Err(e) => panic!("bad frame from the daemon: {e}"),
            },
            Ok(Message::Close(Some(f))) => {
                self.closed = Some((f.code, f.reason.to_string()));
                false
            }
            Ok(_) => false,
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
                ) =>
            {
                false
            }
            Err(_) => {
                self.closed
                    .get_or_insert((CloseCode::Abnormal, "gone".into()));
                false
            }
        }
    }

    /// One turn: read, let the forwards see the new events and accept and move bytes, put on the socket what the multiplexer has.
    fn step(&mut self) {
        self.read_one(false);
        let mut fwds = std::mem::take(&mut self.fwds);
        while self.fed < self.log.len() {
            for f in &mut fwds {
                f.on_event(&mut self.mux, &self.log[self.fed].event);
            }
            self.fed += 1;
        }
        for f in &mut fwds {
            let mut next = self.next_id;
            for (id, cmd) in f.poll(&mut self.mux, &mut || {
                next += 1;
                RequestId(next - 1)
            }) {
                self.send(
                    CommandFrame {
                        v: PROTOCOL,
                        id,
                        command: cmd,
                    }
                    .to_wire()
                    .unwrap(),
                );
            }
            self.next_id = next;
        }
        self.fwds = fwds;
        for out in self.mux.take_out() {
            match out {
                Out::Frame(f) => self.send(f.encode()),
                Out::Command(c) => {
                    self.command(c);
                }
            }
        }
    }

    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Conn) -> bool) {
        let end = Instant::now() + WAIT;
        loop {
            self.step();
            if done(self) {
                return;
            }
            assert!(Instant::now() < end, "timed out waiting for {what}");
            if self.closed.is_some() {
                assert!(
                    done(self),
                    "the connection closed ({:?}) while waiting for {what}",
                    self.closed
                );
                return;
            }
        }
    }

    fn settle(&mut self, d: Duration) {
        let end = Instant::now() + d;
        while Instant::now() < end && self.closed.is_none() {
            self.step();
        }
    }

    fn reply_to(&mut self, id: RequestId) -> Result<Reply, ProtoError> {
        let mut found = None;
        self.until("a reply", |c| {
            found = c.log.iter().find_map(|e| match &e.event {
                Event::Reply { id: i, reply } if *i == id => Some(Ok(reply.clone())),
                Event::Error { id: Some(i), error } if *i == id => Some(Err(error.clone())),
                _ => None,
            });
            found.is_some()
        });
        found.unwrap()
    }

    fn ask(&mut self, command: Command) -> Result<Reply, ProtoError> {
        let id = self.command(command);
        self.reply_to(id)
    }

    /// The `PortDetected` events so far: (port, process, session).
    fn detected(&self) -> Vec<(u16, Option<String>, Option<String>)> {
        self.log
            .iter()
            .filter_map(|e| match &e.event {
                Event::PortDetected {
                    port,
                    process,
                    session,
                } => Some((*port, process.clone(), session.clone())),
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

    /// A GET through `local_port` made by another thread; this thread keeps the connection and the forward going until it answers.
    fn get(&mut self, local_port: u16) -> String {
        let t = named("client", move || {
            let mut tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, local_port)).unwrap();
            tcp.set_read_timeout(Some(WAIT)).unwrap();
            tcp.write_all(b"GET /index.html HTTP/1.1\r\nHost: x\r\n\r\n")
                .unwrap();
            let mut body = String::new();
            let _ = tcp.read_to_string(&mut body);
            body
        });
        self.until("the HTTP answer", |_| t.is_finished());
        t.join().unwrap()
    }
}

fn root(pid: u32, session: &str) -> Root {
    Root {
        pid,
        session: Some(session.into()),
    }
}

/// A control device on a daemon whose only root is `p`, with the port of `p` allowed; the forward and its local port too.
fn forwarded(p: &Proc607) -> (Rig, String, Conn, u16) {
    let rig = Rig::new(vec![root(p.pid, "s1")], true);
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    c.until("the offer", |c| c.detected().iter().any(|d| d.0 == p.port));
    assert!(matches!(
        c.ask(Command::ForwardPort { port: p.port }),
        Ok(Reply::Ack)
    ));
    let fwd = Forward::bind(p.port, Some(0)).unwrap();
    let local = fwd.local_port();
    c.fwds.push(fwd);
    (rig, device, c, local)
}

// ---- the tests -------------------------------------------------------------------------------------------------------------------

#[test]
fn a_port_of_a_process_outside_the_tree_of_what_moe_started_is_never_offered_or_allowed() {
    let (ours, outside) = (Proc607::start(), Proc607::start());
    let rig = Rig::new(vec![root(ours.pid, "s1")], true);
    let (_, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    c.until("our port to be offered", |c| {
        c.detected().iter().any(|d| d.0 == ours.port)
    });
    let seen = c.detected();
    let ours_offer = seen.iter().find(|d| d.0 == ours.port).unwrap();
    assert!(
        ours_offer
            .1
            .as_deref()
            .is_some_and(|n| n.starts_with("ports_607")),
        "the process is named: {ours_offer:?}"
    );
    assert_eq!(ours_offer.2.as_deref(), Some("s1"), "and so is the session");
    // Several scans later, the outside process's port has still not been offered.
    c.settle(Duration::from_millis(500));
    assert!(
        c.detected().iter().all(|d| d.0 != outside.port),
        "offered: {:?}",
        c.detected()
    );
    // And naming it does not allow it.
    let e = c
        .ask(Command::ForwardPort { port: outside.port })
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound, "{e}");
    assert!(
        rig.audit().iter().any(|l| l.kind == "forward_port"
            && l.result == "denied"
            && l.target.as_deref() == Some(&format!("port:{}", outside.port))),
        "{:?}",
        rig.audit()
    );
    // Once the roots include the outside process, it is.
    rig.roots.lock().unwrap().push(root(outside.pid, "s2"));
    c.until("the second port to be offered", |c| {
        c.detected()
            .iter()
            .any(|d| d.0 == outside.port && d.2.as_deref() == Some("s2"))
    });
}

#[test]
fn without_an_allow_the_stream_of_a_port_is_forbidden() {
    let p = Proc607::start();
    let rig = Rig::new(vec![root(p.pid, "s1")], true);
    let (_, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    c.until("the offer", |c| c.detected().iter().any(|d| d.0 == p.port));
    // Offered is not allowed.
    let e = c
        .ask(Command::OpenStream {
            port: p.port,
            kind: None,
        })
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden, "{e}");
    assert!(
        rig.audit()
            .iter()
            .any(|l| l.kind == "open_stream" && l.result == "denied"),
        "{:?}",
        rig.audit()
    );
    // The allow of one device is not the allow of another.
    let (_, other_token) = rig.pair(Scope::Control, "tablet");
    let mut other = rig.connect(&other_token);
    assert!(matches!(
        c.ask(Command::ForwardPort { port: p.port }),
        Ok(Reply::Ack)
    ));
    let e = other
        .ask(Command::OpenStream {
            port: p.port,
            kind: None,
        })
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden, "{e}");
    assert!(matches!(
        c.ask(Command::OpenStream {
            port: p.port,
            kind: None
        }),
        Ok(Reply::StreamOpened(_))
    ));
}

#[test]
fn a_read_device_is_offered_nothing_and_refused_both_the_allow_and_the_stream() {
    let p = Proc607::start();
    let rig = Rig::new(vec![root(p.pid, "s1")], true);
    let (_, control) = rig.pair(Scope::Control, "laptop");
    let (_, read) = rig.pair(Scope::Read, "watcher");
    let mut owner = rig.connect(&control);
    let mut c = rig.connect(&read);
    owner.until("the offer", |c| c.detected().iter().any(|d| d.0 == p.port));
    assert!(matches!(
        owner.ask(Command::ForwardPort { port: p.port }),
        Ok(Reply::Ack)
    ));
    c.settle(Duration::from_millis(300));
    assert!(
        c.detected().is_empty(),
        "a read device is not offered ports: {:?}",
        c.detected()
    );
    assert_eq!(
        c.ask(Command::ForwardPort { port: p.port })
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        c.ask(Command::OpenStream {
            port: p.port,
            kind: None
        })
        .unwrap_err()
        .code,
        ErrorCode::Forbidden,
        "even for a port a control device was allowed"
    );
}

#[test]
fn a_daemon_without_forward_ports_offers_nothing_and_allows_nothing() {
    let p = Proc607::start();
    let rig = Rig::new(vec![root(p.pid, "s1")], false);
    let (_, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    c.settle(Duration::from_millis(300));
    assert!(c.detected().is_empty(), "expected nothing");
    assert_eq!(
        c.ask(Command::ForwardPort { port: p.port })
            .unwrap_err()
            .code,
        ErrorCode::NotAvailable
    );
    assert_eq!(
        c.ask(Command::OpenStream {
            port: p.port,
            kind: None
        })
        .unwrap_err()
        .code,
        ErrorCode::Forbidden
    );
}

#[test]
fn an_http_server_behind_the_forward_answers_on_a_local_port_and_the_daemon_opens_no_listener_for_it()
 {
    let p = Proc607::start();
    let (rig, device, mut c, local) = forwarded(&p);
    let addr = c.fwds[0].local_addr();
    assert_eq!(
        addr.ip(),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "the client binds 127.0.0.1 only: {addr}"
    );
    for _ in 0..3 {
        let body = c.get(local);
        assert!(
            body.starts_with("HTTP/1.1 200 OK")
                && body.contains(BODY)
                && body.contains("GET /index.html"),
            "{body:?}"
        );
    }
    // The allow is in the audit log with the device, the port and the process.
    let line = rig
        .audit()
        .into_iter()
        .find(|l| l.kind == "forward_port" && l.result == "ok")
        .expect("the allow is audited");
    assert_eq!(line.device_id.as_deref(), Some(device.as_str()));
    let target = line.target.unwrap();
    assert!(
        target.starts_with(&format!("port:{}:ports_607", p.port)),
        "{target}"
    );
    assert!(rig.audit().iter().any(|l| l.kind == "open_stream"
        && l.result == "ok"
        && l.target.as_deref() == Some(&format!("port:{}", p.port))));
    // This process holds the daemon's listener and the client's (and those of the tests running beside this one): neither is on the
    // forwarded port, which only the child listens on.
    let mine: Vec<u16> = moe_daemon::platform::listeners(&[std::process::id()])
        .into_iter()
        .map(|l| l.port)
        .collect();
    assert!(
        mine.contains(&rig.server.addr().port()) && mine.contains(&local),
        "{mine:?}"
    );
    assert!(
        !mine.contains(&p.port),
        "this process (the daemon) listens on the forwarded port {}: {mine:?}",
        p.port
    );
    assert_eq!(
        rig.server.open_streams(&device),
        0,
        "the streams of the finished requests are closed"
    );
}

#[test]
fn when_the_process_exits_the_allow_and_the_forward_fall() {
    let mut p = Proc607::start();
    let (rig, device, mut c, local) = forwarded(&p);
    assert!(c.get(local).contains(BODY));
    // A connection held open through the forward.
    let held = TcpStream::connect((Ipv4Addr::LOCALHOST, local)).unwrap();
    held.set_read_timeout(Some(TICK)).unwrap();
    c.until("the held connection to be attached", |c| {
        c.fwds[0].connections() == 1 && rig.server.open_streams(&device) == 1
    });
    assert!(rig.ports.is_allowed(&device, p.port));
    p.kill();
    c.until("the allow to end", |_| {
        !rig.ports.is_allowed(&device, p.port)
    });
    c.until("the held connection to be dropped", |c| {
        c.fwds[0].connections() == 0
    });
    let e = c
        .ask(Command::OpenStream {
            port: p.port,
            kind: None,
        })
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden, "{e}");
    let ended = rig
        .audit()
        .into_iter()
        .find(|l| l.kind == "forward_end")
        .expect("the end is audited");
    assert_eq!(ended.device_id.as_deref(), Some(device.as_str()));
    assert!(
        ended
            .target
            .unwrap()
            .contains(&format!("port:{}:ports_607", p.port))
    );
    drop(held);
}

#[test]
fn revoking_the_device_ends_its_allow_and_its_forward() {
    let p = Proc607::start();
    let (rig, device, mut c, local) = forwarded(&p);
    assert!(c.get(local).contains(BODY));
    rig.auth.revoke(&device, &Actor::Host).unwrap();
    c.until("the connection to close", |c| c.closed.is_some());
    assert_eq!(
        c.closed.as_ref().map(|(code, _)| *code),
        Some(CloseCode::Policy)
    );
    let end = Instant::now() + WAIT;
    while rig.ports.is_allowed(&device, p.port) {
        assert!(Instant::now() < end, "the allow outlived the device");
        std::thread::sleep(TICK);
    }
    let mut ends = rig.audit().into_iter().filter(|l| l.kind == "forward_end");
    assert!(
        ends.any(|l| l.device_id.as_deref() == Some(device.as_str())
            && l.target.as_deref().is_some_and(|t| t.contains("revoked"))),
        "{:?}",
        rig.audit()
    );
    // The device cannot come back with its token.
    let tcp = TcpStream::connect(rig.server.addr()).unwrap();
    assert!(
        tungstenite::client(
            format!("ws://{}/v1", rig.server.addr())
                .into_client_request()
                .unwrap(),
            tcp
        )
        .is_err()
    );
}

#[test]
fn stopping_the_forward_closes_its_streams_and_allows_no_new_ones() {
    let p = Proc607::start();
    let (rig, device, mut c, local) = forwarded(&p);
    assert!(c.get(local).contains(BODY));
    let held = TcpStream::connect((Ipv4Addr::LOCALHOST, local)).unwrap();
    c.until("the held connection to be accepted", |c| {
        c.fwds[0].connections() == 1
    });
    c.until("its stream to open", |_| {
        rig.server.open_streams(&device) == 1
    });
    assert!(matches!(
        c.ask(Command::UnforwardPort { port: p.port }),
        Ok(Reply::Ack)
    ));
    c.until("the stream to close", |c| {
        c.closes()
            .iter()
            .any(|(_, r)| r.as_deref() == Some("forward_stopped"))
    });
    c.until("the local connection to go", |c| {
        c.fwds[0].connections() == 0
    });
    assert!(!rig.ports.is_allowed(&device, p.port));
    assert_eq!(
        c.ask(Command::OpenStream {
            port: p.port,
            kind: None
        })
        .unwrap_err()
        .code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        c.ask(Command::UnforwardPort { port: p.port })
            .unwrap_err()
            .code,
        ErrorCode::NotFound,
        "nothing left to stop"
    );
    assert!(rig.audit().iter().any(|l| l.kind == "unforward_port"
        && l.result == "ok"
        && l.target.as_deref().is_some_and(|t| t.contains("stopped"))));
    drop(held);
}

#[test]
fn a_downgrade_to_read_ends_the_allow() {
    let p = Proc607::start();
    let (rig, device, mut c, _) = forwarded(&p);
    assert!(rig.ports.is_allowed(&device, p.port));
    rig.auth.grant(&device, "read", &Actor::Host).unwrap();
    c.until("the allow to end", |_| {
        !rig.ports.is_allowed(&device, p.port)
    });
}

#[test]
fn the_client_takes_another_port_when_the_remote_number_is_taken_and_binds_127_0_0_1_only() {
    // Held on 127.0.0.1:0 by this test, so the number is the OS's and nothing is released before the bind under test.
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let f = Forward::bind(port, None).unwrap();
    assert_ne!(f.local_port(), port);
    assert_eq!(
        f.local_addr(),
        SocketAddr::from((Ipv4Addr::LOCALHOST, f.local_port()))
    );
}

/// The terminal roots (`ports::shells`, half of the production `moe_started`; the holders are left out because this test itself may run
/// under a session's holder, which would claim everything) include the shell of an open terminal stream: a server its shell starts is offered, with no
/// session, and the port of a process outside every tree is not.
#[test]
#[cfg(unix)] // the terminal runs sh
fn the_port_of_a_child_of_a_terminals_shell_is_offered_and_one_from_outside_is_not() {
    let outside = Proc607::start();
    let dir = std::env::temp_dir().join(format!("moe-607-term-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    // The shell runs the fake server as a command that is not its last (`; :`), so the shell forks and the listener is a child of the
    // shell, not the shell itself. It is not a background job on purpose: dash (`sh` on Debian and Ubuntu, the Linux runner) gives a
    // background job /dev/null as stdin before it applies `<&0`, so the listener read end of input and left at once; bash does not.
    let script = r#""$EXE" child_listener --exact --nocapture --test-threads=1 >/dev/null; :"#.to_string();
    let env = [("EXE".to_string(), exe), ("MOE_607_CHILD".to_string(), "1".to_string()), ("HOME".to_string(), dir.to_string_lossy().into_owned())];
    let term = moe_daemon::term_stream::open_with(std::slice::from_ref(&dir), "sh", &["-c".to_string(), script], &env).expect("a terminal opens");
    let ports = Ports::new(moe_daemon::ports::shells(), Duration::from_millis(50));
    let end = Instant::now() + WAIT;
    let offer = loop {
        let (offers, _) = ports.refresh(true);
        if let Some(o) = offers.into_iter().find(|o| o.process.starts_with("ports_607")) {
            break o;
        }
        assert!(Instant::now() < end, "the terminal's child was never offered");
        std::thread::sleep(TICK);
    };
    assert_eq!(offer.session, None, "a terminal's port has no session: {offer:?}");
    assert_ne!(offer.port, outside.port);
    assert!(ports.refresh(true).0.iter().all(|o| o.port != outside.port), "the outside process was offered");
    // Closing the terminal kills its tree: the shell is no longer a root and the offer goes.
    drop(term);
    let end = Instant::now() + WAIT;
    while ports.refresh(true).0.iter().any(|o| o.port == offer.port) {
        assert!(Instant::now() < end, "the offer outlived the terminal");
        std::thread::sleep(TICK);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
