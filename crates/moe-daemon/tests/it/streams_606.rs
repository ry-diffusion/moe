//! Card #606 (ADR 0078): the stream multiplexer over a real WebSocket, with the client half (`moe_proto::mux::ClientMux`) driving it.
//!
//! The stores are in memory and nothing touches the user's HOME. The auth clock is moved by hand (never), and every wait has a ceiling:
//! a socket read with a short timeout inside a loop that gives up after `WAIT`, never a bare sleep.

use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use moe_daemon::auth::{Actor, Auth, AuthConfig, Clock};
use moe_daemon::net::{self, Config, Role, Server};
use moe_daemon::policy::Scope;
use moe_daemon::streams::{MAX_STRAY_FRAMES, StreamsConfig};
use moe_host::hub::Hub;
use moe_proto::mux::{ClientMux, DEFAULT_CREDIT_WINDOW, MAX_STREAM_CHUNK, Out};
use moe_proto::wire::{Frame, StreamFrame};
use moe_proto::{ClientKind, Command, CommandFrame, Envelope, ErrorCode, Event, Hello, HelloFrame, PROTOCOL, ProtoError, ProtoVersion, Reply, RequestId, WelcomeFrame};
use tungstenite::client::IntoClientRequest as _;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Message, WebSocket};

const WAIT: Duration = Duration::from_secs(15);
const TICK: Duration = Duration::from_millis(50);

struct Rig {
    server: Server,
    auth: Arc<Auth>,
}

impl Rig {
    fn new() -> Self {
        Self::with(StreamsConfig::default(), AuthConfig::default())
    }

    fn with(streams: StreamsConfig, auth_cfg: AuthConfig) -> Self {
        let now = Arc::new(AtomicU64::new(1_800_000_000_000));
        let clock: Clock = Arc::new(move || now.load(Ordering::SeqCst));
        let auth = Auth::new(moe_db::Db::memory().unwrap(), clock, auth_cfg, None);
        let mut cfg = Config::new(auth.clone(), Role::Main);
        cfg.streams = streams;
        let server = net::start(Hub::default(), 0, cfg).expect("the listener binds");
        Self { server, auth }
    }

    /// A paired device: its id and token.
    fn pair(&self, scope: Scope, name: &str) -> (String, String) {
        let (code, _) = self.auth.issue_code(scope).unwrap();
        let p = self.auth.pair(IpAddr::V4(Ipv4Addr::LOCALHOST), code.expose(), name).unwrap();
        (p.device_id, p.token.expose().to_string())
    }

