//! Card #488 (ADR 0063): protocol v1 over a real WebSocket, against the daemon's server and a hub with a fake host behind it.
//!
//! The server is a client of the same `Hub` the desktop uses, so these tests play the Host's part by hand (take the command, reply, record a
//! session change) and check what crosses the socket: the handshake, `seq`, the ring behind `resume_from`, `Resync`, streams. The Host's
//! own answers (a `Send` that appends an item) are tested in `moe-host` against a fake agent. Nothing here touches a database or the user's
//! HOME. A test waits on the hub's wake-up channel or on a socket read with a timeout, never on a sleep.

// The refusal of an upgrade is tungstenite's own, large error type; the helpers here only hand it to `status`.
#![allow(clippy::result_large_err)]

use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use moe_daemon::auth::{Auth, AuthConfig, Clock};
use moe_daemon::net::{self, Config, Role, Server};
use moe_daemon::policy::Scope;
use moe_proto::pair::{PairFrame, PairRequest, PairedFrame};
use tungstenite::client::IntoClientRequest as _;
use moe_host::hub::Hub;
use moe_proto::wire::StreamFrame;
use moe_proto::{ClientKind, Command, CommandFrame, Delivered, Envelope, ErrorCode, Event, Hello, HelloFrame, PROTOCOL, ProtoVersion, Reply, RequestId, WelcomeFrame};
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Message, WebSocket};

const WAIT: Duration = Duration::from_secs(20);

/// A daemon's network server over a bare hub. `woken` fires each time a client queued a command for the host.
struct Rig {
    hub: Hub,
    server: Server,
    woken: Receiver<()>,
    auth: Arc<Auth>,
    /// The token of the control device every rig pairs first.
    token: String,
    /// The auth's clock, moved by hand.
    now: Arc<AtomicU64>,
}

type Refused = tungstenite::HandshakeError<tungstenite::ClientHandshake<TcpStream>>;

fn status(e: &Refused) -> u16 {
    match e {
        tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r)) => r.status().as_u16(),
        other => panic!("expected an HTTP refusal, got {other:?}"),
    }
}

impl Rig {
    fn new(ring: usize) -> Self {
        Self::with(ring, AuthConfig::default())
    }

    /// A paired device of `scope`: its token.
    fn pair(&self, scope: Scope, name: &str) -> String {
        let (code, _) = self.auth.issue_code(scope).unwrap();
        self.auth.pair(IpAddr::V4(Ipv4Addr::LOCALHOST), code.expose(), name).unwrap().token.expose().to_string()
    }

    fn with(ring: usize, cfg: AuthConfig) -> Self {
        let now = Arc::new(AtomicU64::new(1_800_000_000_000));
        let n = now.clone();
        let clock: Clock = Arc::new(move || n.load(Ordering::SeqCst));
        let auth = Auth::new(moe_db::Db::memory().unwrap(), clock, cfg, None);
        let hub = Hub::default();
        let (tx, woken) = channel();
        hub.set_waker(move || {
            let _ = tx.send(());
        });
        let mut cfg = Config::new(auth.clone(), Role::Main);
        cfg.ring = ring;
        cfg.project_roots = Some(Arc::new(|| vec!["/projects/app".into()]));
        let server = net::start(hub.clone(), 0, cfg).expect("the listener binds");
        let mut rig = Self { hub, server, woken, auth, token: String::new(), now };
        rig.token = rig.pair(Scope::Control, "first");
        rig
    }

    fn connect(&self) -> Client {
        self.try_connect("/v1", Some(&self.token)).expect("upgrade on /v1")
    }

    fn connect_as(&self, token: &str) -> Client {
        self.try_connect("/v1", Some(token)).expect("upgrade on /v1")
    }

    /// An upgrade to `path` on this rig's server, with a bearer token or none.
    fn try_connect(&self, path: &str, token: Option<&str>) -> Result<Client, Refused> {
        let tcp = TcpStream::connect(self.server.addr()).unwrap();
        tcp.set_read_timeout(Some(WAIT)).unwrap();
        let mut req = format!("ws://{}{path}", self.server.addr()).into_client_request().unwrap();
        if let Some(t) = token {
            req.headers_mut().insert("Authorization", format!("Bearer {t}").parse().unwrap());
        }
        tungstenite::client(req, tcp).map(|(ws, _)| Client { ws })
    }

