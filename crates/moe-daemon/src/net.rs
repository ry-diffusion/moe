//! The daemon's network server: protocol v1 as WebSocket (ADR 0049 section 3, ADR 0063, card #488) behind authentication (ADR 0049
//! section 7, ADR 0064, card #489).
//!
//! **Nothing here is served without authentication.** Every path is a row of [`ROUTES`], and [`admit`] is the one function that lets a
//! connection past the HTTP upgrade: it runs first, outside everything a route does, and decides from the route's [`Access`]. `/v1` needs a
//! device's token in the upgrade request (never in a first message); `/v1/pair` is the pairing handshake, the only path without a token,
//! served only by `moe-daemon pair` (it needs a live one-time code on the host's console). `Static` rows are the web app's bundle (card #723,
//! ADR 0100): plain GETs of a verified file set, no data, no upgrade. A path that is not in [`ROUTES`] is a 404 before anything is read. The test `every_route_needs_auth_or_is_the_pairing_handshake` enumerates [`ROUTES`] and fails when a row is added
//! without auth.
//!
//! The one way in beside it is no network at all: the local channel (`crate::local`, ADR 0139) lets the host's own user in by the uid the
//! kernel gives for the peer, and shares the loop that serves a connection.
//!
//! Three rows are the mesh (`crate::links`, ADR 0192): they need a device's token as `/v1` does, and lead to another Moe or from one.
//!
//! The address is fixed: `127.0.0.1`, and [`ensure_loopback`] refuses anything else (reach it from elsewhere through an SSH tunnel or a
//! mesh, ADR 0049 section 7.3).
//!
//! A connection is a client of the same [`moe_host::hub::Hub`] the desktop's in-process client uses: the server decodes a frame into a
//! `Command`, checks the device's scope and limits, `Client::send`s it and writes the `Envelope`s `Client::poll` returns. The server adds
//! what a network needs: authentication, the handshake, the wire encoding (`moe_proto::wire`), the ring behind `resume_from` (kept by
//! the hub, which owns `seq`), streams, and the audit of every command.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use crate::auth::Auth;

/// The path of the protocol.
pub const PATH: &str = "/v1";
/// The line of a Moe that offers itself through this one (ADR 0192). Below it, the connection it dials back with.
pub const LINK_PATH: &str = "/v1/link";
pub(crate) const BACK_PATH: &str = "/v1/link/";
/// The protocol of another Moe, through this one: its id follows.
pub const TO_PATH: &str = "/v1/to/";
/// The path of the pairing handshake.
pub const PAIR_PATH: &str = "/v1/pair";
/// The path of the browser's pairing page and its form's answer (card #543).
pub const BROWSER_PAIR_PATH: &str = "/pair";
/// How many events the ring keeps for `resume_from` by default.
pub const DEFAULT_RING: usize = 1024;
/// Open connections at once, authenticated or not; the next one is refused with a 503.
pub const MAX_CONNECTIONS: usize = 32;
/// The most a frame may carry (ADR 0049 section 7.7). A bigger one closes the connection with 1009.
pub const MAX_FRAME: usize = 1024 * 1024;

/// What a route asks of the caller before anything runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// A device's token in the `Authorization` header of the upgrade.
    Token,
    /// The one-time pairing code, sent in the first message of the handshake; served only by `moe-daemon pair`.
    PairingCode,
    /// The pairing page of a browser, served by `moe-daemon pair` only (card #543): a form (`GET`) and its answer (`POST`, which needs the
    /// one-time code and sets the cookie). Never upgraded to a WebSocket.
    PairingPage,
    /// The web app's bundle (card #723, ADR 0100): public files of a verified set, plain HTTP GET and HEAD, never a WebSocket. They hold
    /// no data of the host and no secret; what they let a browser do (open `/v1`) still needs a token.
    Static,
    /// A ticket in the path, made over `/v1` for one device, one file and one right (ADR 0196): the socket of a design's sandboxed page,
    /// whose `Origin` is `null` and which has no cookie. No other route takes that origin.
    Ticket,
}

#[derive(Clone, Copy, Debug)]
pub struct Route {
    pub path: &'static str,
    pub access: Access,
}

/// Every path the server answers, and what each needs. A path that is not here is a 404.
///
/// A `path` ending in `/` (other than `/` itself) is a prefix: the bundle's files under it, looked up by exact name in the verified set
/// (see [`crate::web`]). With no bundle configured the static rows answer 404.
pub const ROUTES: &[Route] = &[
    Route { path: PATH, access: Access::Token },
    Route { path: LINK_PATH, access: Access::Token },
    Route { path: BACK_PATH, access: Access::Token },
    Route { path: TO_PATH, access: Access::Token },
    Route { path: PAIR_PATH, access: Access::PairingCode },
    Route { path: BROWSER_PAIR_PATH, access: Access::PairingPage },
    Route { path: "/", access: Access::Static },
    Route { path: "/assets/", access: Access::Static },
    Route { path: "/icons/", access: Access::Static },
    Route { path: crate::design::PAGE_PATH, access: Access::Static },
    Route { path: crate::design::SOCKET_PATH, access: Access::Ticket },
];

impl Route {
    fn answers(&self, path: &str) -> bool {
        self.path == path || (self.path.len() > 1 && self.path.ends_with('/') && path.starts_with(self.path))
    }
}

/// Which routes this server answers. The main daemon serves the token routes; `moe-daemon pair` serves only the pairing one, for as
/// long as its code lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Main,
    Pairing,
    /// The page of a design and its socket, for the engine of this computer, and nothing else: it is there with remote access off too.
    Design,
}

impl Role {
    fn serves(self, a: Access) -> bool {
        matches!((self, a), (Role::Main, Access::Token | Access::Static | Access::Ticket) | (Role::Pairing, Access::PairingCode | Access::PairingPage) | (Role::Design, Access::Ticket))
    }
}

#[derive(Debug)]
pub enum BindError {
    /// The address is not `127.0.0.1`.
    NotLoopback(SocketAddr),
    Io(std::io::Error),
}

impl std::fmt::Display for BindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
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

pub use server::{Server, start};
pub(crate) use server::{Asked, administer, close, device_admin, port_command, serve_guest, upload_command};
#[cfg(unix)]
pub(crate) use server::{Acceptor, local_connection};

/// The project folders a remote client may name as a working directory. `None` means no folder is allowed.
pub type RootsFn = Arc<dyn Fn() -> Vec<std::path::PathBuf> + Send + Sync>;

/// What a server needs. There is no `Default`: a server cannot be built without its [`Auth`].
#[derive(Clone)]
pub struct Config {
    pub auth: Arc<Auth>,
    pub role: Role,
    /// Events kept for `resume_from`.
    pub ring: usize,
    /// The stream kinds served, the per-device cap and the credit window (ADR 0078).
    pub streams: crate::streams::StreamsConfig,
    pub project_roots: Option<RootsFn>,
    /// Chunked uploads in flight, per device (card #730, ADR 0104).
    pub uploads: Arc<crate::uploads::Uploads>,
    /// How often an open connection looks at the device store again (a revoke made by another process shows within this).
    pub revalidate: Duration,
    /// The web app's verified bundle, served on the main role's listener (card #723). `None`: every static path is a 404.
    pub bundle: Option<Arc<crate::web::Bundle>>,
    /// The browser's allowlists, asked at every browser request (card #543, ADR 0064 item 11). The default allows nothing.
    pub web: crate::browser::PolicyFn,
    /// Who answers the commands about devices and connections (card MOE-1224). Empty: they are refused.
    pub remote: crate::remote::RemoteRef,
}

