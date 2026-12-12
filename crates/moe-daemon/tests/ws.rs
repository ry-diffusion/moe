//! Card #488 (ADR 0063): protocol v1 over a real WebSocket, against the daemon's server and a hub with a fake host behind it.
//!
//! The server is a client of the same `Hub` the desktop uses, so these tests play the Host's part by hand (take the command, reply, record a
//! session change) and check what crosses the socket: the handshake, `seq`, the ring behind `resume_from`, `Resync`, streams. The Host's
//! own answers (a `Send` that appends an item) are tested in `moe-host` against a fake agent. Nothing here touches a database or the user's
//! HOME. A test waits on the hub's wake-up channel or on a socket read with a timeout, never on a sleep.

use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use moe_daemon::net::{self, Config, Server};
use moe_host::hub::Hub;
use moe_proto::wire::{Frame, StreamFrame};
use moe_proto::{ClientKind, Command, CommandFrame, Delivered, Envelope, ErrorCode, Event, Hello, HelloFrame, PROTOCOL, ProtoVersion, Reply, RequestId, WelcomeFrame};
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Message, WebSocket};

const WAIT: Duration = Duration::from_secs(20);

/// A daemon's network server over a bare hub. `woken` fires each time a client queued a command for the host.
struct Rig {
    hub: Hub,
    server: Server,
    woken: Receiver<()>,
}

impl Rig {
    fn new(ring: usize) -> Self {
        let hub = Hub::default();
        let (tx, woken) = channel();
        hub.set_waker(move || {
            let _ = tx.send(());
        });
        let streams: net::StreamHandler = std::sync::Arc::new(|f: StreamFrame| vec![StreamFrame { stream: f.stream, seq: f.seq, data: f.data.iter().rev().copied().collect() }]);
        let server = net::start(hub.clone(), 0, Config { ring, streams: Some(streams) }).expect("the test listener binds");
        Self { hub, server, woken }
    }

    fn connect(&self) -> Client {
        let tcp = TcpStream::connect(self.server.addr()).unwrap();
        tcp.set_read_timeout(Some(WAIT)).unwrap();
        let (ws, _) = tungstenite::client(format!("ws://{}/v1", self.server.addr()), tcp).expect("upgrade on /v1");
        Client { ws }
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
    let tcp = TcpStream::connect(rig.server.addr()).unwrap();
    tcp.set_read_timeout(Some(WAIT)).unwrap();
    assert!(tungstenite::client(format!("ws://{}/v2", rig.server.addr()), tcp).is_err());
}

#[test]
fn a_command_gets_its_answer_under_the_clients_own_id_and_the_session_change_follows() {
    let rig = Rig::new(16);
    let mut c = rig.connect();
    c.hello(1, None);
    c.welcome();
    c.command(7, Command::Send { session_id: "s".into(), message: "hello".into(), priority: None, images: vec![], files: vec![] });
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
fn a_stream_frame_goes_and_comes_back_as_raw_bytes() {
    let rig = Rig::new(16);
    let mut c = rig.connect();
    c.hello(1, None);
    c.welcome();
    let sent = StreamFrame { stream: 9, seq: 4, data: vec![0, 1, 2, 250, 251, 252, 255, b'\n'] };
    c.send(sent.encode());
    let back = c.binary();
    let Ok(Frame::Stream(echo)) = Frame::parse(&back) else { panic!("expected a stream frame, got {back:?}") };
    assert_eq!((echo.stream, echo.seq), (9, 4));
    assert_eq!(echo.data, sent.data.iter().rev().copied().collect::<Vec<u8>>());
    assert_eq!(back.len(), moe_proto::wire::STREAM_HEADER + sent.data.len(), "no encoding of the payload: header plus the bytes");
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