    /// The host's side of one command: waits for it, answers it with `reply`.
    fn answer(&self, reply: Reply) {
        loop {
            // Several wake-ups may be queued (retain_events, attach); the command is what counts.
            self.woken.recv_timeout(WAIT).expect("a command reached the host");
            let cmds = self.hub.take_commands();
            if let Some((cid, id, _)) = cmds.into_iter().next() {
                self.hub.reply(cid, id, Ok(reply), 1);
                return;
            }
        }
    }

    /// Records `n` appended items in the session followers' stream, as the host's diff does.
    fn append(&self, from_index: usize, n: usize) {
        self.hub.diff_sessions(1, |_| (from_index..from_index + n).map(|index| Event::ItemAppended { session_id: "s".into(), index, item: item(index) }).collect());
    }
}

fn item(index: usize) -> moe_proto::Item {
    moe_proto::Item::User { text: format!("message {index}"), images: vec![], files: vec![], at: 0, system: None }
}

struct Client {
    ws: WebSocket<TcpStream>,
}

impl Client {
    fn send(&mut self, bytes: Vec<u8>) {
        self.ws.send(Message::Binary(bytes.into())).unwrap();
    }

    fn hello(&mut self, protocol: u32, resume_from: Option<u64>) {
        let frame = HelloFrame { hello: Hello { protocol: ProtoVersion(protocol), client: ClientKind::Desktop, resume_from } };
        self.send(frame.to_wire().unwrap());
    }

    fn command(&mut self, id: u64, command: Command) {
        self.send(CommandFrame { v: PROTOCOL, id: RequestId(id), command }.to_wire().unwrap());
    }

    fn binary(&mut self) -> Vec<u8> {
        loop {
            match self.ws.read().expect("a frame arrives") {
                Message::Binary(b) => return b.to_vec(),
                Message::Ping(_) | Message::Pong(_) => {}
                other => panic!("expected a binary frame, got {other:?}"),
            }
        }
    }

    fn welcome(&mut self) -> WelcomeFrame {
        WelcomeFrame::from_wire(&self.binary()).expect("a welcome")
    }

    fn envelope(&mut self) -> Envelope {
        Envelope::from_wire(&self.binary()).expect("an envelope")
    }
}

#[test]
fn handshake_welcomes_a_client_of_this_version() {
    let rig = Rig::new(16);
    let mut c = rig.connect();
    c.hello(1, None);
    let w = c.welcome().welcome;
    assert_eq!((w.protocol_min, w.protocol_max, w.head_seq), (PROTOCOL, PROTOCOL, 0));
}

#[test]
fn an_incompatible_handshake_is_refused_with_a_typed_error_and_the_connection_closes() {
    let rig = Rig::new(16);
    for asked in [0, 2, 99] {
        let mut c = rig.connect();
        c.hello(asked, None);
        let env = c.envelope();
        let Event::Error { id: None, error } = env.event else { panic!("expected an error, got {:?}", env.event) };
        assert_eq!(error.code, ErrorCode::UnsupportedProtocol, "protocol {asked}");
        assert!(error.message.contains("1..=1"), "the message says what is served: {}", error.message);
        match c.ws.read().expect("a close frame") {
            Message::Close(Some(frame)) => assert_eq!((frame.code, frame.reason.as_str()), (CloseCode::Policy, "unsupported_protocol")),
            other => panic!("expected the connection to close, got {other:?}"),
        }
    }
}

#[test]
fn a_text_frame_or_a_stream_before_hello_is_refused() {
    let rig = Rig::new(16);
    let mut c = rig.connect();
    c.ws.send(Message::text("{\"hello\":{}}")).unwrap();
    let Event::Error { error, .. } = c.envelope().event else { panic!("expected an error") };
    assert_eq!(error.code, ErrorCode::BadRequest);
    assert!(matches!(c.ws.read(), Ok(Message::Close(_))));

    let mut c = rig.connect();
    c.send(StreamFrame { stream: 1, seq: 0, data: vec![1] }.encode());
    let Event::Error { error, .. } = c.envelope().event else { panic!("expected an error") };
    assert_eq!(error.code, ErrorCode::BadRequest);
}