impl Config {
    pub fn new(auth: Arc<Auth>, role: Role) -> Self {
        Self { auth, role, ring: DEFAULT_RING, streams: crate::streams::StreamsConfig::default(), project_roots: None, uploads: Arc::default(), revalidate: Duration::from_secs(1), bundle: None, web: crate::browser::from_env(), remote: crate::remote::RemoteRef::new() }
    }
}

mod server {
    use std::collections::{HashMap, HashSet};
    use std::io::ErrorKind;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use moe_host::hub::{Client as _, Hub};
    use moe_host::local::Stream;
    use moe_proto::pair::{PairFrame, Paired, PairedFrame};
    use moe_proto::wire::Frame;
    use moe_proto::{Command, CommandFrame, DeviceInfo, DevicesReply, Envelope, ErrorCode, Event, HelloFrame, PROTOCOL, ProtoError, Reply, RequestId, Welcome, WelcomeFrame};
    use tungstenite::protocol::frame::coding::CloseCode;
    use tungstenite::protocol::{CloseFrame, WebSocketConfig};
    use tungstenite::{Error as WsError, Message, WebSocket};

    use super::{Access, BindError, Config, MAX_CONNECTIONS, MAX_FRAME, ROUTES, Role, ensure_loopback};
    use crate::audit::{AuditEntry, AuditResult};
    use crate::links::{self, Way};
    use crate::remote::Remote;
    use crate::ports::{Dropped, Ports};
    use crate::auth::{Auth, AuthError, PairError, Session};
    use crate::policy::{self, Scope};
    use crate::secret::sha256_hex;
    use crate::streams::{Fault, MAX_STRAY_FRAMES, Mux, Registry, ResizeError};

    /// How long a connection waits for a frame before it looks at its outbox again. The hub has no per-client wake-up; the server polls.
    const POLL: Duration = Duration::from_millis(20);
    /// A client that does not say hello (or, when pairing, send its code) within this is dropped.
    const HELLO_WITHIN: Duration = Duration::from_secs(5);
    /// A write that makes no progress for this long ends the connection (and with it every stream on it).
    const WRITE_STALL: Duration = Duration::from_secs(10);
    /// While a stream has bytes flowing the loop does not wait the full [`POLL`] for the next frame.
    const BUSY_POLL: Duration = Duration::from_millis(1);

    /// The running server. Dropping it stops the accept loop and every connection.
    pub struct Server {
        addr: SocketAddr,
        _acceptor: Acceptor,
        registry: Arc<Registry>,
    }

    impl Server {
        pub fn addr(&self) -> SocketAddr {
            self.addr
        }

        /// How many streams `device` has open now, across its connections.
        pub fn open_streams(&self, device: &str) -> usize {
            self.registry.open_for(device)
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
        let role = cfg.role;
        let cfg = Arc::new(cfg);
        let registry = Arc::new(Registry::default());
        let served = registry.clone();
        let acceptor = Acceptor::start(
            "moe-daemon",
            move || listener.accept().map(|(s, _)| s),
            move || TcpStream::connect(addr).is_ok(),
            move |stream, stop| connection(stream, &hub, &cfg, stop, &served),
        )
        .map_err(BindError::Io)?;
        tracing::info!(%addr, role = ?role, "protocol v1 listener open (every route needs auth or is the pairing handshake)");
        Ok(Server { addr, _acceptor: acceptor, registry })
    }

    /// The accept loop and the threads of its connections, for the network listener and for the local channel. Dropping it ends them all.
    pub(crate) struct Acceptor {
        stop: Arc<AtomicBool>,
        accept: Option<JoinHandle<()>>,
        conns: Arc<Mutex<Vec<JoinHandle<()>>>>,
        /// Connects to ourselves, because the loop is blocked in `accept`. False when that did not work.
        wake: Box<dyn Fn() -> bool + Send + Sync>,
    }

