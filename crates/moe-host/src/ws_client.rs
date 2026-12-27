//! The native client's WebSocket transport (card #604, ADR 0049 section 9 phase D, ADR 0063): [`WsClient`] speaks the daemon's `/v1` and is
//! a [`Client`] like the in-process one, so the screens that read a `BoardMirror` or a `SessionMirror` do not know which host they read.
//!
//! One background thread owns the socket. It connects with the device's token in the upgrade request (never in a message), sends the `hello`
//! (protocol [`PROTOCOL`], frozen at v1) with `resume_from` set to the last `seq` it saw, reads the `welcome`, and then moves frames: commands
//! out, envelopes in. When the link breaks it reconnects with a growing pause and resumes; the daemon either replays what was missed or sends
//! `Resync`, and the mirrors refetch (they already do that for the in-process client).
//!
//! Rules that are not obvious:
//! * **A command is never replayed.** What was in flight when the link broke, and what is sent while it is down, gets an `Error` envelope
//!   (`not_available`, `seq` 0) at once; the caller decides whether to ask again. A message sent twice would be worse than one that failed.
//! * **A refused token ends the connection** ([`Link::Refused`]). Trying again with the same token cannot work, so nothing retries and the
//!   screen can ask for another one.
//! * **The local channel** ([`WsConfig::local`], ADR 0139) is the same protocol over a Unix socket, with no token. A link of it that broke
//!   means the Host's process ended, so the next `hello` asks for a `Resync` instead of resuming by the `seq` of a run that is gone.
//! * **The token is a [`Secret`]**: `Debug` prints `<redacted>`, it has no `Display`, it is read once to build the upgrade header (marked
//!   sensitive) and is never logged or written anywhere by this module.

use std::net::{TcpStream, ToSocketAddrs as _};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::local::Stream;
use moe_proto::wire::{Frame, StreamFrame};
use moe_proto::client::Client;
pub use moe_proto::client::{Link, Refusal};
use moe_proto::{ClientKind, Command, CommandFrame, Envelope, ErrorCode, Event, Hello, HelloFrame, PROTOCOL, ProtoError, RequestId, WelcomeFrame};
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::CloseFrame;
use tungstenite::{Message, WebSocket};

/// A device token. Printing it (`Debug`) shows `<redacted>`; there is no `Display`; [`Secret::expose`] is the only way to the text.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// What to connect to. `addr` is `host:port` (the daemon listens on loopback; a remote host is reached through a tunnel).
#[derive(Clone)]
pub struct WsConfig {
    pub addr: String,
    pub token: Secret,
    /// The local channel's socket; `addr` and `token` are not used then.
    pub local: Option<PathBuf>,
    /// The central server that `addr`, a path, is of: another computer of the account.
    pub central: Option<crate::central::Central>,
    pub client: ClientKind,
    /// The pause before the first retry, doubled up to `backoff_max`.
    pub backoff_min: Duration,
    pub backoff_max: Duration,
}

impl std::fmt::Debug for WsConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WsConfig").field("addr", &self.addr).field("token", &self.token).finish_non_exhaustive()
    }
}

impl WsConfig {
    pub fn new(addr: impl Into<String>, token: Secret) -> Self {
        Self { addr: addr.into(), token, local: None, central: None, client: ClientKind::Desktop, backoff_min: Duration::from_millis(250), backoff_max: Duration::from_secs(10) }
    }

    /// The computer `id` of the account at `central`, as the one whose token this is.
    pub fn of_account(central: crate::central::Central, id: &str, token: Secret) -> Self {
        Self { central: Some(central), ..Self::new(format!("/v1/to/{id}"), token) }
    }

    /// The Moe that owns the store on this computer, by its socket ([`crate::local::socket_path`]). Trying costs next to nothing, so it tries often.
    pub fn local(socket: PathBuf) -> Self {
        Self { local: Some(socket), backoff_min: Duration::from_millis(100), backoff_max: Duration::from_secs(1), ..Self::new("this computer", Secret::new("")) }
    }
}