#[test]
fn only_the_v1_path_upgrades() {
    let rig = Rig::new(16);
    assert_eq!(status(&rig.try_connect("/v2", Some(&rig.token)).err().unwrap()), 404);
}

#[test]
fn a_command_gets_its_answer_under_the_clients_own_id_and_the_session_change_follows() {
    let rig = Rig::new(16);
    let mut c = rig.connect();
    c.hello(1, None);
    c.welcome();
    c.command(7, Command::Send { session_id: "s".into(), message: "hello".into(), priority: None, images: vec![], files: vec![], uploads: vec![] });
    rig.answer(Delivered { delivery: "sent".into(), message: "sent".into() }.into());
    rig.append(0, 1);

    let reply = c.envelope();
    assert_eq!(reply.v, PROTOCOL);
    assert!(matches!(reply.event, Event::Reply { id: RequestId(7), reply: Reply::Delivered(_) }), "{:?}", reply.event);
    let appended = c.envelope();
    assert!(appended.seq > reply.seq, "seq grows");
    assert!(matches!(&appended.event, Event::ItemAppended { session_id, index: 0, .. } if session_id == "s"), "{:?}", appended.event);
}

#[test]
fn a_command_the_server_cannot_read_is_a_typed_error_with_its_id() {
    let rig = Rig::new(16);
    let mut c = rig.connect();
    c.hello(1, None);
    c.welcome();
    // An unknown command type, hand-built, with an id.
    let mut bytes = vec![moe_proto::wire::KIND_MESSAGE];
    bytes.extend(rmp_serde::to_vec_named(&serde_json::json!({"v": 1, "id": "c-3", "type": "teleport", "data": {}})).unwrap());
    c.send(bytes);
    let Event::Error { id, error } = c.envelope().event else { panic!("expected an error") };
    assert_eq!((id, error.code), (Some(RequestId(3)), ErrorCode::UnknownCommand));
    // A frame of another protocol version on a v1 connection.
    c.send(CommandFrame { v: ProtoVersion(2), id: RequestId(4), command: Command::Ping }.to_wire().unwrap());
    let Event::Error { id, error } = c.envelope().event else { panic!("expected an error") };
    assert_eq!((id, error.code), (Some(RequestId(4)), ErrorCode::UnsupportedProtocol));
}

#[test]
fn resume_inside_the_buffer_replays_what_was_missed_in_order() {
    let rig = Rig::new(16);
    let mut first = rig.connect();
    first.hello(1, None);
    first.welcome();
    rig.append(0, 3);
    let seen: Vec<u64> = (0..3).map(|_| first.envelope().seq).collect();
    assert_eq!(seen, [1, 2, 3]);
    drop(first);
    // Two more events while nobody is connected: the ring kept them.
    rig.append(3, 2);

    let mut second = rig.connect();
    second.hello(1, Some(3));
    let w = second.welcome().welcome;
    assert_eq!(w.head_seq, 5);
    let replay = [second.envelope(), second.envelope()];
    assert_eq!(replay.iter().map(|e| e.seq).collect::<Vec<_>>(), [4, 5]);
    assert!(matches!(&replay[1].event, Event::ItemAppended { index: 4, .. }));

    // Nothing missed: nothing replayed, and the next event is the next seq.
    let mut third = rig.connect();
    third.hello(1, Some(5));
    assert_eq!(third.welcome().welcome.head_seq, 5);
    rig.append(5, 1);
    assert_eq!(third.envelope().seq, 6);
}

