//! The daemon's network server: protocol v1 as WebSocket on `/v1` (ADR 0049 section 3, ADR 0063, card #488).
//!
//! **It cannot be turned on in a build that ships.** Until card #489 (authentication) lands the listener exists only under the
//! `test-listener` cargo feature, which only this crate's own tests enable (a dev-dependency on itself). Without the feature [`start`]
//! is a stub that answers [`BindError::NeedsAuth`], and the WebSocket stack is not even compiled in. With it, the address is still fixed:
//! `127.0.0.1`, and [`ensure_loopback`] refuses anything else.
//!
//! A connection is a client of the same [`moe_host::hub::Hub`] the desktop's in-process client uses: the server decodes a frame into a
//! `Command`, `Client::send`s it and writes the `Envelope`s `Client::poll` returns. The Host's one handler (`serve_hub`, and for the commands
//! the shell owns `serve_hub_headless`) answers both, so the two paths cannot drift. The server adds only what a network needs: the
//! handshake, the wire encoding (`moe_proto::wire`), the ring buffer behind `resume_from` (kept by the hub, which owns `seq`) and streams.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// The only path served.
pub const PATH: &str = "/v1";
/// How many events the ring keeps for `resume_from` by default.
pub const DEFAULT_RING: usize = 1024;
/// Open connections at once; the next one is refused with a 503. A listener with no auth keeps its blast radius small.
pub const MAX_CONNECTIONS: usize = 16;

#[derive(Debug)]
pub enum BindError {
    /// This build has no network server: it needs authentication (card #489) first.
    NeedsAuth,
    /// The address is not `127.0.0.1`.
    NotLoopback(SocketAddr),
    Io(std::io::Error),
}

impl std::fmt::Display for BindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BindError::NeedsAuth => write!(f, "this build has no network server: it waits for authentication (card #489)"),
            BindError::NotLoopback(a) => write!(f, "refusing to listen on {a}: the server binds 127.0.0.1 only"),
            BindError::Io(e) => write!(f, "bind: {e}"),
        }
    }
}

impl std::error::Error for BindError {}

/// Refuses every address but `127.0.0.1`. The only way to an address is [`start`], which builds it from a port, and `bind` checks it again.
pub fn ensure_loopback(addr: SocketAddr) -> Result<SocketAddr, BindError> {
    if addr.ip() == IpAddr::V4(Ipv4Addr::LOCALHOST) { Ok(addr) } else { Err(BindError::NotLoopback(addr)) }
}

#[cfg(feature = "test-listener")]
pub use server::{Config, Server, StreamHandler, start};

/// Without the `test-listener` feature there is no server: nothing to bind, and the answer says why.
#[cfg(not(feature = "test-listener"))]
pub struct Server(std::convert::Infallible);

#[cfg(not(feature = "test-listener"))]
impl Server {
    pub fn addr(&self) -> SocketAddr {
        match self.0 {}
    }
}

#[cfg(not(feature = "test-listener"))]
pub fn start(_hub: moe_host::hub::Hub, _port: u16) -> Result<Server, BindError> {
    Err(BindError::NeedsAuth)
}

#[cfg(feature = "test-listener")]
mod server {
    use std::collections::HashMap;
    use std::io::ErrorKind;
    use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use moe_host::hub::{Client as _, Hub, Transport};
    use moe_proto::wire::{Frame, StreamFrame};
    use moe_proto::{CommandFrame, Envelope, ErrorCode, Event, HelloFrame, PROTOCOL, ProtoError, RequestId, Welcome, WelcomeFrame};
    use tungstenite::protocol::CloseFrame;
    use tungstenite::protocol::frame::coding::CloseCode;
    use tungstenite::{Error as WsError, Message, WebSocket};

    use super::{BindError, DEFAULT_RING, MAX_CONNECTIONS, PATH, ensure_loopback};