/// Called (from the connection thread) whenever envelopes are waiting, so a UI can pull. Optional.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// The client half of `Transport::WebSocket`.
pub struct WsClient {
    out: Sender<(RequestId, Command)>,
    inbox: Receiver<Envelope>,
    link: Arc<Mutex<Link>>,
    stop: Arc<AtomicBool>,
    next_id: u64,
    thread: Option<JoinHandle<()>>,
    addr: String,
    frames: Receiver<StreamFrame>,
    send: Sender<StreamFrame>,
}

impl std::fmt::Debug for WsClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WsClient").field("addr", &self.addr).field("link", &self.link()).finish_non_exhaustive()
    }
}

impl WsClient {
    /// Starts connecting in the background and returns at once; [`WsClient::link`] says how it is going.
    pub fn connect(cfg: WsConfig, waker: Option<Waker>) -> Self {
        let (out, out_rx) = channel();
        let (in_tx, inbox) = channel();
        let (frame_tx, frames) = channel();
        let (send_tx, to_send) = channel();
        let link = Arc::new(Mutex::new(Link::Connecting));
        let stop = Arc::new(AtomicBool::new(false));
        let addr = cfg.addr.clone();
        let ctx = Ctx { cfg, out: out_rx, inbox: in_tx, frames: frame_tx, to_send, link: link.clone(), stop: stop.clone(), waker };
        let thread = std::thread::Builder::new().name("moe-ws-client".into()).spawn(move || ctx.run()).ok();
        if thread.is_none() {
            *link.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Link::Refused(Refusal::Other("the connection thread did not start".into()));
        }
        Self { out, inbox, frames, send: send_tx, link, stop, next_id: 1, thread, addr }
    }

    pub fn link(&self) -> Link {
        self.link.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.link(), Link::Connected { .. })
    }

    pub fn addr(&self) -> &str {
        &self.addr
    }
}

impl Client for WsClient {
    fn send(&mut self, cmd: Command) -> RequestId {
        let id = RequestId(self.next_id);
        self.next_id += 1;
        // The thread is gone only after a refusal or a drop; the caller learns it from the same channel as every other failure.
        let _ = self.out.send((id, cmd));
        id
    }

    fn poll(&mut self) -> Vec<Envelope> {
        let mut all = Vec::new();
        while let Ok(env) = self.inbox.try_recv() {
            all.push(env);
        }
        all
    }

    fn link(&self) -> Option<Link> {
        Some(WsClient::link(self))
    }

    fn frames(&mut self) -> Vec<StreamFrame> {
        self.frames.try_iter().collect()
    }

    fn send_frame(&mut self, frame: StreamFrame) {
        let _ = self.send.send(frame);
    }
}

impl Drop for WsClient {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Reads the socket this often, so the loop notices a command to send, a stop and a ping due.
const POLL: Duration = Duration::from_millis(25);
/// How long one turn of the loop waits for a socket that is full, before it reads again.
const WRITES_WITHIN: Duration = Duration::from_millis(2);
const HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);
const PING_EVERY: Duration = Duration::from_secs(15);
/// No frame at all for this long (a ping would have been answered): the link is dead.
const SILENCE: Duration = Duration::from_secs(60);

/// Whether the socket only had no time for it: what it did not take is kept, in order, for the next turn.
fn is_late(e: &tungstenite::Error) -> bool {
    use std::io::ErrorKind::{Interrupted, TimedOut, WouldBlock};
    matches!(e, tungstenite::Error::Io(e) if matches!(e.kind(), WouldBlock | TimedOut | Interrupted))
}

/// Puts it on the socket, or behind what waits there already. True when something waits.
fn put(ws: &mut Ws, message: Message) -> Result<bool, String> {
    match ws.send(message) {
        Ok(()) => Ok(false),
        Err(e) if is_late(&e) => Ok(true),
        Err(e) => Err(e.to_string()),
    }
}