    fn connect(&self, token: &str) -> Conn {
        let tcp = TcpStream::connect(self.server.addr()).unwrap();
        // A long wait for the upgrade (a loaded machine is slow); the short tick comes after it.
        tcp.set_read_timeout(Some(WAIT)).unwrap();
        let mut req = format!("ws://{}/v1", self.server.addr()).into_client_request().unwrap();
        req.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
        let (ws, _) = tungstenite::client(req, tcp).expect("upgrade on /v1");
        ws.get_ref().set_read_timeout(Some(TICK)).unwrap();
        let mut c = Conn { ws, mux: ClientMux::default(), next_id: 1, log: Vec::new(), closed: None };
        c.send(HelloFrame { hello: Hello { protocol: ProtoVersion(1), client: ClientKind::Desktop, resume_from: None } }.to_wire().unwrap());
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
        self.send(CommandFrame { v: PROTOCOL, id, command }.to_wire().unwrap());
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
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => None,
            Err(_) => {
                self.closed.get_or_insert((CloseCode::Abnormal, "gone".into()));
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
                assert!(done(self), "the connection closed ({:?}) while waiting for {what}", self.closed);
                return;
            }
            self.read_one();
        }
    }

    /// For `d`, read and send, doing nothing else (to show that something does *not* happen).
    fn settle(&mut self, d: Duration) {
        let end = Instant::now() + d;
        while Instant::now() < end && self.closed.is_none() {
            self.flush();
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
                    Event::Error { id: Some(i), error } if *i == id => found = Some(Err(error.clone())),
                    _ => {}
                }
                at += 1;
            }
            found.is_some()
        });
        found.unwrap()
    }

    fn open(&mut self, kind: &str) -> Result<u32, ProtoError> {
        let id = self.command(Command::OpenStream { port: 0, kind: Some(kind.into()) });
        match self.reply_to(id)? {
            Reply::StreamOpened(o) => {
                self.mux.opened(o.stream, o.window);
                self.flush();
                Ok(o.stream)
            }
            other => panic!("expected stream_opened, got {other:?}"),
        }
    }

    /// Writes all of `data` on `stream` and reads the same number of bytes back.
    fn echo(&mut self, stream: u32, data: &[u8]) -> Vec<u8> {
        let (mut sent, mut back) = (0, Vec::new());
        self.until("the echo", |c| {
            if sent < data.len() {
                sent += c.mux.write(stream, &data[sent..]).unwrap();
            }
            back.extend(c.mux.read(stream, usize::MAX));
            c.flush();
            back.len() >= data.len()
        });
        back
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

fn pattern(n: usize, salt: u8) -> Vec<u8> {
    (0..n).map(|i| u8::try_from(i % 251).unwrap().wrapping_add(salt)).collect()
}

#[test]
fn several_streams_share_one_socket_and_each_gets_its_own_bytes_back() {
    let rig = Rig::new();
    let (_, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let streams: Vec<u32> = (0..3).map(|_| c.open("echo").unwrap()).collect();
    assert_eq!(streams.len(), 3);
    assert!(streams.windows(2).all(|w| w[0] != w[1]), "ids are distinct: {streams:?}");
    // More than a chunk and more than half a window, so frames split and credit comes back while the bytes flow.
    for (i, &s) in streams.iter().enumerate() {
        let data = pattern(2 * DEFAULT_CREDIT_WINDOW as usize + 123, u8::try_from(i).unwrap());
        // Interleave: the next stream's bytes are queued before this one's came back.
        assert_eq!(c.echo(s, &data), data, "stream {s} got other bytes back");
    }
    let (a, b) = (pattern(40_000, 1), pattern(40_000, 2));
    let (mut sent_a, mut sent_b, mut back_a, mut back_b) = (0, 0, Vec::new(), Vec::new());
    c.until("both echoes", |c| {
        sent_a += c.mux.write(streams[0], &a[sent_a..]).unwrap();
        sent_b += c.mux.write(streams[1], &b[sent_b..]).unwrap();
        back_a.extend(c.mux.read(streams[0], usize::MAX));
        back_b.extend(c.mux.read(streams[1], usize::MAX));
        back_a.len() >= a.len() && back_b.len() >= b.len()
    });
    assert_eq!((back_a, back_b), (a, b), "two streams at once do not mix");
    assert!(c.errors().is_empty(), "{:?}", c.errors());
}

#[test]
fn a_stream_frame_is_raw_bytes_with_a_nine_byte_header() {
    let rig = Rig::new();
    let (_, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let s = c.open("echo").unwrap();
    c.command(Command::StreamCredit { stream: s, bytes: 1000 });
    let payload = vec![0, 1, 2, 250, 251, 252, 255, b'\n'];
    c.send(StreamFrame { stream: s, seq: 0, data: payload.clone() }.encode());
    let end = Instant::now() + WAIT;
    loop {
        assert!(Instant::now() < end, "no stream frame came back");
        match c.ws.read() {
            Ok(Message::Binary(b)) if b[0] == 0x02 => {
                assert_eq!(b.len(), moe_proto::wire::STREAM_HEADER + payload.len(), "no encoding of the payload");
                let Ok(Frame::Stream(f)) = Frame::parse(&b) else { panic!("not a stream frame") };
                assert_eq!((f.stream, f.seq, f.data), (s, 0, payload));
                return;
            }
            _ => {}
        }
    }
}

#[test]
fn credit_holds_a_slow_reader_and_the_other_streams_and_the_command_channel_go_on() {
    let rig = Rig::new();
    let (_, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let slow = c.open("firehose").unwrap();
    let other = c.open("echo").unwrap();
    let window = DEFAULT_CREDIT_WINDOW as usize;

    // The firehose has no end. Its bytes stop at one window because the application does not read them.
    c.until("the slow stream's window to fill", |c| c.mux.readable(slow) >= window);
    c.settle(Duration::from_millis(400));
    assert_eq!(c.mux.readable(slow), window, "one window is buffered and no more: the credit holds it");
    assert!(c.errors().is_empty(), "the daemon never sent past its credit: {:?}", c.errors());

    // While it is held, another stream moves a lot of data and a command is answered.
    let data = pattern(5 * window, 9);
    assert_eq!(c.echo(other, &data), data);
    let id = c.command(Command::ListDevices);
    assert!(matches!(c.reply_to(id), Ok(Reply::Devices(_))), "the command channel is not held up by the slow stream");
    assert_eq!(c.mux.readable(slow), window, "still held");

    // Reading is what lets it go on.
    let got = c.mux.read(slow, window);
    assert_eq!(got.len(), window);
    assert!(got.iter().enumerate().all(|(i, b)| usize::from(*b) == i % 256), "the stream's bytes are in order");
    c.until("more bytes after reading", |c| c.mux.readable(slow) > 0);
}

#[test]
fn the_cap_refuses_the_excess_with_a_typed_error_and_closing_frees_a_place() {
    let rig = Rig::with(StreamsConfig { max_per_device: 3, ..StreamsConfig::default() }, AuthConfig::default());
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let ids: Vec<u32> = (0..3).map(|_| c.open("echo").unwrap()).collect();
    assert_eq!(rig.server.open_streams(&device), 3);
    assert_eq!(c.open("echo").unwrap_err().code, ErrorCode::Busy);
    // The cap is per device, not per connection: a second connection of the same device shares it.
    let mut c2 = rig.connect(&token);
    assert_eq!(c2.open("echo").unwrap_err().code, ErrorCode::Busy);
    // Another device has its own.
    let (_, other_token) = rig.pair(Scope::Control, "tablet");
    assert!(rig.connect(&other_token).open("echo").is_ok());

    c.mux.close(ids[0]);
    c.flush();
    let end = Instant::now() + WAIT;
    while rig.server.open_streams(&device) > 2 {
        assert!(Instant::now() < end, "the close did not free the place");
        c.read_one();
    }
    assert!(c.open("echo").is_ok());
    assert!(rig.auth.audit_lines(50).iter().any(|l| l.kind == "open_stream" && (l.result == "error" || l.result == "denied")), "the refused open is audited");
}

#[test]
fn a_revoked_device_loses_every_stream_at_once() {
    let rig = Rig::new();
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    for _ in 0..3 {
        c.open("echo").unwrap();
    }
    assert_eq!(rig.server.open_streams(&device), 3);
    rig.auth.revoke(&device, &Actor::Host).unwrap();
    c.until("the socket to close", |c| c.closed.is_some());
    assert_eq!(c.closed.as_ref().map(|(code, why)| (*code, why.as_str())), Some((CloseCode::Policy, "revoked")));
    let end = Instant::now() + WAIT;
    while rig.server.open_streams(&device) > 0 {
        assert!(Instant::now() < end, "the streams outlived the revoke");
        std::thread::yield_now();
    }
    // The token no longer opens a socket.
    let tcp = TcpStream::connect(rig.server.addr()).unwrap();
    let mut req = format!("ws://{}/v1", rig.server.addr()).into_client_request().unwrap();
    req.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
    assert!(tungstenite::client(req, tcp).is_err());
}

#[test]
fn a_read_device_is_refused_a_stream_that_needs_control_and_may_open_one_that_needs_read() {
    let rig = Rig::new();
    let (_, token) = rig.pair(Scope::Read, "watcher");
    let mut c = rig.connect(&token);
    let e = c.open("echo-control").unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden, "{e}");
    assert!(e.message.contains("control"), "{e}");
    // A port forward has no kind and is control.
    let id = c.command(Command::OpenStream { port: 3000, kind: None });
    assert_eq!(c.reply_to(id).unwrap_err().code, ErrorCode::Forbidden);
    let s = c.open("echo").expect("a read kind is open to a read device");
    let data = pattern(1000, 3);
    assert_eq!(c.echo(s, &data), data);
    let audit = rig.auth.audit_lines(50);
    assert!(audit.iter().any(|l| l.kind == "open_stream" && l.result == "denied" && l.target.as_deref() == Some("stream:echo-control")), "the refusal is audited: {audit:?}");
}

#[test]
fn a_downgrade_closes_the_control_streams_on_the_next_frame_not_only_at_connect() {
    let rig = Rig::with(StreamsConfig::default(), AuthConfig::default());
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let control = c.open("echo-control").unwrap();
    let read = c.open("echo").unwrap();
    let data = pattern(500, 1);
    assert_eq!(c.echo(control, &data), data);
    rig.auth.grant(&device, "read", &Actor::Host).unwrap();
    // The very next frame of the control stream is refused and closes it (the periodic check might come first: either closes it).
    c.mux.write(control, b"more").unwrap();
    c.until("the control stream to close", |c| c.closes().iter().any(|(s, r)| *s == control && r.as_deref() == Some("forbidden")));
    assert!(c.errors().iter().all(|e| e.code == ErrorCode::Forbidden || e.code == ErrorCode::NotFound), "{:?}", c.errors());
    assert_eq!(rig.server.open_streams(&device), 1, "only the read stream is left");
    assert_eq!(c.echo(read, &data), data, "the read stream goes on");
}

#[test]
fn frames_that_break_the_rules_close_their_stream_and_unknown_ids_are_refused_then_cut_off() {
    let rig = Rig::new();
    let (device, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let s = c.open("echo").unwrap();

    // Too big a frame, on credit that would cover it.
    c.send(StreamFrame { stream: s, seq: 0, data: vec![0; MAX_STREAM_CHUNK + 1] }.encode());
    c.until("the close", |c| c.closes().iter().any(|(id, r)| *id == s && r.as_deref() == Some("frame_too_large")));
    assert_eq!(rig.server.open_streams(&device), 0);

    // More than the window, in frames that are each fine (the firehose never consumes input, so no credit comes back).
    let s = c.open("firehose").unwrap();
    for seq in 0..5 {
        c.send(StreamFrame { stream: s, seq, data: vec![1; MAX_STREAM_CHUNK] }.encode());
    }
    c.until("the overrun close", |c| c.closes().iter().any(|(id, r)| *id == s && r.as_deref() == Some("credit_exceeded")));

    // A frame for a stream nobody opened: refused, counted; the connection is cut when it goes on.
    c.send(StreamFrame { stream: 9999, seq: 0, data: vec![1] }.encode());
    c.until("a refusal", |c| c.errors().iter().any(|e| e.code == ErrorCode::NotFound));
    for _ in 0..=MAX_STRAY_FRAMES {
        c.send(StreamFrame { stream: 9999, seq: 0, data: vec![1] }.encode());
    }
    c.until("the connection to be cut", |c| c.closed.is_some());
    assert_eq!(c.closed.as_ref().map(|(code, why)| (*code, why.as_str())), Some((CloseCode::Policy, "too_many_unknown_streams")));
    assert_eq!(rig.server.open_streams(&device), 0);
}

#[test]
fn stream_frames_are_rate_limited_per_device_and_the_stream_that_hits_it_is_closed() {
    let rig = Rig::with(StreamsConfig::default(), AuthConfig { stream_burst: 5, stream_frames_per_sec: 1, ..AuthConfig::default() });
    let (_, token) = rig.pair(Scope::Control, "laptop");
    let mut c = rig.connect(&token);
    let s = c.open("echo").unwrap();
    // The credit grant and the frames draw on the same bucket of 5, and the clock does not move.
    for seq in 0..10 {
        c.send(StreamFrame { stream: s, seq, data: vec![1; 10] }.encode());
    }
    c.until("the rate limit", |c| c.closes().iter().any(|(id, r)| *id == s && r.as_deref() == Some("rate_limited")));
    assert!(c.errors().iter().any(|e| e.code == ErrorCode::RateLimited));
}