    /// How long a connection waits for a frame before it looks at its outbox again. The hub has no per-client wake-up; the server polls, which is
    /// good enough for a listener that only tests can open. The async server of the authenticated phase replaces this wait with a wake-up.
    const POLL: Duration = Duration::from_millis(20);
    /// A client that does not say hello within this is dropped.
    const HELLO_WITHIN: Duration = Duration::from_secs(5);

    /// What serves the bytes of a stream the client sent: the frames to send back, if any. The daemon has no stream to attach to yet (terminals
    /// and port forwarding wait for cards #540/#541), so without a handler a stream frame is refused with `not_available`.
    pub type StreamHandler = Arc<dyn Fn(StreamFrame) -> Vec<StreamFrame> + Send + Sync>;

    #[derive(Clone)]
    pub struct Config {
        /// Events kept for `resume_from`.
        pub ring: usize,
        pub streams: Option<StreamHandler>,
    }

    impl Default for Config {
        fn default() -> Self {
            Self { ring: DEFAULT_RING, streams: None }
        }
    }

    /// The running server. Dropping it stops the accept loop and every connection.
    pub struct Server {
        addr: SocketAddr,
        stop: Arc<AtomicBool>,
        accept: Option<JoinHandle<()>>,
        conns: Arc<Mutex<Vec<JoinHandle<()>>>>,
    }

    impl Server {
        pub fn addr(&self) -> SocketAddr {
            self.addr
        }
    }