enum Ended {
    Stopped,
    Refused(Refusal),
    Lost(String),
    /// Nobody serves the local channel.
    #[cfg_attr(not(unix), allow(dead_code))] // Windows has no local channel until stage 8.
    Absent,
}

type Ws = WebSocket<Stream>;

struct Ctx {
    cfg: WsConfig,
    out: Receiver<(RequestId, Command)>,
    inbox: Sender<Envelope>,
    frames: Sender<StreamFrame>,
    to_send: Receiver<StreamFrame>,
    link: Arc<Mutex<Link>>,
    stop: Arc<AtomicBool>,
    waker: Option<Waker>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

impl Ctx {
    fn set(&self, link: Link) {
        // A Host that stays away is found out again every second; that is no news to wake the window for.
        if std::mem::replace(&mut *self.link.lock().unwrap_or_else(std::sync::PoisonError::into_inner), link.clone()) != link {
            self.wake();
        }
    }

    fn wake(&self) {
        if let Some(w) = &self.waker {
            w();
        }
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn deliver(&self, env: Envelope) {
        let _ = self.inbox.send(env);
        self.wake();
    }

    /// The answer a command gets when the link cannot carry it.
    fn fail(&self, id: RequestId, why: &str) {
        let error = ProtoError::new(ErrorCode::NotAvailable, format!("not connected to the host: {why}"));
        self.deliver(Envelope { v: PROTOCOL, seq: 0, ts: now_ms(), event: Event::Error { id: Some(id), error } });
    }

    fn fail_queued(&self, why: &str) {
        while let Ok((id, _)) = self.out.try_recv() {
            self.fail(id, why);
        }
    }

    fn run(self) {
        let mut last_seq: Option<u64> = None;
        let mut attempt: u32 = 0;
        let mut pause = self.cfg.backoff_min;
        loop {
            if self.stopping() {
                break;
            }
            let mut pending = Vec::new();
            let ended = self.session(&mut last_seq, &mut pending, &mut attempt, &mut pause);
            match ended {
                Ended::Stopped => break,
                Ended::Refused(r) => {
                    tracing::warn!(addr = %self.cfg.addr, refusal = ?r, "the host refused the connection; not retrying");
                    for id in pending {
                        self.fail(id, "refused");
                    }
                    self.fail_queued("refused");
                    self.set(Link::Refused(r));
                    // Commands sent after this still get an answer, never silence.
                    while !self.stopping() {
                        match self.out.recv_timeout(POLL) {
                            Ok((id, _)) => self.fail(id, "refused"),
                            Err(RecvTimeoutError::Timeout) => {}
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    return;
                }
                ended @ (Ended::Lost(_) | Ended::Absent) => {
                    let (why, link) = match ended {
                        Ended::Lost(why) => (why.clone(), Link::Reconnecting { attempt: attempt + 1, reason: why }),
                        _ => ("no Moe is running".to_string(), Link::Absent),
                    };
                    if link == Link::Absent {
                        tracing::debug!("no Moe on this computer to connect to");
                    } else {
                        tracing::info!(addr = %self.cfg.addr, %why, "the link to the host broke");
                    }
                    for id in pending {
                        self.fail(id, &why);
                    }
                    attempt += 1;
                    self.set(link);
                    // Wait out the pause in slices: a stop ends it, and a command sent meanwhile is answered now.
                    let until = Instant::now() + pause;
                    while Instant::now() < until && !self.stopping() {
                        self.fail_queued(&why);
                        std::thread::sleep(POLL);
                    }
                    pause = (pause * 2).min(self.cfg.backoff_max);
                }
            }
        }
        self.set(Link::Stopped);
    }

    /// One connection, from the TCP connect to its end.
    fn session(&self, last_seq: &mut Option<u64>, pending: &mut Vec<RequestId>, attempt: &mut u32, pause: &mut Duration) -> Ended {
        let mut ws = match self.open() {
            Ok(ws) => ws,
            Err(e) => return e,
        };
        // Ahead of every run: the hub answers it with a `Resync`.
        let resume_from = if self.cfg.local.is_some() { last_seq.map(|_| u64::MAX) } else { *last_seq };
        let hello = HelloFrame { hello: Hello { protocol: PROTOCOL, client: self.cfg.client, resume_from } };
        let sent = hello.to_wire().map_err(|e| e.to_string()).and_then(|b| ws.send(Message::Binary(b.into())).map_err(|e| e.to_string()));
        if let Err(e) = sent {
            return Ended::Lost(e);
        }
        let head_seq = match self.welcome(&mut ws) {
            Ok(h) => h,
            Err(e) => return e,
        };
        *attempt = 0;
        *pause = self.cfg.backoff_min;
        tracing::info!(addr = %self.cfg.addr, head_seq, resume_from = ?*last_seq, "connected to the host");
        self.set(Link::Connected { head_seq });
        // Frames of the streams of the connection before went with them.
        while self.to_send.try_recv().is_ok() {}
        let _ = ws.get_ref().set_read_timeout(Some(POLL));
        // Two that write to each other and read nothing wait for each other: this one goes on reading (card MOE-1385).
        let _ = ws.get_ref().set_write_timeout(Some(WRITES_WITHIN));
        let mut behind = false;
        let mut heard = Instant::now();
        let mut pinged = Instant::now();
        loop {
            if self.stopping() {
                let _ = ws.close(Some(CloseFrame { code: CloseCode::Away, reason: "client closing".into() }));
                let _ = ws.flush();
                return Ended::Stopped;
            }
            loop {
                match self.out.try_recv() {
                    Ok((id, command)) => {
                        let bytes = CommandFrame { v: PROTOCOL, id, command }.to_wire();
                        match bytes {
                            Ok(b) => {
                                // On the wire or not, it fails with the rest of what was in flight.
                                pending.push(id);
                                match put(&mut ws, Message::Binary(b.into())) {
                                    Ok(late) => behind |= late,
                                    Err(e) => return Ended::Lost(e),
                                }
                            }
                            Err(e) => self.fail(id, &format!("the command did not encode: {e}")),
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    // The client was dropped.
                    Err(TryRecvError::Disconnected) => return Ended::Stopped,
                }
            }
            if behind {
                match ws.flush() {
                    Ok(()) => behind = false,
                    Err(e) if is_late(&e) => {}
                    Err(e) => return Ended::Lost(e.to_string()),
                }
            }
            // The rest stays where it is until the socket took what it has.
            while !behind {
                let Ok(frame) = self.to_send.try_recv() else { break };
                match put(&mut ws, Message::Binary(frame.encode().into())) {
                    Ok(late) => behind = late,
                    Err(e) => return Ended::Lost(e),
                }
            }
            if pinged.elapsed() >= PING_EVERY {
                pinged = Instant::now();
                match put(&mut ws, Message::Ping(Vec::new().into())) {
                    Ok(late) => behind |= late,
                    Err(e) => return Ended::Lost(e),
                }
            }
            match ws.read() {
                Ok(Message::Binary(b)) => {
                    heard = Instant::now();
                    match Frame::parse(&b) {
                        Ok(Frame::Message(_)) => match Envelope::from_wire(&b) {
                            Ok(env) => {
                                if env.seq > 0 {
                                    *last_seq = Some(last_seq.map_or(env.seq, |s| s.max(env.seq)));
                                }
                                if let Event::Reply { id, .. } | Event::Error { id: Some(id), .. } = &env.event {
                                    pending.retain(|p| p != id);
                                }
                                self.deliver(env);
                            }
                            Err(e) => tracing::warn!(error = %e, "an envelope from the host did not decode; dropped"),
                        },
                        Ok(Frame::Stream(frame)) => {
                            let _ = self.frames.send(frame);
                            self.wake();
                        }
                        Err(e) => tracing::warn!(error = %e, "a frame from the host did not parse; dropped"),
                    }
                }
                Ok(Message::Close(frame)) => {
                    let why = frame.map_or_else(|| "closed by the host".to_string(), |f| format!("closed by the host: {}", f.reason));
                    // A revoke closes the socket with the reason `revoked`: the token no longer works, so retrying would only spin.
                    if why.ends_with("revoked") {
                        return Ended::Refused(Refusal::Token);
                    }
                    return Ended::Lost(why);
                }
                Ok(Message::Text(_)) => return Ended::Lost("the host sent a text frame (every frame is binary)".into()),
                Ok(_) => heard = Instant::now(),
                Err(e) if is_late(&e) => {
                    if heard.elapsed() > SILENCE {
                        return Ended::Lost("the host went silent".into());
                    }
                }
                Err(e) => return Ended::Lost(e.to_string()),
            }
        }
    }

    /// TCP connect and the HTTP upgrade, with the token in the `Authorization` header.
    fn open(&self) -> Result<Ws, Ended> {
        if let Some(socket) = &self.cfg.local {
            return open_local(socket);
        }
        let (url, stream) = if let Some(central) = &self.cfg.central {
            (central.socket(&self.cfg.addr), central.connect(HANDSHAKE_WITHIN).map_err(|e| Ended::Lost(e.to_string()))?)
        } else {
            let addr = self.cfg.addr.to_socket_addrs().ok().and_then(|mut a| a.next()).ok_or_else(|| Ended::Refused(Refusal::Other(format!("{:?} is not an address (use host:port)", self.cfg.addr))))?;
            let tcp = TcpStream::connect_timeout(&addr, HANDSHAKE_WITHIN).map_err(|e| Ended::Lost(e.to_string()))?;
            let _ = tcp.set_nodelay(true);
            let _ = tcp.set_read_timeout(Some(HANDSHAKE_WITHIN));
            let _ = tcp.set_write_timeout(Some(HANDSHAKE_WITHIN));
            (format!("ws://{addr}/v1"), Stream::Tcp(tcp))
        };
        let mut req = tungstenite::client::IntoClientRequest::into_client_request(url).map_err(|e| Ended::Refused(Refusal::Other(e.to_string())))?;
        let mut value = tungstenite::http::HeaderValue::from_str(&format!("Bearer {}", self.cfg.token.expose())).map_err(|_| Ended::Refused(Refusal::Token))?;
        value.set_sensitive(true);
        req.headers_mut().insert("Authorization", value);
        upgrade(req, stream)
    }

    /// The daemon's `welcome` (or its typed refusal of the `hello`). Returns the head `seq`.
    fn welcome(&self, ws: &mut Ws) -> Result<u64, Ended> {
        let deadline = Instant::now() + HANDSHAKE_WITHIN;
        loop {
            if self.stopping() {
                return Err(Ended::Stopped);
            }
            match ws.read() {
                Ok(Message::Binary(b)) => {
                    if let Ok(w) = WelcomeFrame::from_wire(&b) {
                        let w = w.welcome;
                        if w.protocol_min <= PROTOCOL && PROTOCOL <= w.protocol_max {
                            return Ok(w.head_seq);
                        }
                        return Err(Ended::Refused(Refusal::Protocol(format!("the host speaks protocol {}..={}, this client {}", w.protocol_min.0, w.protocol_max.0, PROTOCOL.0))));
                    }
                    return match Envelope::from_wire(&b).map(|e| e.event) {
                        Ok(Event::Error { error, .. }) if error.code == ErrorCode::UnsupportedProtocol => Err(Ended::Refused(Refusal::Protocol(error.message))),
                        Ok(Event::Error { error, .. }) if matches!(error.code, ErrorCode::Unauthorized | ErrorCode::Forbidden) => Err(Ended::Refused(Refusal::Token)),
                        Ok(Event::Error { error, .. }) => Err(Ended::Lost(error.message)),
                        _ => Err(Ended::Lost("the first frame was not a welcome".into())),
                    };
                }
                Ok(Message::Close(f)) => return Err(Ended::Lost(f.map_or_else(|| "closed before the welcome".into(), |f| f.reason.to_string()))),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {
                    if Instant::now() > deadline {
                        return Err(Ended::Lost("no welcome in time".into()));
                    }
                }
                Err(e) => return Err(Ended::Lost(e.to_string())),
            }
        }
    }
}

/// The HTTP upgrade over a connected stream.
fn upgrade(req: tungstenite::handshake::client::Request, stream: Stream) -> Result<Ws, Ended> {
    match tungstenite::client(req, stream) {
        Ok((ws, _)) => Ok(ws),
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(resp))) => match resp.status().as_u16() {
            401 | 403 => Err(Ended::Refused(Refusal::Token)),
            404 => Err(Ended::Refused(Refusal::Other("that address is not a Moe daemon (no /v1)".into()))),
            // Rate limited or full: the daemon says try later.
            s => Err(Ended::Lost(format!("the host answered HTTP {s}"))),
        },
        Err(e) => Err(Ended::Lost(e.to_string())),
    }
}

/// The local channel: the peer has to be this very user, and no token is sent.
#[cfg(unix)]
fn open_local(socket: &std::path::Path) -> Result<Ws, Ended> {
    use std::io::ErrorKind;
    let unix = std::os::unix::net::UnixStream::connect(socket).map_err(|e| match e.kind() {
        // No file, or the file of a process that is gone.
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => Ended::Absent,
        _ => Ended::Lost(e.to_string()),
    })?;
    crate::local::check_peer(&unix, crate::local::my_uid()).map_err(|why| Ended::Refused(Refusal::Other(why)))?;
    let _ = unix.set_read_timeout(Some(HANDSHAKE_WITHIN));
    let _ = unix.set_write_timeout(Some(HANDSHAKE_WITHIN));
    let req = tungstenite::client::IntoClientRequest::into_client_request("ws://localhost/v1").map_err(|e| Ended::Refused(Refusal::Other(e.to_string())))?;
    upgrade(req, Stream::Unix(unix))
}

#[cfg(not(unix))]
fn open_local(_: &std::path::Path) -> Result<Ws, Ended> {
    Err(Ended::Refused(Refusal::Other("the Moe on this computer cannot be reached on this system yet (ADR 0139)".into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_never_prints() {
        let cfg = WsConfig::new("127.0.0.1:1", Secret::new("s3cr3t-token"));
        for text in [format!("{cfg:?}"), format!("{:?}", cfg.token), format!("{cfg:#?}")] {
            assert!(!text.contains("s3cr3t"), "{text}");
        }
        assert!(format!("{cfg:?}").contains("<redacted>"));
    }

    #[test]
    fn an_address_that_is_not_one_is_refused_for_good() {
        let mut c = WsClient::connect(WsConfig::new("not an address", Secret::new("t")), None);
        let until = Instant::now() + Duration::from_secs(10);
        while !matches!(c.link(), Link::Refused(_)) {
            assert!(Instant::now() < until, "{:?}", c.link());
            std::thread::sleep(Duration::from_millis(10));
        }
        let id = c.send(Command::Ping);
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(env) = c.poll().into_iter().next() {
                assert!(matches!(env.event, Event::Error { id: Some(got), .. } if got == id));
                break;
            }
            assert!(Instant::now() < until, "a command on a refused link gets an error, not silence");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The contract of the first frames (ADR 0063), against a stub of the daemon: the token travels in the upgrade header only, the `hello`
    /// is exactly the frozen v1 one (protocol 1, `resume_from` empty at first), a command is a v1 `CommandFrame` with the client's own id, and
    /// after the link breaks the next `hello` resumes from the last `seq` seen. A command in flight when it broke is answered with an error.
    #[test]
    #[allow(clippy::result_large_err)]
    fn the_first_frames_are_the_v1_contract_and_a_reconnect_resumes_from_the_last_seq() {
        use moe_proto::{ProtoVersion, Welcome};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let stub = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for round in 0..2u64 {
                let (tcp, _) = listener.accept().unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                let auth = std::sync::Arc::new(Mutex::new(String::new()));
                let a = auth.clone();
                let mut ws = tungstenite::accept_hdr(tcp, move |req: &tungstenite::handshake::server::Request, resp| {
                    *a.lock().unwrap() = req.headers().get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
                    Ok(resp)
                })
                .unwrap();
                let Message::Binary(b) = ws.read().unwrap() else { panic!("hello must be binary") };
                let hello = HelloFrame::from_wire(&b).unwrap().hello;
                seen.push((auth.lock().unwrap().clone(), b.to_vec(), hello.resume_from));
                let welcome = WelcomeFrame { welcome: Welcome { protocol_min: ProtoVersion(1), protocol_max: ProtoVersion(1), head_seq: 7, scope: None } };
                ws.send(Message::Binary(welcome.to_wire().unwrap().into())).unwrap();
                if round == 0 {
                    // One event with seq 7, then read the client's command and drop the link without answering it.
                    let env = Envelope { v: PROTOCOL, seq: 7, ts: 1, event: Event::Resync { head_seq: 7 } };
                    ws.send(Message::Binary(env.to_wire().unwrap().into())).unwrap();
                    let Message::Binary(c) = ws.read().unwrap() else { panic!("a command is binary") };
                    let frame = CommandFrame::from_wire(&c).unwrap();
                    assert_eq!((frame.v, frame.id, frame.command), (PROTOCOL, RequestId(1), Command::Ping));
                    drop(ws);
                } else {
                    let _ = ws.read();
                }
            }
            seen
        });
        let mut c = WsClient::connect(WsConfig { backoff_min: Duration::from_millis(20), backoff_max: Duration::from_millis(40), ..WsConfig::new(addr.to_string(), Secret::new("tok-123")) }, None);
        let until = Instant::now() + Duration::from_secs(10);
        while !c.is_connected() {
            assert!(Instant::now() < until, "{:?}", c.link());
            std::thread::sleep(Duration::from_millis(5));
        }
        let ping = c.send(Command::Ping);
        let mut got = Vec::new();
        let until = Instant::now() + Duration::from_secs(10);
        while !got.iter().any(|e: &Envelope| matches!(&e.event, Event::Error { id: Some(i), .. } if *i == ping)) {
            got.extend(c.poll());
            assert!(Instant::now() < until, "no error for the command in flight: {got:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(got.iter().any(|e| e.seq == 7 && matches!(e.event, Event::Resync { .. })), "the daemon's event was delivered: {got:?}");
        let until = Instant::now() + Duration::from_secs(10);
        while !(c.is_connected() && stub_rounds(&c) > 0) {
            assert!(Instant::now() < until, "reconnect: {:?}", c.link());
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(c);
        let seen = stub.join().unwrap();
        assert_eq!(seen[0].0, "Bearer tok-123", "the token is in the upgrade header");
        let first = HelloFrame { hello: Hello { protocol: PROTOCOL, client: ClientKind::Desktop, resume_from: None } }.to_wire().unwrap();
        assert_eq!(seen[0].1, first, "the first hello is byte for byte the frozen v1 one");
        assert!(!seen.iter().any(|(_, bytes, _)| bytes.windows(7).any(|w| w == b"tok-123")), "the token is never in a message");
        assert_eq!(seen[1].2, Some(7), "the second hello resumes from the last seq seen");
    }

    fn stub_rounds(c: &WsClient) -> usize {
        usize::from(matches!(c.link(), Link::Connected { head_seq: 7 }))
    }
}