#[test]
fn resume_outside_the_buffer_is_a_resync() {
    let rig = Rig::new(2);
    rig.append(0, 5);
    let mut c = rig.connect();
    c.hello(1, Some(1));
    let w = c.welcome().welcome;
    assert_eq!(w.head_seq, 5);
    let env = c.envelope();
    assert!(matches!(env.event, Event::Resync { head_seq: 5 }), "{:?}", env.event);
    // The resync is in the sequence, and the stream goes on after it.
    assert_eq!(env.seq, 6);
    rig.append(5, 1);
    assert_eq!(c.envelope().seq, 7);

    // A resume point from another run of the daemon (ahead of this one) is a resync too.
    let mut ahead = rig.connect();
    ahead.hello(1, Some(1_000));
    ahead.welcome();
    assert!(matches!(ahead.envelope().event, Event::Resync { .. }));
}

#[test]
fn the_listener_is_on_127_0_0_1_and_no_other_address_is_accepted() {
    let rig = Rig::new(16);
    assert_eq!(rig.server.addr().ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
    for bad in ["0.0.0.0:0", "192.168.0.10:7000", "[::]:0", "[::1]:0", "8.8.8.8:80", "127.0.0.2:0"] {
        let addr = bad.parse().unwrap();
        assert!(matches!(net::ensure_loopback(addr), Err(net::BindError::NotLoopback(a)) if a == addr), "{bad} must be refused");
    }
    assert!(net::ensure_loopback("127.0.0.1:0".parse().unwrap()).is_ok());
}

// ---- card #489: authentication, scopes, limits, revoke, audit, pairing -------------------------------------------------------------

const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

impl Client {
    /// The next frame, whatever it is, until the connection ends: `true` when the server closed it.
    fn closed(&mut self) -> bool {
        loop {
            match self.ws.read() {
                Ok(Message::Close(_)) | Err(_) => return true,
                Ok(_) => {}
            }
        }
    }

    fn hello_welcome(&mut self) {
        self.hello(1, None);
        self.welcome();
    }
}

fn the_error(c: &mut Client) -> moe_proto::ProtoError {
    loop {
        if let Event::Error { error, .. } = c.envelope().event {
            return error;
        }
    }
}

fn send_cmd(text: &str) -> Command {
    Command::Send { session_id: "s".into(), message: text.into(), priority: None, images: vec![], files: vec![], uploads: vec![] }
}

/// The router test (ADR 0049 section 7.9): every row of `ROUTES` is refused without a token, except the pairing handshake, which the main
/// server does not serve at all; and the pairing server serves only the handshake. A route added without auth fails here.
#[test]
fn every_route_needs_auth_or_is_the_pairing_handshake() {
    let rig = Rig::new(16);
    // Open to the unauthenticated: the pairing handshake and the web bundle's static rows (ADR 0100, card #723; their own test is web_723.rs).
    let open: Vec<_> = net::ROUTES.iter().filter(|r| r.access != net::Access::Token).collect();
    let pairing: Vec<_> = open.iter().filter(|r| r.access == net::Access::PairingCode).collect();
    assert_eq!(pairing.len(), 1, "exactly one pairing route: {open:?}");
    assert_eq!(pairing[0].path, net::PAIR_PATH);
    // The browser's pairing page (card #543) is the second pairing row: served by `moe-daemon pair` only, it needs the code to do anything.
    let page: Vec<_> = open.iter().filter(|r| r.access == net::Access::PairingPage).collect();
    assert_eq!(page.len(), 1, "exactly one pairing page: {open:?}");
    assert_eq!(page[0].path, net::BROWSER_PAIR_PATH);
    assert!(open.iter().all(|r| matches!(r.access, net::Access::PairingCode | net::Access::PairingPage | net::Access::Static | net::Access::Ticket)), "an open route that is none of these: {open:?}");
    // The socket of a design's page (ADR 0196) has no token: its ticket is its credential (design_1312.rs). Without the page's origin it
    // is refused at once, with a token or not.
    let ticket: Vec<_> = open.iter().filter(|r| r.access == net::Access::Ticket).collect();
    assert_eq!(ticket.len(), 1, "exactly one ticket route: {open:?}");
    assert_eq!(ticket[0].path, moe_daemon::design::SOCKET_PATH);
    assert!(net::ROUTES.iter().any(|r| r.access == net::Access::Token), "the protocol route has a token");

    for route in net::ROUTES {
        // An hour later: this address guessed wrong too often for the next one otherwise.
        rig.now.fetch_add(3_600_000, Ordering::SeqCst);
        for token in [None, Some("not-a-token"), Some("A".repeat(43)).as_deref()] {
            let err = rig.try_connect(route.path, token).err().unwrap_or_else(|| panic!("{} upgraded without a valid token", route.path));
            let want = match route.access {
                net::Access::Token => 401,
                net::Access::Ticket => 403,
                _ => 404,
            };
            assert_eq!(status(&err), want, "{} with {token:?}", route.path);
        }
        // Even a valid token does not open the pairing route on the main server.
        if matches!(route.access, net::Access::PairingCode | net::Access::PairingPage) {
            assert_eq!(status(&rig.try_connect(route.path, Some(&rig.token)).err().unwrap()), 404);
        }
    }
    // A path outside the table, and a browser's request, are refused too.
    assert_eq!(status(&rig.try_connect("/", None).err().unwrap()), 404);
    assert_eq!(status(&rig.try_connect("/health", Some(&rig.token)).err().unwrap()), 404);
    let tcp = TcpStream::connect(rig.server.addr()).unwrap();
    let mut req = format!("ws://{}/v1", rig.server.addr()).into_client_request().unwrap();
    req.headers_mut().insert("Authorization", format!("Bearer {}", rig.token).parse().unwrap());
    req.headers_mut().insert("Origin", "https://evil.example".parse().unwrap());
    assert_eq!(status(&tungstenite::client(req, tcp).err().unwrap()), 403, "a browser's upgrade is refused even with a token");

    // The pairing server answers only its own route.
    let pairing = net::start(Hub::default(), 0, Config::new(rig.auth.clone(), Role::Pairing)).unwrap();
    for route in net::ROUTES {
        let tcp = TcpStream::connect(pairing.addr()).unwrap();
        let req = format!("ws://{}{}", pairing.addr(), route.path).into_client_request().unwrap();
        let r = tungstenite::client(req, tcp);
        assert_eq!(r.is_ok(), route.access == net::Access::PairingCode, "{}", route.path);
    }
}

#[test]
fn the_token_goes_in_the_upgrade_and_never_in_a_first_message() {
    let rig = Rig::new(16);
    // No header: refused before any message could be sent.
    assert_eq!(status(&rig.try_connect("/v1", None).err().unwrap()), 401);
    // A token inside the hello is not read at all: the upgrade is what authenticates.
    let tcp = TcpStream::connect(rig.server.addr()).unwrap();
    let url = format!("ws://{}/v1?token={}", rig.server.addr(), rig.token);
    assert_eq!(status(&tungstenite::client(url, tcp).err().unwrap()), 401, "a token in the URL does not count");
}

#[test]
fn a_wrong_token_is_refused_and_ten_failures_block_the_address_for_15_minutes() {
    let rig = Rig::new(16);
    for _ in 0..10 {
        assert_eq!(status(&rig.try_connect("/v1", Some(&"B".repeat(43))).err().unwrap()), 401);
    }
    // Blocked now: even the right token waits (429), and the refusal does not depend on whether the token is right.
    assert_eq!(status(&rig.try_connect("/v1", Some(&rig.token)).err().unwrap()), 429);
    assert_eq!(status(&rig.try_connect("/v1", Some(&"B".repeat(43))).err().unwrap()), 429);
    rig.now.fetch_add(15 * 60_000 + 1, Ordering::SeqCst);
    rig.connect().hello_welcome();
}

#[test]
fn a_read_device_cannot_send_control_commands_and_nobody_can_send_local_only_ones() {
    let rig = Rig::new(16);
    let read = rig.pair(Scope::Read, "watcher");
    let mut c = rig.connect_as(&read);
    c.hello_welcome();
    for (id, cmd) in [(1, send_cmd("run rm -rf")), (2, Command::TermOpen { session_id: None, cwd: None, title: None }), (3, Command::ForwardPort { port: 3000 }), (4, Command::Stop { session_id: "s".into(), end: None, reason: None, lane: None })] {
        c.command(id, cmd);
        let e = the_error(&mut c);
        assert_eq!(e.code, ErrorCode::Forbidden, "{e}");
        assert!(e.message.contains("read-only"), "{e}");
    }
    // A stream of a kind that needs control is refused to a read device (the multiplexer's own tests are in `streams_606.rs`).
    c.command(6, Command::OpenStream { port: 0, kind: Some("echo-control".into()) });
    assert_eq!(the_error(&mut c).code, ErrorCode::Forbidden);
    // A read command goes through to the host.
    c.command(5, Command::Ping);
    rig.answer(Reply::Pong);
    assert!(matches!(c.envelope().event, Event::Reply { id: RequestId(5), reply: Reply::Pong }));

    // Settings writes are local-only, with every scope.
    let mut boss = rig.connect();
    boss.hello_welcome();
    boss.command(9, Command::SetGate { on: false });
    let e = the_error(&mut boss);
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert!(e.message.contains("only on the host"), "{e}");
    // And a control device's command does reach the host.
    boss.command(10, send_cmd("hello"));
    rig.answer(Reply::Delivered(Delivered { delivery: "sent".into(), message: "ok".into() }));
    assert!(matches!(boss.envelope().event, Event::Reply { id: RequestId(10), .. }));
}

#[test]
#[cfg(unix)] // the projects and cwds are unix paths ("/projects/app" is not absolute on Windows)
fn a_remote_client_cannot_pick_a_free_working_directory() {
    let rig = Rig::new(16);
    let mut c = rig.connect();
    c.hello_welcome();
    let new_session = |cwd: &str| Command::NewSession { title: None, prompt: None, agent: None, cwd: cwd.into(), model: None, effort: None, perm_mode: None };
    for (i, cwd) in ["/etc", "/projects/app/../../etc", "relative", "/projects/application"].into_iter().enumerate() {
        c.command(i as u64 + 1, new_session(cwd));
        let e = the_error(&mut c);
        assert_eq!(e.code, ErrorCode::Forbidden, "{cwd}: {e}");
    }
    c.command(9, new_session("/projects/app/sub"));
    rig.answer(Reply::Ack);
    assert!(matches!(c.envelope().event, Event::Reply { id: RequestId(9), .. }), "a folder inside a project is fine");
}

#[test]
fn revoke_closes_the_open_connection_at_once() {
    let rig = Rig::new(16);
    let token = rig.pair(Scope::Control, "doomed");
    let mut doomed = rig.connect_as(&token);
    doomed.hello_welcome();
    let mut other = rig.connect();
    other.hello_welcome();
    rig.auth.revoke("doomed", &moe_daemon::auth::Actor::Host).unwrap();
    assert!(doomed.closed(), "the revoked device's socket is closed by the server");
    assert_eq!(status(&rig.try_connect("/v1", Some(&token)).err().unwrap()), 401, "and its token is dead");
    // The other device is not touched.
    other.command(1, Command::Ping);
    rig.answer(Reply::Pong);
    assert!(matches!(other.envelope().event, Event::Reply { .. }));
}

#[test]
fn a_device_can_revoke_another_but_cannot_grant_itself() {
    let rig = Rig::new(16);
    let read = rig.pair(Scope::Read, "reader");
    let mut victim = rig.connect_as(&read);
    victim.hello_welcome();
    let mut boss = rig.connect();
    boss.hello_welcome();
    boss.command(1, Command::ListDevices);
    let Event::Reply { reply: Reply::Devices(list), .. } = boss.envelope().event else { panic!("devices") };
    assert_eq!(list.devices.len(), 2);
    let reader = list.devices.iter().find(|d| d.scope == "read").unwrap().device_id.clone();
    let first = list.devices.iter().find(|d| d.scope == "control").unwrap().device_id.clone();
    boss.command(2, Command::GrantScope { device_id: first, scope: "control".into() });
    assert_eq!(the_error(&mut boss).code, ErrorCode::Forbidden, "no self-approval");
    // A read device cannot approve anything, itself included.
    victim.command(3, Command::GrantScope { device_id: reader.clone(), scope: "control".into() });
    assert_eq!(the_error(&mut victim).code, ErrorCode::Forbidden);
    assert_eq!(rig.auth.resolve("reader").unwrap().scope, Scope::Read);
    // A control device may promote another one, and revoke it.
    boss.command(4, Command::GrantScope { device_id: reader.clone(), scope: "control".into() });
    assert!(matches!(boss.envelope().event, Event::Reply { reply: Reply::Ack, .. }));
    assert_eq!(rig.auth.resolve("reader").unwrap().scope, Scope::Control);
    boss.command(5, Command::RevokeDevice { device_id: reader });
    assert!(matches!(boss.envelope().event, Event::Reply { reply: Reply::Ack, .. }));
    assert!(victim.closed());
}

#[test]
fn a_frame_over_1_mib_closes_the_connection() {
    let rig = Rig::new(16);
    let mut c = rig.connect();
    c.hello_welcome();
    let _ = c.ws.send(Message::Binary(vec![1u8; net::MAX_FRAME + 1].into()));
    assert!(c.closed());
    // The limit is on the frame, so a frame just under it is read (and refused as a bad command, not closed).
    let mut ok = rig.connect();
    ok.hello_welcome();
    let mut big = vec![1u8];
    big.extend(std::iter::repeat_n(0xc0, 1000));
    ok.send(big);
    assert_eq!(the_error(&mut ok).code, ErrorCode::BadRequest);
}

#[test]
fn a_device_has_at_most_four_connections() {
    let rig = Rig::new(16);
    let open: Vec<_> = (0..4).map(|_| rig.connect()).collect();
    assert_eq!(status(&rig.try_connect("/v1", Some(&rig.token)).err().unwrap()), 429);
    drop(open);
}

#[test]
fn commands_beyond_the_token_bucket_are_rate_limited() {
    let rig = Rig::with(16, AuthConfig { command_burst: 3, commands_per_sec: 1, ..AuthConfig::default() });
    let mut c = rig.connect();
    c.hello_welcome();
    for id in 1..=3 {
        c.command(id, Command::Ping);
        rig.answer(Reply::Pong);
        assert!(matches!(c.envelope().event, Event::Reply { .. }));
    }
    c.command(4, Command::Ping);
    assert_eq!(the_error(&mut c).code, ErrorCode::RateLimited);
}

#[test]
fn pairing_over_the_websocket_gives_a_token_and_a_code_works_once() {
    let rig = Rig::new(16);
    let pairing = net::start(Hub::default(), 0, Config::new(rig.auth.clone(), Role::Pairing)).unwrap();
    let pair = |code: &str, name: &str| -> Result<PairedFrame, moe_proto::ProtoError> {
        let tcp = TcpStream::connect(pairing.addr()).unwrap();
        tcp.set_read_timeout(Some(WAIT)).unwrap();
        let (ws, _) = tungstenite::client(format!("ws://{}/v1/pair", pairing.addr()), tcp).unwrap();
        let mut c = Client { ws };
        c.send(PairFrame { pair: PairRequest { code: code.into(), name: name.into() } }.to_wire().unwrap());
        let bytes = c.binary();
        PairedFrame::from_wire(&bytes).map_err(|_| match Envelope::from_wire(&bytes).unwrap().event {
            Event::Error { error, .. } => error,
            other => panic!("{other:?}"),
        })
    };
    let (code, _) = rig.auth.issue_code(Scope::Control).unwrap();
    let paired = pair(&code.expose().to_lowercase(), "my phone").expect("pairing works with the code as typed");
    assert_eq!(paired.paired.scope, "control", "ADR 0064: a paired device has control");
    // The token it got opens /v1.
    rig.connect_as(&paired.paired.token).hello_welcome();
    // Single use.
    let again = pair(code.expose(), "second").unwrap_err();
    assert_eq!(again.code, ErrorCode::Unauthorized);
    assert_eq!(rig.auth.devices().len(), 2, "the rig's own device and the phone");
    // `--read` makes a read device.
    let (code, _) = rig.auth.issue_code(Scope::Read).unwrap();
    assert_eq!(pair(code.expose(), "tv").unwrap().paired.scope, "read");
}

#[test]
fn an_expired_code_is_refused_over_the_websocket_and_attempts_are_rate_limited() {
    let rig = Rig::new(16);
    let pairing = net::start(Hub::default(), 0, Config::new(rig.auth.clone(), Role::Pairing)).unwrap();
    let attempt = |code: &str| -> Result<Client, Refused> {
        let tcp = TcpStream::connect(pairing.addr()).unwrap();
        tcp.set_read_timeout(Some(WAIT)).unwrap();
        let (ws, _) = tungstenite::client(format!("ws://{}/v1/pair", pairing.addr()), tcp)?;
        let mut c = Client { ws };
        c.send(PairFrame { pair: PairRequest { code: code.into(), name: "late".into() } }.to_wire().unwrap());
        Ok(c)
    };
    let (code, _) = rig.auth.issue_code(Scope::Control).unwrap();
    rig.now.fetch_add(2 * 60_000 + 1, Ordering::SeqCst);
    let mut c = attempt(code.expose()).unwrap();
    assert_eq!(the_error(&mut c).code, ErrorCode::Unauthorized);
    // Four more wrong tries use the five a minute; the sixth is blocked at the upgrade.
    for _ in 0..4 {
        let mut c = attempt("AAAAA-AAAAA-AAAAA-AAAAA-AAAAA-A").unwrap();
        assert_eq!(the_error(&mut c).code, ErrorCode::Unauthorized);
    }
    assert_eq!(status(&attempt("AAAAA-AAAAA-AAAAA-AAAAA-AAAAA-A").err().unwrap()), 429);
    assert_eq!(rig.auth.devices().len(), 1, "nothing paired");
    rig.now.fetch_add(60_000 + 1, Ordering::SeqCst);
    assert!(attempt("AAAAA-AAAAA-AAAAA-AAAAA-AAAAA-A").is_ok(), "the back-off ended");
}

#[test]
fn the_audit_records_every_case_and_never_the_payload() {
    let rig = Rig::new(16);
    let read = rig.pair(Scope::Read, "watcher");
    let _ = rig.try_connect("/v1", Some(&"C".repeat(43)));
    let mut r = rig.connect_as(&read);
    r.hello_welcome();
    r.command(1, send_cmd("TOP SECRET PAYLOAD TEXT"));
    assert_eq!(the_error(&mut r).code, ErrorCode::Forbidden);
    let mut c = rig.connect();
    c.hello_welcome();
    c.command(2, send_cmd("another SECRET message"));
    rig.answer(Reply::Delivered(Delivered { delivery: "sent".into(), message: "ok".into() }));
    c.envelope();
    c.command(3, Command::GetCard { card: 7, project: None });
    // Closing the connection with a command the host never answered leaves an "unanswered" line.
    rig.woken.recv_timeout(WAIT).unwrap();
    drop(c);
    drop(r);
    drop(rig.server);
    let lines = rig.auth.audit_lines(100);
    let has = |kind: &str, result: &str| lines.iter().any(|l| l.kind == kind && l.result == result);
    assert!(has("pair_code_issued", "ok") && has("pair", "ok"), "{lines:#?}");
    assert!(has("auth", "bad_auth") && has("auth", "ok"));
    assert!(has("send", "denied") && has("send", "ok"));
    assert!(has("get_card", "unanswered"));
    let denied = lines.iter().find(|l| l.kind == "send" && l.result == "denied").unwrap();
    assert_eq!((denied.device_name.as_deref(), denied.target.as_deref()), (Some("watcher"), Some("session:s")));
    assert_eq!(denied.addr.as_deref(), Some("127.0.0.1"));
    assert_eq!(denied.digest.as_ref().map(String::len), Some(64), "a SHA-256 of the frame");
    let dump = format!("{lines:?}");
    assert!(!dump.contains("SECRET") && !dump.contains(&read) && !dump.contains(&rig.token), "no payload text and no token in the log");
    let _ = LOOPBACK;
}