    impl Acceptor {
        pub(crate) fn start<S: std::io::Write + Send + 'static>(
            name: &'static str,
            accept: impl Fn() -> std::io::Result<S> + Send + 'static,
            wake: impl Fn() -> bool + Send + Sync + 'static,
            serve: impl Fn(S, &AtomicBool) + Send + Sync + 'static,
        ) -> std::io::Result<Self> {
            let (stop, conns, open) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::<JoinHandle<()>>::new())), Arc::new(AtomicUsize::new(0)));
            let serve = Arc::new(serve);
            let thread = {
                let (stop, conns) = (stop.clone(), conns.clone());
                std::thread::Builder::new().name(format!("{name}-accept")).spawn(move || {
                    loop {
                        let stream = accept();
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        let Ok(stream) = stream else {
                            // Out of descriptors, most likely: trying again at once would only spin.
                            std::thread::sleep(POLL);
                            continue;
                        };
                        if open.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
                            open.fetch_sub(1, Ordering::AcqRel);
                            tracing::warn!("connection refused: {MAX_CONNECTIONS} are open");
                            refuse_busy(stream);
                            continue;
                        }
                        let (serve, stop, open) = (serve.clone(), stop.clone(), open.clone());
                        let t = std::thread::Builder::new().name(format!("{name}-conn")).spawn(move || {
                            serve(stream, &stop);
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
                })?
            };
            Ok(Self { stop, accept: Some(thread), conns, wake: Box::new(wake) })
        }
    }

    impl Drop for Acceptor {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            let woken = (self.wake)();
            if let Some(t) = self.accept.take() {
                if woken {
                    let _ = t.join();
                } else {
                    // Somebody removed the socket's file: the loop cannot be reached, and waiting for it would hang the quit.
                    tracing::warn!("the accept loop was not reached; it ends with the process");
                }
            }
            let conns = std::mem::take(&mut *self.conns.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
            for t in conns {
                let _ = t.join();
            }
        }
    }

    fn refuse_busy(mut stream: impl std::io::Write) {
        let _ = stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }

    fn now_ms() -> u64 {
        u64::try_from(moe_db::now()).unwrap_or(0) * 1000
    }

    type Ws = WebSocket<Stream>;

    /// Why a read gave no frame.
    enum Ended {
        /// The peer is gone or sent something broken.
        Gone,
        /// A frame over [`MAX_FRAME`].
        TooBig,
    }

    /// One frame: `Ok(None)` when none came within [`POLL`].
    fn next(ws: &mut Ws) -> Result<Option<Message>, Ended> {
        match ws.read() {
            Ok(m) => Ok(Some(m)),
            Err(WsError::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => Ok(None),
            Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => Err(Ended::Gone),
            Err(WsError::Capacity(_)) => Err(Ended::TooBig),
            Err(e) => {
                tracing::debug!(error = %e, "websocket read ended");
                Err(Ended::Gone)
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

    pub(crate) fn close(ws: &mut Ws, code: CloseCode, reason: &str) {
        let _ = ws.close(Some(CloseFrame { code, reason: reason.to_string().into() }));
        let _ = ws.flush();
        // Read until the peer's close arrives (or a few polls pass): dropping the socket with unread frames in it would reset the
        // connection and the peer might lose the close frame, and with it the reason.
        let _ = ws.get_ref().set_read_timeout(Some(POLL));
        for _ in 0..10 {
            match ws.read() {
                Err(WsError::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                Err(_) => break,
                Ok(_) => {}
            }
        }
    }

    /// An error before the handshake finished: not part of the run's sequence, so `seq` is 0.
    fn refuse(ws: &mut Ws, code: ErrorCode, message: String, close_with: CloseCode) {
        let env = Envelope { v: PROTOCOL, seq: 0, ts: now_ms(), event: Event::Error { id: None, error: ProtoError::new(code, message) } };
        let _ = send_envelope(ws, &env);
        close(ws, close_with, code_name(code));
    }

    /// The `snake_case` name of `code`, for a close frame's reason.
    fn code_name(code: ErrorCode) -> &'static str {
        match code {
            ErrorCode::UnsupportedProtocol => "unsupported_protocol",
            ErrorCode::BadRequest => "bad_request",
            ErrorCode::Unauthorized => "unauthorized",
            ErrorCode::Forbidden => "forbidden",
            ErrorCode::RateLimited => "rate_limited",
            _ => "error",
        }
    }

    type Refusal = tungstenite::http::Response<Option<String>>;

    fn http(status: u16, retry_after_ms: Option<u64>) -> Refusal {
        let mut r = tungstenite::http::Response::builder().status(status);
        if let Some(ms) = retry_after_ms {
            r = r.header("Retry-After", ms.div_ceil(1000).to_string());
        }
        r.body(None).unwrap_or_default()
    }

    /// Who got past the upgrade.
    enum Admitted {
        Device(Session),
        Pairing,
        /// A Moe that offers itself through this one.
        Line(Session, Option<&'static str>, Arc<Remote>),
        /// It dialled back for the device that waits.
        Back(Sender<TcpStream>),
        /// A device for another Moe, and the way to it.
        Through(Session, Scope, Way),
    }

    /// **The auth layer.** It is the only way past the HTTP upgrade, it runs before any route's own code, and a route has no say in it: the
    /// decision comes from the route's [`Access`] alone. A path outside [`ROUTES`], or a route this server's role does not serve, is a 404.
    /// A request with an `Origin` (a browser) goes to [`admit_browser`]: closed (403) unless the operator allowed that origin and host
    /// (ADR 0064 item 11, card #543). `echo` receives the subprotocol the answer must repeat.
    #[allow(clippy::result_large_err)] // the error is tungstenite's: a whole HTTP response
    fn admit(cfg: &Config, req: &tungstenite::handshake::server::Request, addr: IpAddr, served: Option<SocketAddr>, echo: &mut Option<String>) -> Result<Admitted, Refusal> {
        let Some(route) = ROUTES.iter().find(|r| r.answers(req.uri().path()) && cfg.role.serves(r.access)) else { return Err(http(404, None)) };
        let mut token_from_cookie = None;
        if let Some(origin) = req.headers().get("origin") {
            if route.access != Access::Token {
                tracing::info!(%addr, "upgrade refused: browser origin on a route that is not the protocol");
                return Err(http(403, None));
            }
            let (token, protocol) = admit_browser(cfg, req, origin, addr, served)?;
            token_from_cookie = Some(token);
            *echo = Some(protocol);
        }
        match route.access {
            Access::Token => {
                let bearer;
                let header = match &token_from_cookie {
                    // A browser's credential is its cookie: an `Authorization` header with an `Origin` is ignored.
                    Some(t) => {
                        bearer = format!("Bearer {t}");
                        Some(bearer.as_str())
                    }
                    None => req.headers().get("authorization").and_then(|v| v.to_str().ok()),
                };
                match cfg.auth.authenticate(addr, header) {
                    Ok(s) => beyond(cfg, s, req, token_from_cookie.is_some()),
                    Err(AuthError::Blocked(ms)) => Err(http(429, Some(ms))),
                    Err(AuthError::TooManyConnections) => Err(http(429, None)),
                    Err(AuthError::Invalid | AuthError::Expired) => Err(http(401, None)),
                    Err(AuthError::Internal) => Err(http(500, None)),
                }
            }
            Access::PairingCode => match cfg.auth.pair_blocked(addr) {
                Some(ms) => Err(http(429, Some(ms))),
                None => Ok(Admitted::Pairing),
            },
            // Static files and the pairing page are plain HTTP, answered before the upgrade machinery; nothing is ever upgraded on them.
            Access::Static | Access::PairingPage | Access::Ticket => Err(http(404, None)),
        }
    }

    /// Where a device that has its token goes: this Moe, or one of the ways of the mesh (ADR 0192). For another Moe it waits here until that
    /// one dialled back, so the device's upgrade is answered only when there is somebody at the other end.
    #[allow(clippy::result_large_err)]
    fn beyond(cfg: &Config, session: Session, req: &tungstenite::handshake::server::Request, page: bool) -> Result<Admitted, Refusal> {
        let path = req.uri().path();
        if path == super::PATH {
            return Ok(Admitted::Device(session));
        }
        let Some(remote) = cfg.remote.upgrade() else { return Err(http(404, None)) };
        let Ok(scope) = session.scope_now() else { return Err(http(401, None)) };
        if let Some(peer) = path.strip_prefix(super::TO_PATH) {
            let way = remote.links().open(peer, &session, scope);
            let result = if way.is_some() { AuditResult::Ok } else { AuditResult::Unanswered };
            session.auth().audit_for(&session, "open_through", result, Some(format!("peer:{}", peer.chars().take(40).collect::<String>())), None);
            return way.map(|way| Admitted::Through(session, scope, way)).ok_or_else(|| http(404, None));
        }
        // Only a program offers a Moe, and only one that controls this one.
        if page || scope != Scope::Control {
            return Err(http(403, None));
        }
        if path == super::LINK_PATH {
            return Ok(Admitted::Line(session, links::kind_said(req.headers()), remote));
        }
        let waiting = path.strip_prefix(super::BACK_PATH).and_then(|n| remote.links().waits(n, &session.device_id));
        waiting.map(Admitted::Back).ok_or_else(|| http(404, None))
    }

    /// Serves a device that came through another Moe (ADR 0192), on the connection this one dialled back with.
    pub(crate) fn serve_guest(ws: Ws, session: Session, hub: &Hub, cfg: &Config, stop: &AtomicBool) {
        let _ = ws.get_ref().set_read_timeout(Some(POLL));
        let _ = ws.get_ref().set_write_timeout(Some(WRITE_STALL));
        serve_device(ws, session, hub, cfg, stop, &Arc::default());
    }

    /// The browser's four checks, in order (module [`crate::browser`]): origin allowed (403), host allowed (403), the cookie's token (401),
    /// the CSRF subprotocol that belongs to it (403). Returns the cookie's token and the subprotocol to echo. Nothing secret is logged.
    #[allow(clippy::result_large_err)]
    fn admit_browser(cfg: &Config, req: &tungstenite::handshake::server::Request, origin: &tungstenite::http::HeaderValue, addr: IpAddr, served: Option<SocketAddr>) -> Result<(String, String), Refusal> {
        use crate::browser as b;
        let policy = (cfg.web)();
        let h = |n: &str| req.headers().get(n).and_then(|v| v.to_str().ok());
        if !origin.to_str().is_ok_and(|o| policy.allows_origin(o)) {
            tracing::info!(%addr, "upgrade refused: origin is not allowed");
            return Err(http(403, None));
        }
        if !h("host").is_some_and(|host| policy.allows_host(host, served)) {
            tracing::info!(%addr, "upgrade refused: host is not allowed");
            return Err(http(403, None));
        }
        let Some(token) = h("cookie").and_then(|c| b::cookie_value(c, b::TOKEN_COOKIE)) else {
            tracing::info!(%addr, "upgrade refused: no token cookie");
            return Err(http(401, None));
        };
        let Some(protocol) = h("sec-websocket-protocol").and_then(b::csrf_protocol).filter(|p| b::csrf_matches(p, token)) else {
            tracing::info!(%addr, "upgrade refused: csrf token missing or wrong");
            return Err(http(403, None));
        };
        Ok((token.to_string(), protocol.to_string()))
    }

    fn connection(stream: TcpStream, hub: &Hub, cfg: &Config, stop: &AtomicBool, registry: &Arc<Registry>) {
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(HELLO_WITHIN));
        let Ok(peer) = stream.peer_addr() else { return };
        if serve_plain_http(&stream, cfg, peer.ip(), stop) {
            return;
        }
        let stream_local = stream.local_addr().ok();
        let mut admitted = None;
        let mut echo = None;
        let config = WebSocketConfig::default().max_message_size(Some(MAX_FRAME)).max_frame_size(Some(MAX_FRAME));
        // The callback's error type is tungstenite's: a whole HTTP response.
        #[allow(clippy::result_large_err)]
        let check = |req: &tungstenite::handshake::server::Request, mut resp: tungstenite::handshake::server::Response| match admit(cfg, req, peer.ip(), stream_local, &mut echo) {
            Ok(a) => {
                if matches!(a, Admitted::Line(..)) {
                    resp.headers_mut().insert(links::KIND, tungstenite::http::HeaderValue::from_static(links::kind_here()));
                }
                admitted = Some(a);
                if let Some(p) = echo.as_deref().and_then(|p| p.parse().ok()) {
                    resp.headers_mut().insert("Sec-WebSocket-Protocol", p);
                }
                Ok(resp)
            }
            Err(r) => Err(r),
        };
        let mut ws = match tungstenite::accept_hdr_with_config(Stream::Tcp(stream), check, Some(config)) {
            Ok(ws) => ws,
            Err(e) => return tracing::debug!(error = %e, "websocket upgrade refused"),
        };
        let _ = ws.get_ref().set_read_timeout(Some(POLL));
        // A peer that stops reading must not hold this thread in a write for ever.
        let _ = ws.get_ref().set_write_timeout(Some(WRITE_STALL));
        match admitted {
            Some(Admitted::Device(session)) => serve_device(ws, session, hub, cfg, stop, registry),
            Some(Admitted::Pairing) => serve_pairing(ws, peer.ip(), cfg, stop),
            Some(Admitted::Line(session, kind, remote)) => links::serve_line(ws, &session, kind, remote.links(), stop, cfg.revalidate),
            Some(Admitted::Back(waiting)) => links::hand_over(ws, &waiting),
            Some(Admitted::Through(session, scope, way)) => links::carry(ws, &way, &session, scope, stop, cfg.revalidate),
            None => close(&mut ws, CloseCode::Policy, "unauthorized"),
        }
    }

    /// A connection of the local channel (ADR 0139). It never passes through [`admit`]: what lets it in is the uid the kernel gives for the
    /// peer, checked before a byte is read, and the session it gets is the host's own user, not a device.
    #[cfg(unix)]
    pub(crate) fn local_connection(stream: std::os::unix::net::UnixStream, uid: u32, hub: &Hub, cfg: &Config, stop: &AtomicBool, registry: &Arc<Registry>) {
        if let Err(why) = moe_host::local::check_peer(&stream, uid) {
            tracing::warn!(%why, "local connection refused");
            let mut e = AuditEntry::new("local", AuditResult::Denied);
            e.target = Some(why);
            return cfg.auth.audit(e);
        }
        let _ = stream.set_read_timeout(Some(HELLO_WITHIN));
        let _ = stream.set_write_timeout(Some(WRITE_STALL));
        #[allow(clippy::result_large_err)] // the error is tungstenite's: a whole HTTP response
        let check = |req: &tungstenite::handshake::server::Request, resp: tungstenite::handshake::server::Response| {
            // No browser reaches a Unix socket by itself; one that came through some proxy is not the user.
            if req.uri().path() == super::PATH && !req.headers().contains_key("origin") { Ok(resp) } else { Err(http(403, None)) }
        };
        let config = WebSocketConfig::default().max_message_size(Some(MAX_FRAME)).max_frame_size(Some(MAX_FRAME));
        let ws = match tungstenite::accept_hdr_with_config(Stream::Unix(stream), check, Some(config)) {
            Ok(ws) => ws,
            Err(e) => return tracing::debug!(error = %e, "local upgrade refused"),
        };
        let _ = ws.get_ref().set_read_timeout(Some(POLL));
        serve_device(ws, cfg.auth.local_session(), hub, cfg, stop, registry);
    }

    /// Looks at the request head without consuming it. A WebSocket upgrade is left for tungstenite (and `admit`); any other request on the
    /// main role's listener is answered here by [`crate::web::respond`] (the bundle's files, or a 404) and the connection closes. Returns
    /// whether the connection is done. A head that never completes, is too big or is not HTTP closes the connection with no answer.
    fn serve_plain_http(stream: &TcpStream, cfg: &Config, peer: IpAddr, stop: &AtomicBool) -> bool {
        use crate::web::{self, Head};
        use std::io::Read as _;
        let deadline = Instant::now() + HELLO_WITHIN;
        let mut buf = vec![0u8; web::MAX_HEAD];
        let end = loop {
            match stream.peek(&mut buf) {
                Ok(0) => return true,
                Ok(n) => {
                    if let Some(i) = buf[..n].windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                    if n == buf.len() {
                        tracing::debug!("request head over {} bytes; closed", web::MAX_HEAD);
                        return true;
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                Err(_) => return true,
            }
            if Instant::now() > deadline {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        let parsed = Head::parse(&buf[..end]);
        // A design's socket is not an upgrade of the protocol's: its ticket lets it in, and its bytes are carried as they are.
        let design = cfg.role != Role::Pairing && parsed.as_ref().is_some_and(|h| h.path.starts_with(crate::design::SOCKET_PATH));
        if !design && parsed.as_ref().is_some_and(|h| h.websocket) {
            return false;
        }
        // Consume the head, then answer. (The request has no body we read: the connection closes after the answer.)
        let mut head = vec![0u8; end];
        let mut reader = stream;
        if reader.read_exact(&mut head).is_err() {
            return true;
        }
        if design && let Some(h) = &parsed {
            crate::design::socket(stream, cfg, h, &String::from_utf8_lossy(&head), stop);
            return true;
        }
        let response = match (parsed, cfg.role) {
            (Some(h), Role::Main | Role::Design) if h.path.starts_with(crate::design::PAGE_PATH) => match cfg.remote.upgrade() {
                Some(remote) => remote.designs().respond(&h, cfg.role == Role::Main),
                None => web::respond(None, &h),
            },
            (Some(h), Role::Design) => web::respond(None, &h),
            (Some(h), Role::Main) => {
                if let Some(said) = web::screen_said(&h.path) {
                    tracing::info!(said, "the screen of a phone");
                }
                web::respond(cfg.bundle.as_deref(), &h)
            }
            (Some(h), Role::Pairing) => pairing_page(stream, cfg, &h, peer),
            (None, _) => web::bad_request(),
        };
        let _ = stream.set_write_timeout(Some(WRITE_STALL));
        let mut writer = stream;
        let _ = web::write_response(&mut writer, &response);
        let _ = stream.shutdown(std::net::Shutdown::Write);
        true
    }

    /// The browser's pairing page on `moe-daemon pair`'s listener (card #543). `GET /pair` is the form. `POST /pair` needs an allowed `Origin`
    /// and `Host` (403), reads the code and name, and on success answers with the cookies (module [`crate::browser`]). Anything else is a 404.
    fn pairing_page(stream: &TcpStream, cfg: &Config, head: &crate::web::Head, peer: IpAddr) -> crate::web::Response {
        use crate::browser as b;
        use crate::web::base;
        use std::io::Read as _;
        let page = |status: u16, text: &str| {
            let mut r = base(status, "no-store");
            r.headers[0] = ("Content-Security-Policy", b::PAIR_CSP.into());
            // With no referrer at all a browser sends the form with `Origin: null`, which is refused: no phone could pair.
            for (_, is) in r.headers.iter_mut().filter(|(name, _)| *name == "Referrer-Policy") {
                *is = "same-origin".into();
            }
            r.headers.push(("Content-Type", "text/html; charset=utf-8".into()));
            r.body = text.as_bytes().to_vec();
            r
        };
        if head.path != super::BROWSER_PAIR_PATH {
            return base(404, "no-store");
        }
        match head.method.as_str() {
            "GET" | "HEAD" => page(200, &b::pair_page(None)),
            "POST" => {
                let policy = (cfg.web)();
                if !head.origin.as_deref().is_some_and(|o| policy.allows_origin(o)) || !head.host.as_deref().is_some_and(|h| policy.allows_host(h, stream.local_addr().ok())) {
                    tracing::info!(%peer, "browser pairing refused: origin or host is not allowed");
                    return page(403, &b::pair_page(Some("Este endereço não está na lista do Moe. Inclua-o em Configurações, Acesso remoto.")));
                }
                if head.content_length > b::MAX_FORM {
                    return page(413, "Too large");
                }
                let mut body = vec![0u8; head.content_length];
                let mut reader = stream;
                if reader.read_exact(&mut body).is_err() {
                    return crate::web::bad_request();
                }
                let form = b::parse_form(&String::from_utf8_lossy(&body));
                let field = |k: &str| form.iter().find(|(n, _)| n == k).map_or("", |(_, v)| v.as_str());
                match cfg.auth.pair(peer, field("code"), field("name")) {
                    Ok(p) => {
                        let mut r = page(200, &b::paired_page());
                        let plain = head.origin.as_deref().is_some_and(b::is_plain);
                        for c in b::set_cookies(p.token.expose(), plain) {
                            r.headers.push(("Set-Cookie", c));
                        }
                        r
                    }
                    Err(PairError::Blocked(ms)) => {
                        let mut r = page(429, &b::pair_page(Some("Muitas tentativas. Espere um pouco e tente de novo.")));
                        r.headers.push(("Retry-After", ms.div_ceil(1000).to_string()));
                        r
                    }
                    Err(PairError::Refused) => page(401, &b::pair_page(Some("O código não vale: está errado, venceu ou já foi usado."))),
                    Err(PairError::BadName) => page(400, &b::pair_page(Some("O nome do aparelho vai de 1 a 64 letras."))),
                    Err(PairError::Internal) => page(500, &b::pair_page(Some("O Moe não conseguiu conectar este aparelho. Tente de novo."))),
                }
            }
            _ => {
                let mut r = base(405, "no-store");
                r.headers.push(("Allow", "GET, HEAD, POST".into()));
                r
            }
        }
    }

    /// The pairing handshake: one `PairFrame` in, one `PairedFrame` or an error out, then the connection closes.
    fn serve_pairing(mut ws: Ws, addr: IpAddr, cfg: &Config, stop: &AtomicBool) {
        let deadline = Instant::now() + HELLO_WITHIN;
        let request = loop {
            if stop.load(Ordering::Acquire) || Instant::now() > deadline {
                return close(&mut ws, CloseCode::Away, "no pairing request");
            }
            match next(&mut ws) {
                Err(_) => return,
                Ok(None | Some(Message::Ping(_) | Message::Pong(_))) => {}
                Ok(Some(Message::Binary(b))) => match PairFrame::from_wire(&b) {
                    Ok(f) => break f.pair,
                    Err(e) => return refuse(&mut ws, ErrorCode::BadRequest, format!("the first frame must be a pairing request: {e}"), CloseCode::Protocol),
                },
                Ok(Some(Message::Close(_))) => return,
                Ok(Some(_)) => return refuse(&mut ws, ErrorCode::BadRequest, "every frame is binary".into(), CloseCode::Protocol),
            }
        };
        match cfg.auth.pair(addr, &request.code, &request.name) {
            Ok(p) => {
                let frame = PairedFrame { paired: Paired { device_id: p.device_id, token: p.token.expose().to_string(), scope: p.scope.as_str().into() } };
                if let Ok(b) = frame.to_wire() {
                    let _ = send_bytes(&mut ws, b);
                }
                close(&mut ws, CloseCode::Normal, "paired");
            }
            Err(PairError::Blocked(ms)) => refuse(&mut ws, ErrorCode::RateLimited, format!("too many pairing attempts; try again in {} s", ms.div_ceil(1000)), CloseCode::Policy),
            Err(PairError::Refused) => refuse(&mut ws, ErrorCode::Unauthorized, "the code is not valid: wrong, expired or already used".into(), CloseCode::Policy),
            Err(PairError::BadName) => refuse(&mut ws, ErrorCode::BadRequest, "the device name must be 1 to 64 characters".into(), CloseCode::Protocol),
            Err(PairError::Internal) => refuse(&mut ws, ErrorCode::Internal, "pairing failed on the host".into(), CloseCode::Error),
        }
    }

    /// A command whose answer is still to come: whose id it is given back with, and what the audit line will say.
    struct Pending {
        theirs: RequestId,
        kind: &'static str,
        target: Option<String>,
        digest: String,
        /// Not audited when it is answered: a read on the local channel (ADR 0139 item 7), or one answered here, audited there and then.
        quiet: bool,
    }

    /// The id a command is answered with here, put back as the client's own (`theirs`) like the Host's answers are. With the client's id in
    /// its place, the answer would be taken for the one of a Host's command that happens to have the same number (card MOE-1106).
    fn answered_here(asked: &mut HashMap<RequestId, Pending>, client: &moe_host::hub::InProcess, theirs: RequestId) -> RequestId {
        let id = client.spare_id();
        asked.insert(id, Pending { theirs, kind: "", target: None, digest: String::new(), quiet: true });
        id
    }

    fn serve_device(mut ws: Ws, session: Session, hub: &Hub, cfg: &Config, stop: &AtomicBool, registry: &Arc<Registry>) {
        let auth = session.auth().clone();
        // The handshake: the client's hello first.
        let deadline = Instant::now() + HELLO_WITHIN;
        let hello = loop {
            if stop.load(Ordering::Acquire) || session.is_closed() || Instant::now() > deadline {
                return close(&mut ws, CloseCode::Away, "no hello");
            }
            match next(&mut ws) {
                Err(Ended::Gone) => return,
                Err(Ended::TooBig) => return close(&mut ws, CloseCode::Size, "frame_too_large"),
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
        let mut client = hub.connect_in_process().named(if session.is_local() { moe_host::hub::LOCAL } else { &session.device_id });
        let (head_seq, resumed) = client.attach(hello.resume_from, now_ms());
        tracing::info!(device = %session.device_id, client = ?hello.client, version = version.0, head_seq, ?resumed, "client connected");
        let welcome = WelcomeFrame { welcome: Welcome { protocol_min: *served.start(), protocol_max: *served.end(), head_seq, scope: session.scope_now().ok().map(|s| s.as_str().to_string()) } };
        if !welcome.to_wire().is_ok_and(|b| send_bytes(&mut ws, b).is_ok()) {
            return;
        }

        // Hub ids are the hub's; the client's are its own, put back in the answer. Everything told with an id goes through here.
        let mut asked: HashMap<RequestId, Pending> = HashMap::new();
        let mut looked = Instant::now();
        let views = cfg.remote.upgrade().and_then(|r| r.views());
        let mut seen_views = 0;
        let mut mux = Mux::new(&session.device_id, cfg.streams.clone(), registry.clone()).with_roots(cfg.project_roots.clone()).with_views(views.clone());
        // Forwarded ports (card #607): what this connection has told its client is listening, and whether the device may forward at all.
        let ports = cfg.streams.ports.clone();
        let mut told: HashSet<(u16, u32)> = HashSet::new();
        let mut can_forward = session.scope_now().is_ok_and(|s| s == Scope::Control);
        let mut waiting = POLL;
        loop {
            if stop.load(Ordering::Acquire) {
                close(&mut ws, CloseCode::Away, "daemon stopping");
                break;
            }
            // A revoke closes the socket now (same process) or within `revalidate` (another process), and every stream with it. A
            // downgrade closes the streams whose kind needs more than the device has now.
            let due = looked.elapsed() >= cfg.revalidate;
            let revoked = session.is_closed()
                || (due
                    && match session.scope_now() {
                        Err(_) => true,
                        Ok(scope) => {
                            can_forward = scope == Scope::Control;
                            if !can_forward {
                                audit_dropped(&auth, ports.drop_device(&session.device_id, "downgraded"));
                            }
                            for (event, kind) in mux.enforce(scope) {
                                auth.audit_for(&session, "stream_close", AuditResult::Denied, Some(format!("stream:{kind}")), None);
                                hub.tell(client.client_id(), event, now_ms());
                            }
                            false
                        }
                    });
            if revoked {
                audit_dropped(&auth, ports.drop_device(&session.device_id, "revoked"));
                if !mux.is_empty() {
                    auth.audit_for(&session, "stream_close", AuditResult::Denied, Some(format!("streams:{}", mux.len())), Some("revoked".into()));
                    // Their backends (a terminal's shell) die now, before the socket closes.
                    mux.close_all();
                }
                close(&mut ws, CloseCode::Policy, "revoked");
                break;
            }
            if due {
                looked = Instant::now();
            }
            // A chunked upload no piece reached for a minute is dropped from memory, whoever's it was.
            cfg.uploads.sweep(Instant::now());
            // Ports: an allow whose process went is over (its streams end on this very turn); a new listener is offered, to a device that may forward.
            let (offers, gone) = ports.refresh(false);
            audit_dropped(&auth, gone);
            if can_forward {
                for o in crate::ports::unannounced(&mut told, &offers) {
                    hub.tell(client.client_id(), Event::PortDetected { port: o.port, process: Some(o.process), session: o.session }, now_ms());
                }
            }
            if let Some(views) = views.as_deref().filter(|v| v.version() != seen_views) {
                seen_views = views.version();
                hub.tell(client.client_id(), Event::ViewsChanged { views: views.list_for(if can_forward { Scope::Control } else { Scope::Read }) }, now_ms());
            }
            // The streams' turn: what their backends have, within the clients' credit; then what they consumed, granted back.
            let pumped = mux.pump();
            let want = if pumped.busy { BUSY_POLL } else { POLL };
            if want != waiting {
                waiting = want;
                let _ = ws.get_ref().set_read_timeout(Some(waiting));
            }
            if pumped.frames.into_iter().any(|f| send_bytes(&mut ws, f.encode()).is_err()) {
                break;
            }
            for kind in pumped.ended {
                auth.audit_for(&session, "stream_close", AuditResult::Ok, Some(format!("stream:{kind}")), Some("ended".into()));
            }
            for event in pumped.events {
                hub.tell(client.client_id(), event, now_ms());
            }
            for mut env in client.poll() {
                match &mut env.event {
                    Event::Reply { id, .. } | Event::Error { id: Some(id), .. } => {
                        if let Some(p) = asked.remove(id) {
                            let result = if matches!(env.event, Event::Reply { .. }) { AuditResult::Ok } else { AuditResult::Error };
                            if !p.quiet {
                                auth.audit_for(&session, p.kind, result, p.target, Some(p.digest));
                            }
                            if let Event::Reply { id, .. } | Event::Error { id: Some(id), .. } = &mut env.event {
                                *id = p.theirs;
                            }
                        }
                    }
                    _ => {}
                }
                if send_envelope(&mut ws, &env).is_err() {
                    break;
                }
            }
            let message = match next(&mut ws) {
                Err(Ended::Gone) => break,
                Err(Ended::TooBig) => {
                    auth.audit_for(&session, "frame", AuditResult::Denied, Some("too_large".into()), None);
                    close(&mut ws, CloseCode::Size, "frame_too_large");
                    break;
                }
                Ok(None) => continue,
                Ok(Some(m)) => m,
            };
            let tell = |client: &moe_host::hub::InProcess, event: Event| hub.tell(client.client_id(), event, now_ms());
            let refused = |client: &moe_host::hub::InProcess, id: Option<RequestId>, error: ProtoError| tell(client, Event::Error { id, error });
            match message {
                Message::Binary(b) => {
                    let digest = sha256_hex(&b);
                    match Frame::parse(&b) {
                        Ok(Frame::Stream(frame)) => {
                            let Ok(scope) = session.scope_now() else {
                                close(&mut ws, CloseCode::Policy, "revoked");
                                break;
                            };
                            let stream = frame.stream;
                            let outcome = if session.take_stream_frame() {
                                mux.data(scope, frame)
                            } else if mux.close(stream) {
                                // The frame is dropped, so the stream's sequence would break: the stream ends here.
                                auth.audit_for(&session, "stream", AuditResult::RateLimited, Some(format!("stream:{stream}")), Some(digest.clone()));
                                refused(&client, None, ProtoError::new(ErrorCode::RateLimited, "too many stream frames; the stream is closed"));
                                tell(&client, Event::StreamClosed { stream, reason: Some("rate_limited".into()) });
                                Ok(())
                            } else {
                                Err(Fault::Unknown(stream))
                            };
                            if let Err(fault) = outcome {
                                report(&auth, &session, &client, hub, None, fault, Some(digest));
                            }
                            if mux.strays() > MAX_STRAY_FRAMES {
                                auth.audit_for(&session, "stream", AuditResult::Denied, Some("too_many_unknown_streams".into()), None);
                                close(&mut ws, CloseCode::Policy, "too_many_unknown_streams");
                                break;
                            }
                        }
                        Ok(Frame::Message(_)) => match CommandFrame::from_wire(&b) {
                            Ok(frame) if frame.v != version => refused(&client, Some(answered_here(&mut asked, &client, frame.id)), ProtoError::new(ErrorCode::UnsupportedProtocol, format!("this connection speaks protocol {}", version.0))),
                            Ok(mut frame) => {
                                let theirs = frame.id;
                                frame.id = answered_here(&mut asked, &client, theirs);
                                let (kind, target) = (frame.command.kind(), policy::target_of(&frame.command));
                                let deny = |code: ErrorCode, result: AuditResult, message: String| {
                                    auth.audit_for(&session, kind, result, target.clone(), Some(digest.clone()));
                                    refused(&client, Some(frame.id), ProtoError::new(code, message));
                                };
                                let Ok(scope) = session.scope_now() else {
                                close(&mut ws, CloseCode::Policy, "revoked");
                                break;
                            };
                                // A credit or a close is flow control, not a new piece of work: it draws on the stream bucket, so a busy stream
                                // cannot be starved of credit by (or starve) the command allowance.
                                let in_budget = if matches!(frame.command, Command::StreamCredit { .. } | Command::CloseStream { .. }) { session.take_stream_frame() } else { session.take_command() };
                                if !in_budget {
                                    deny(ErrorCode::RateLimited, AuditResult::RateLimited, "too many commands; slow down".into());
                                } else if let Some(why) = policy::refusal(scope, &frame.command).filter(|_| !session.is_local()) {
                                    deny(ErrorCode::Forbidden, AuditResult::Denied, why);
                                } else if let Some(cwd) = policy::cwd_of(&frame.command).filter(|cwd| !session.is_local() && !inside_a_project(cfg, cwd)) {
                                    deny(ErrorCode::Forbidden, AuditResult::Denied, format!("{cwd} is not a project folder; a free-form working directory is available only on the host itself"));
                                } else if let Some(answer) = upload_command(&cfg.uploads, &session.device_id, &frame.command) {
                                    let result = if answer.is_ok() { AuditResult::Ok } else { AuditResult::Denied };
                                    // `UploadFinish` is the one that reaches the Host: the whole, as the one-frame upload it stands for.
                                    match answer {
                                        Ok(Some(whole)) => {
                                            asked.remove(&frame.id);
                                            let ours = client.send(whole);
                                            asked.insert(ours, Pending { theirs, kind, target, digest, quiet: false });
                                        }
                                        Ok(None) => {
                                            auth.audit_for(&session, kind, result, target, Some(digest));
                                            tell(&client, Event::Reply { id: frame.id, reply: Reply::Ack });
                                        }
                                        Err(error) => {
                                            auth.audit_for(&session, kind, result, target, Some(digest));
                                            refused(&client, Some(frame.id), error);
                                        }
                                    }
                                } else if let Some(answer) = port_command(&ports, &session.device_id, &frame.command) {
                                    let (result, target) = match &answer {
                                        Ok((_, target)) => (AuditResult::Ok, Some(target.clone())),
                                        Err(_) => (AuditResult::Denied, target),
                                    };
                                    auth.audit_for(&session, kind, result, target, Some(digest));
                                    tell(&client, match answer {
                                        Ok((reply, _)) => Event::Reply { id: frame.id, reply },
                                        Err(error) => Event::Error { id: Some(frame.id), error },
                                    });
                                } else if let Some(answer) = views.as_deref().and_then(|v| v.command(&frame.command, scope)) {
                                    let result = if answer.is_ok() { AuditResult::Ok } else { AuditResult::Error };
                                    auth.audit_for(&session, kind, result, target, Some(digest));
                                    tell(&client, match answer {
                                        Ok(reply) => Event::Reply { id: frame.id, reply },
                                        Err(error) => Event::Error { id: Some(frame.id), error },
                                    });
                                } else if let Some(answer) = stream_command(&mut mux, scope, &frame.command) {
                                    match answer {
                                        Ok(reply) => {
                                            auth.audit_for(&session, kind, AuditResult::Ok, target, Some(digest));
                                            if let Some(reply) = reply {
                                                tell(&client, Event::Reply { id: frame.id, reply });
                                            } else {
                                                asked.remove(&frame.id);
                                            }
                                        }
                                        Err(Answer::Refused(error)) => {
                                            let result = if error.code == ErrorCode::Busy || error.code == ErrorCode::Forbidden { AuditResult::Denied } else { AuditResult::Error };
                                            auth.audit_for(&session, kind, result, target, Some(digest));
                                            refused(&client, Some(frame.id), error);
                                        }
                                        Err(Answer::Fault(fault)) => report(&auth, &session, &client, hub, Some(frame.id), fault, Some(digest)),
                                    }
                                    if mux.strays() > MAX_STRAY_FRAMES {
                                        close(&mut ws, CloseCode::Policy, "too_many_unknown_streams");
                                        break;
                                    }
                                } else if crate::admin::is_admin_command(&frame.command) || (session.is_local() && matches!(frame.command, Command::RevokeDevice { .. }) && cfg.remote.strong_count() > 0) {
                                    administer(&cfg.remote, &session, hub, Asked { cid: client.client_id(), id: frame.id, command: frame.command, target, digest: Some(digest) }, || ());
                                } else if let Some(reply) = device_admin(&auth, &session, &frame.command) {
                                    let result = if reply.is_ok() { AuditResult::Ok } else { AuditResult::Denied };
                                    auth.audit_for(&session, kind, result, target, Some(digest));
                                    tell(&client, match reply {
                                        Ok(reply) => Event::Reply { id: frame.id, reply },
                                        Err(error) => Event::Error { id: Some(frame.id), error },
                                    });
                                } else {
                                    let quiet = policy::goes_on(&frame.command) || session.is_local() && policy::need(&frame.command) == policy::Need::Read;
                                    asked.remove(&frame.id);
                                    let ours = client.send(frame.command);
                                    asked.insert(ours, Pending { theirs, kind, target, digest, quiet });
                                }
                            }
                            Err((id, error)) => refused(&client, id.map(|id| answered_here(&mut asked, &client, id)), error),
                        },
                        Err(e) => refused(&client, None, ProtoError::new(ErrorCode::BadRequest, e.to_string())),
                    }
                }
                Message::Close(_) => break,
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
                Message::Text(_) => {
                    refused(&client, None, ProtoError::new(ErrorCode::BadRequest, "every frame is binary; text frames are not part of the protocol"));
                    for env in client.poll() {
                        let _ = send_envelope(&mut ws, &env);
                    }
                    close(&mut ws, CloseCode::Protocol, "bad_request");
                    break;
                }
            }
        }
        // The connection ended (the client went, the socket broke, the daemon stopped): its streams end with it, and a terminal's shell is
        // killed as `mux` drops. A revoke already logged and emptied them.
        if !mux.is_empty() {
            auth.audit_for(&session, "stream_close", AuditResult::Ok, Some(format!("streams:{}", mux.len())), Some("disconnected".into()));
        }
        drop(mux);
        // What the Host did not answer before this connection ended is in the log as such.
        for (_, p) in asked.into_iter().filter(|(_, p)| !p.quiet) {
            auth.audit_for(&session, p.kind, AuditResult::Unanswered, p.target, Some(p.digest));
        }
    }

    /// The chunked-upload commands (card #730), kept here and not in the Host: a piece is a frame's worth of a device's own bytes. `Ok(None)` is
    /// a piece taken, `Ok(Some(c))` the finished upload as the command the Host stores; `None` for every other command.
    pub(crate) fn upload_command(uploads: &crate::uploads::Uploads, device: &str, cmd: &Command) -> Option<Result<Option<Command>, ProtoError>> {
        let now = Instant::now();
        match cmd {
            Command::UploadChunk { upload_id, index, data } => Some(uploads.chunk(device, upload_id, *index, data, now).map(|()| None)),
            Command::UploadFinish { .. } => Some(uploads.finish(device, cmd, now).map(Some)),
            _ => None,
        }
    }

    /// The port commands, answered here (the Host knows nothing of ports): `None` for every other command. The text is the audit target:
    /// the port and the process, so the log says what was forwarded (ADR 0049 section 6).
    pub(crate) fn port_command(ports: &Arc<Ports>, device: &str, cmd: &Command) -> Option<Result<(Reply, String), ProtoError>> {
        let off = || ProtoError::new(ErrorCode::NotAvailable, "port forwarding is off on this daemon (it is started with --forward-ports)");
        Some(match cmd {
            Command::ForwardPort { .. } | Command::UnforwardPort { .. } if !ports.is_on() => Err(off()),
            Command::ForwardPort { port } => ports.allow(device, *port).map(|o| (Reply::Ack, format!("port:{}:{}", o.port, o.process))),
            Command::UnforwardPort { port } => ports
                .unallow(device, *port)
                .map(|d| (Reply::Ack, format!("port:{}:{} ({})", d.port, d.process, d.why)))
                .ok_or_else(|| ProtoError::new(ErrorCode::NotFound, format!("port {port} is not forwarded for this device"))),
            _ => return None,
        })
    }

    /// Ends of allows, in the audit log with the device, the port and the process.
    fn audit_dropped(auth: &Auth, dropped: Vec<Dropped>) {
        for d in dropped {
            let mut e = AuditEntry::new("forward_end", AuditResult::Ok);
            e.device_id = Some(d.device);
            e.target = Some(format!("port:{}:{} ({})", d.port, d.process, d.why));
            auth.audit(e);
        }
    }

    /// What a stream command came to when it did not simply work.
    enum Answer {
        Refused(ProtoError),
        Fault(Fault),
    }

    /// The stream commands, answered here (the Host knows nothing of streams): `None` for every other command. `Ok(None)` is a success
    /// with no reply (a credit is flow control, acknowledged by the bytes that follow).
    fn stream_command(mux: &mut Mux, scope: Scope, cmd: &Command) -> Option<Result<Option<Reply>, Answer>> {
        Some(match cmd {
            Command::OpenStream { port, kind } => mux.open(kind.as_deref(), *port, scope).map(|(opened, _)| Some(Reply::StreamOpened(opened))).map_err(Answer::Refused),
            Command::CloseStream { stream } => {
                if mux.close(*stream) {
                    Ok(Some(Reply::Ack))
                } else {
                    Err(Answer::Fault(mux.stray_fault(*stream)))
                }
            }
            Command::StreamCredit { stream, bytes } => mux.credit(scope, *stream, *bytes).map(|()| None).map_err(Answer::Fault),
            // A terminal stream's resize (its tab is `stream:<id>`); the Host's own tabs go on to the Host.
            Command::TermResize { tab, cols, rows } => {
                let stream = moe_proto::mux::term_stream_of(tab)?;
                mux.resize(scope, stream, *cols, *rows).map(|()| Some(Reply::Ack)).map_err(|e| match e {
                    ResizeError::Fault(f) => Answer::Fault(f),
                    ResizeError::Refused(e) => Answer::Refused(e),
                })
            }
            _ => return None,
        })
    }

    /// Tells the client what a stream fault was (an error, and for a stream closed by it, the close) and audits it.
    fn report(auth: &Auth, session: &Session, client: &moe_host::hub::InProcess, hub: &Hub, id: Option<RequestId>, fault: Fault, digest: Option<String>) {
        let now = now_ms();
        let (stream, error) = match &fault {
            Fault::Unknown(stream) => (*stream, ProtoError::new(ErrorCode::NotFound, format!("stream {stream} is not open"))),
            Fault::Closed { stream, reason } => {
                let code = if *reason == "forbidden" { ErrorCode::Forbidden } else { ErrorCode::BadRequest };
                (*stream, ProtoError::new(code, format!("stream {stream} closed: {reason}")))
            }
        };
        auth.audit_for(session, "stream", AuditResult::Denied, Some(format!("stream:{stream}")), digest);
        hub.tell(client.client_id(), Event::Error { id, error }, now);
        if let Fault::Closed { reason, .. } = fault {
            hub.tell(client.client_id(), Event::StreamClosed { stream, reason: Some(reason.into()) }, now);
        }
    }

    /// `cwd` is a project folder or inside one. The remote client never picks any other directory (ADR 0049 section 7.12).
    fn inside_a_project(cfg: &Config, cwd: &str) -> bool {
        let path = std::path::Path::new(cwd);
        // A `..` could walk out of the folder it starts in; no remote path needs one.
        if !path.is_absolute() || path.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            return false;
        }
        cfg.project_roots.as_ref().is_some_and(|roots| roots().iter().any(|r| path.starts_with(r)))
    }

    /// A command of [`crate::admin`], and where its answer goes.
    pub(crate) struct Asked {
        pub(crate) cid: u64,
        pub(crate) id: RequestId,
        pub(crate) command: Command,
        pub(crate) target: Option<String>,
        pub(crate) digest: Option<String>,
    }

    /// Answers a command of [`crate::admin`] from a thread of its own: it may wait for the person, the network or a server's threads. `told` runs
    /// once the answer is in the hub.
    pub(crate) fn administer(remote: &crate::remote::RemoteRef, session: &Session, hub: &Hub, asked: Asked, told: impl FnOnce() + Send + 'static) {
        let Asked { cid, id, command, target, digest } = asked;
        let kind = command.kind();
        let (auth, by, out, remote) = (session.auth().clone(), session.actor(), hub.clone(), remote.clone());
        let work = move || {
            let answer = match remote.upgrade() {
                Some(remote) => crate::admin::answer(&remote, &by, &command),
                None => Err(ProtoError::new(ErrorCode::NotAvailable, "this Moe does not answer for its devices here")),
            };
            // The person's own look at the page is no news in the history the page shows.
            let quiet = matches!(by, crate::auth::Actor::Local) && matches!(command, Command::GetRemoteAccess | Command::ListDeviceHistory { .. } | Command::ListConnections | Command::ListMachines) || matches!(command, Command::ListPeers | Command::ListDesignFiles { .. });
            if !quiet {
                auth.audit_by(&by, kind, if answer.is_ok() { AuditResult::Ok } else { AuditResult::Error }, target, digest);
            }
            let event = match answer {
                Ok(reply) => Event::Reply { id, reply },
                Err(error) => {
                    tracing::info!(%id, kind, code = ?error.code, reason = ?error.reason, "command about devices refused");
                    Event::Error { id: Some(id), error }
                }
            };
            out.tell(cid, event, now_ms());
            told();
        };
        if let Err(e) = std::thread::Builder::new().name("moe-devices".into()).spawn(work) {
            hub.tell(cid, Event::Error { id: Some(id), error: ProtoError::new(ErrorCode::Internal, e.to_string()) }, now_ms());
        }
    }

    /// The commands about devices, answered here (the Host knows nothing of them). `None` for every other command.
    pub(crate) fn device_admin(auth: &Auth, session: &Session, cmd: &Command) -> Option<Result<Reply, ProtoError>> {
        let failed = crate::admin::admin_error;
        // The names and the addresses of the devices are for who controls this Moe (ADR 0143).
        let full = session.scope_now().is_ok_and(|s| s == Scope::Control);
        let info = |d: crate::auth::DeviceView| DeviceInfo {
            device_id: d.id,
            scope: d.scope.as_str().into(),
            name: full.then_some(d.name),
            paired_at: full.then_some(d.created_at),
            last_seen: full.then_some(d.last_seen),
            last_address: d.last_addr.filter(|_| full),
        };
        match cmd {
            Command::ListDevices => Some(Ok(Reply::Devices(DevicesReply { devices: auth.devices().into_iter().map(info).collect() }))),
            Command::RevokeDevice { device_id } => Some(auth.revoke(device_id, &session.actor()).map(|_| Reply::Ack).map_err(failed)),
            Command::GrantScope { device_id, scope } => Some(auth.grant(device_id, scope, &session.actor()).map(|_| Reply::Ack).map_err(failed)),
            _ => None,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::net::Role;

        #[test]
        fn only_127_0_0_1_binds() {
            let auth = crate::auth::Auth::new(moe_db::Db::memory().unwrap(), crate::auth::system_clock(), crate::auth::AuthConfig::default(), None);
            for bad in ["0.0.0.0:0", "192.168.1.5:0", "[::]:0", "[::1]:0", "10.0.0.1:7000", "127.0.0.2:0"] {
                let addr: SocketAddr = bad.parse().unwrap();
                assert!(matches!(bind(addr, Hub::default(), Config::new(auth.clone(), Role::Main)), Err(BindError::NotLoopback(a)) if a == addr), "{bad} must be refused");
            }
            let server = start(Hub::default(), 0, Config::new(auth, Role::Main)).unwrap();
            assert_eq!(server.addr().ip(), std::net::IpAddr::V4(Ipv4Addr::LOCALHOST));
        }
    }
}