    /// Binds `127.0.0.1:port` (0 picks a free one) and serves `hub`. The address is not a parameter: it cannot be anything else.
    pub fn start(hub: Hub, port: u16, cfg: Config) -> Result<Server, BindError> {
        bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)), hub, cfg)
    }

    fn bind(addr: SocketAddr, hub: Hub, cfg: Config) -> Result<Server, BindError> {
        let listener = TcpListener::bind(ensure_loopback(addr)?).map_err(BindError::Io)?;
        let addr = ensure_loopback(listener.local_addr().map_err(BindError::Io)?)?;
        hub.retain_events(cfg.ring.max(1));
        let (stop, conns, open) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::<JoinHandle<()>>::new())), Arc::new(AtomicUsize::new(0)));
        let cfg = Arc::new(cfg);
        let accept = {
            let (stop, conns) = (stop.clone(), conns.clone());
            std::thread::Builder::new()
                .name("moe-daemon-accept".into())
                .spawn(move || {
                    for stream in listener.incoming() {
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        let Ok(stream) = stream else { continue };
                        if open.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
                            open.fetch_sub(1, Ordering::AcqRel);
                            tracing::warn!("connection refused: {MAX_CONNECTIONS} are open");
                            refuse_busy(stream);
                            continue;
                        }
                        let (hub, cfg, stop, open) = (hub.clone(), cfg.clone(), stop.clone(), open.clone());
                        let t = std::thread::Builder::new().name("moe-daemon-conn".into()).spawn(move || {
                            connection(stream, &hub, &cfg, &stop);
                            open.fetch_sub(1, Ordering::AcqRel);
                        });
                        match t {
                            Ok(t) => {
                                let mut c = conns.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                c.retain(|h| !h.is_finished());
                                c.push(t);
                            }
                            Err(e) => tracing::error!(error = %e, "connection thread did not start"),
                        }
                    }
                })
                .map_err(BindError::Io)?
        };
        tracing::info!(%addr, "protocol v1 listener open (tests only, no auth)");
        Ok(Server { addr, stop, accept: Some(accept), conns })
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            // The accept loop is blocked in `accept`: a connection to ourselves wakes it.
            let _ = TcpStream::connect(self.addr);
            if let Some(t) = self.accept.take() {
                let _ = t.join();
            }
            let conns = std::mem::take(&mut *self.conns.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
            for t in conns {
                let _ = t.join();
            }
        }
    }

    fn refuse_busy(mut stream: TcpStream) {
        use std::io::Write as _;
        let _ = stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }

    fn now_ms() -> u64 {
        u64::try_from(moe_db::now()).unwrap_or(0) * 1000
    }

    type Ws = WebSocket<TcpStream>;

    /// One frame: `Ok(None)` when none came within [`POLL`]; `Err` when the connection is over.
    fn next(ws: &mut Ws) -> Result<Option<Message>, ()> {
        match ws.read() {
            Ok(m) => Ok(Some(m)),
            Err(WsError::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(None),
            Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => Err(()),
            Err(e) => {
                tracing::debug!(error = %e, "websocket read ended");
                Err(())
            }
        }
    }

    fn send_bytes(ws: &mut Ws, bytes: Vec<u8>) -> Result<(), ()> {
        ws.send(Message::Binary(bytes.into())).map_err(|e| tracing::debug!(error = %e, "websocket write ended"))
    }

    fn send_envelope(ws: &mut Ws, env: &Envelope) -> Result<(), ()> {
        match env.to_wire() {
            Ok(b) => send_bytes(ws, b),
            Err(e) => {
                tracing::error!(error = %e, kind = env.event.kind(), "an event did not encode; dropped");
                Ok(())
            }
        }
    }

    fn close(ws: &mut Ws, code: CloseCode, reason: &str) {
        let _ = ws.close(Some(CloseFrame { code, reason: reason.to_string().into() }));
        let _ = ws.flush();
    }

    /// An error before the handshake finished: not part of the run's sequence, so `seq` is 0.
    fn refuse(ws: &mut Ws, code: ErrorCode, message: String, close_with: CloseCode) {
        let env = Envelope { v: PROTOCOL, seq: 0, ts: now_ms(), event: Event::Error { id: None, error: ProtoError::new(code, message) } };
        let _ = send_envelope(ws, &env);
        let reason = code_name(code);
        close(ws, close_with, reason);
    }

    /// The `snake_case` name of `code`, for a close frame's reason.
    fn code_name(code: ErrorCode) -> &'static str {
        match code {
            ErrorCode::UnsupportedProtocol => "unsupported_protocol",
            ErrorCode::BadRequest => "bad_request",
            _ => "error",
        }
    }

    fn connection(stream: TcpStream, hub: &Hub, cfg: &Config, stop: &AtomicBool) {
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(HELLO_WITHIN));
        // The callback's error type is tungstenite's: a whole HTTP response.
        #[allow(clippy::result_large_err)]
        let check_path = |req: &tungstenite::handshake::server::Request, resp: tungstenite::handshake::server::Response| {
            if req.uri().path() == PATH {
                Ok(resp)
            } else {
                Err(tungstenite::http::Response::builder().status(404).body(Some(format!("only {PATH} is served"))).unwrap_or_default())
            }
        };
        let mut ws = match tungstenite::accept_hdr(stream, check_path) {
            Ok(ws) => ws,
            Err(e) => return tracing::debug!(error = %e, "websocket upgrade refused"),
        };
        let _ = ws.get_ref().set_read_timeout(Some(POLL));

        // The handshake: the client's hello first.
        let deadline = Instant::now() + HELLO_WITHIN;
        let hello = loop {
            if stop.load(Ordering::Acquire) || Instant::now() > deadline {
                return close(&mut ws, CloseCode::Away, "no hello");
            }
            match next(&mut ws) {
                Err(()) => return,
                Ok(None) => {}
                Ok(Some(Message::Binary(b))) => match HelloFrame::from_wire(&b) {
                    Ok(h) => break h.hello,
                    Err(e) => return refuse(&mut ws, ErrorCode::BadRequest, format!("the first frame must be a hello: {e}"), CloseCode::Protocol),
                },
                Ok(Some(Message::Ping(_) | Message::Pong(_))) => {}
                Ok(Some(Message::Close(_))) => return,
                Ok(Some(_)) => return refuse(&mut ws, ErrorCode::BadRequest, "every frame is binary; the first must be a hello".into(), CloseCode::Protocol),
            }
        };
        let served = PROTOCOL..=PROTOCOL;
        let version = match hello.negotiate(&served) {
            Ok(v) => v,
            Err(code) => {
                let message = format!("this daemon speaks protocol {}..={}; the client asked for {}", served.start().0, served.end().0, hello.protocol.0);
                tracing::info!(asked = hello.protocol.0, "handshake refused: unsupported protocol");
                return refuse(&mut ws, code, message, CloseCode::Policy);
            }
        };

        // Attach to the hub: follow, and replay or resync, under one lock; then the welcome goes first.
        let Transport::InProcess(mut client) = hub.connect();
        let (head_seq, resumed) = client.attach(hello.resume_from, now_ms());
        tracing::info!(client = ?hello.client, version = version.0, head_seq, ?resumed, "client connected");
        let welcome = WelcomeFrame { welcome: Welcome { protocol_min: *served.start(), protocol_max: *served.end(), head_seq } };
        if !welcome.to_wire().is_ok_and(|b| send_bytes(&mut ws, b).is_ok()) {
            return;
        }

        // Hub ids are the hub's; the client's are its own, put back in the answer.
        let mut asked: HashMap<RequestId, RequestId> = HashMap::new();
        loop {
            if stop.load(Ordering::Acquire) {
                return close(&mut ws, CloseCode::Away, "daemon stopping");
            }
            for mut env in client.poll() {
                match &mut env.event {
                    Event::Reply { id, .. } | Event::Error { id: Some(id), .. } => {
                        if let Some(theirs) = asked.remove(id) {
                            *id = theirs;
                        }
                    }
                    _ => {}
                }
                if send_envelope(&mut ws, &env).is_err() {
                    return;
                }
            }
            let message = match next(&mut ws) {
                Err(()) => return,
                Ok(None) => continue,
                Ok(Some(m)) => m,
            };
            let refused = |client: &moe_host::hub::InProcess, id: Option<RequestId>, error: ProtoError| hub.tell(client.client_id(), Event::Error { id, error }, now_ms());
            match message {
                Message::Binary(b) => match Frame::parse(&b) {
                    Ok(Frame::Stream(frame)) => match &cfg.streams {
                        Some(handler) => {
                            for out in handler(frame) {
                                if send_bytes(&mut ws, out.encode()).is_err() {
                                    return;
                                }
                            }
                        }
                        None => refused(&client, None, ProtoError::new(ErrorCode::NotAvailable, format!("streams: {}", moe_host::read::NOT_AVAILABLE))),
                    },
                    Ok(Frame::Message(_)) => match CommandFrame::from_wire(&b) {
                        Ok(frame) if frame.v != version => refused(&client, Some(frame.id), ProtoError::new(ErrorCode::UnsupportedProtocol, format!("this connection speaks protocol {}", version.0))),
                        Ok(frame) => {
                            let ours = client.send(frame.command);
                            asked.insert(ours, frame.id);
                        }
                        Err((id, error)) => refused(&client, id, error),
                    },
                    Err(e) => refused(&client, None, ProtoError::new(ErrorCode::BadRequest, e.to_string())),
                },
                Message::Close(_) => return,
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
                Message::Text(_) => {
                    refused(&client, None, ProtoError::new(ErrorCode::BadRequest, "every frame is binary; text frames are not part of the protocol"));
                    for env in client.poll() {
                        let _ = send_envelope(&mut ws, &env);
                    }
                    return close(&mut ws, CloseCode::Protocol, "bad_request");
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_127_0_0_1_binds() {
            for bad in ["0.0.0.0:0", "192.168.1.5:0", "[::]:0", "[::1]:0", "10.0.0.1:7000", "127.0.0.2:0"] {
                let addr: SocketAddr = bad.parse().unwrap();
                assert!(matches!(bind(addr, Hub::default(), Config::default()), Err(BindError::NotLoopback(a)) if a == addr), "{bad} must be refused");
            }
            let server = start(Hub::default(), 0, Config::default()).unwrap();
            assert_eq!(server.addr().ip(), std::net::IpAddr::V4(Ipv4Addr::LOCALHOST));
        }
    }
}
