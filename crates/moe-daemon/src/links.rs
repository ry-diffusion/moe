//! The mesh (card MOE-1293, ADR 0192): a Moe that no device reaches opens itself through one that they do reach.
//!
//! The one that offers itself dials out to the other, the hub, and keeps that line open (`/v1/link`). When a device asks the hub for it
//! (`/v1/to/<id>`), the hub says so on the line, and the Moe that offers itself dials once more (`/v1/link/<number>`) and serves the protocol
//! on that connection as it does on its own listener. The hub only carries the bytes: it reads nothing of them, and each connection has a
//! socket of its own, so a slow one holds nobody else.
//!
//! Who may do what: the hub lets in its own paired devices, with their token and scope. The Moe that offers itself takes the hub's word for
//! who asks and with which scope, applies its own rules and limits to it (a device that comes through a hub is never the local user), and
//! writes it in its own log. Its person turns that on at its own screen, and turning it off closes what came through.

use std::collections::HashMap;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use moe_host::central::{Central, Whose};
use moe_host::local::Stream;
use moe_host::run_task::remote::OfAccount;
use moe_host::ws_client::{Secret, WsConfig};
use moe_proto::{LinkAsk, Peer, Through};
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

use crate::audit::{AuditEntry, AuditResult};
use crate::auth::Session;
use crate::devbox::{self, Tunnel};
use crate::net::{self, MAX_FRAME};
use crate::policy::Scope;
use crate::remote::Remote;

pub(crate) type Ws = WebSocket<Stream>;

const PING: Duration = Duration::from_secs(15);
/// A line that said nothing for this long is gone.
const SILENCE: Duration = Duration::from_secs(45);
/// How long a device waits for the Moe it asked for to dial back.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// How often a thread that waits looks at whether it should end.
const LOOK: Duration = Duration::from_millis(200);
const STALL: Duration = Duration::from_secs(10);
const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_LAST: Duration = Duration::from_secs(30);
/// The byte that says the one who dialled back has read the whole answer to its upgrade: what follows is the protocol's.
const GO: u8 = b'+';

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The name of the computer of a paired Moe: `moe-daemon devbox` pairs with this before it.
pub(crate) fn called(device: &str) -> String {
    device.strip_prefix("Moe on ").unwrap_or(device).to_string()
}

/// The header with what a Moe runs on, on both sides of the line.
pub(crate) const KIND: &str = "X-Moe-Kind";
const KINDS: [&str; 4] = ["mac", "windows", "linux", "server"];

/// What this Moe runs on. A Linux with no screen is a server.
pub(crate) fn kind_here() -> &'static str {
    let screen = || ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|v| std::env::var_os(v).is_some());
    match () {
        () if cfg!(target_os = "macos") => "mac",
        () if cfg!(windows) => "windows",
        () if screen() => "linux",
        () => "server",
    }
}

/// What the other side said it is, when that is one of those.
pub(crate) fn kind_said(headers: &tungstenite::http::HeaderMap) -> Option<&'static str> {
    let said = headers.get(KIND)?.to_str().ok()?;
    KINDS.into_iter().find(|k| *k == said)
}

// ---- the hub -----------------------------------------------------------------------------------------------------------------

/// The Moes that offer themselves through this one.
#[derive(Default)]
pub struct Links(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    last: u64,
    online: HashMap<String, Online>,
    waiting: HashMap<u64, Waiting>,
}

struct Online {
    name: String,
    kind: Option<&'static str>,
    since: i64,
    /// Which arrival this is: a line that ends takes only itself off.
    arrival: u64,
    ask: Sender<LinkAsk>,
    alive: Arc<AtomicBool>,
}

struct Waiting {
    peer: String,
    back: Sender<TcpStream>,
}

/// The way to a Moe that dialled back, good while its line is up.
pub(crate) struct Way {
    back: TcpStream,
    alive: Arc<AtomicBool>,
}

impl Links {
    pub fn peers(&self) -> Vec<Peer> {
        let mut all: Vec<Peer> = hold(&self.0).online.iter().map(|(id, o)| Peer { id: id.clone(), name: o.name.clone(), since: o.since, away: false, kind: o.kind.map(Into::into) }).collect();
        all.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        all
    }

    /// Asks `peer` to dial back for the device of `session`. `None` when it is not on the line or did not come in time.
    pub(crate) fn open(&self, peer: &str, session: &Session, scope: Scope) -> Option<Way> {
        let (back, came) = channel();
        let (number, alive) = {
            let mut inner = hold(&self.0);
            inner.last += 1;
            let number = inner.last;
            let online = inner.online.get(peer)?;
            let ask = LinkAsk { open: number, device: session.device_id.clone(), name: session.name.clone(), scope: scope.as_str().into() };
            online.ask.send(ask).ok()?;
            let alive = online.alive.clone();
            inner.waiting.insert(number, Waiting { peer: peer.into(), back });
            (number, alive)
        };
        let back = came.recv_timeout(ANSWER_WITHIN).ok();
        hold(&self.0).waiting.remove(&number);
        Some(Way { back: back?, alive })
    }

    /// Who waits for `number`, when it was asked of this very `peer`.
    pub(crate) fn waits(&self, number: &str, peer: &str) -> Option<Sender<TcpStream>> {
        let number = number.parse().ok()?;
        let mut inner = hold(&self.0);
        inner.waiting.get(&number).filter(|w| w.peer == peer)?;
        inner.waiting.remove(&number).map(|w| w.back)
    }

    fn arrive(&self, session: &Session, kind: Option<&'static str>) -> (u64, Receiver<LinkAsk>, Arc<AtomicBool>) {
        let (ask, asked) = channel();
        let alive = Arc::new(AtomicBool::new(true));
        let mut inner = hold(&self.0);
        inner.last += 1;
        let arrival = inner.last;
        // One that was there loses its sender, and its thread ends by that.
        let name = called(&session.name);
        inner.online.insert(session.device_id.clone(), Online { name, kind, since: moe_db::now(), arrival, ask, alive: alive.clone() });
        (arrival, asked, alive)
    }

    fn leave(&self, peer: &str, arrival: u64) {
        let mut inner = hold(&self.0);
        if inner.online.get(peer).is_some_and(|o| o.arrival == arrival) {
            inner.online.remove(peer);
            inner.waiting.retain(|_, w| w.peer != peer);
        }
    }
}

/// One read of a line: `Ok(false)` when nothing came in the socket's own time.
pub(crate) fn heard(ws: &mut Ws) -> Result<Option<Message>, ()> {
    match ws.read() {
        Ok(m) => Ok(Some(m)),
        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => Ok(None),
        Err(_) => Err(()),
    }
}

/// The line of a Moe that offers itself, on the hub, until one of the two goes. The socket's read timeout is the caller's.
pub(crate) fn serve_line(mut ws: Ws, session: &Session, kind: Option<&'static str>, links: &Links, stop: &AtomicBool, revalidate: Duration) {
    session.auth().is_a_moe(&session.device_id, kind);
    let (arrival, asks, alive) = links.arrive(session, kind);
    session.auth().audit_for(session, "link", AuditResult::Ok, Some("open".into()), None);
    tracing::info!(peer = %session.device_id, "another Moe can be opened through this one");
    let (mut last, mut pinged, mut looked) = (Instant::now(), Instant::now(), Instant::now());
    let why = loop {
        if stop.load(Ordering::Acquire) {
            break "daemon stopping";
        }
        let due = looked.elapsed() >= revalidate;
        if session.is_closed() || (due && session.scope_now() != Ok(Scope::Control)) {
            break "revoked";
        }
        if due {
            looked = Instant::now();
        }
        match asks.try_recv() {
            Ok(ask) => {
                let said = serde_json::to_string(&ask).is_ok_and(|text| ws.send(Message::Text(text.into())).is_ok());
                if !said {
                    break "gone";
                }
            }
            Err(TryRecvError::Disconnected) => break "replaced",
            Err(TryRecvError::Empty) => {}
        }
        if pinged.elapsed() >= PING {
            pinged = Instant::now();
            if ws.send(Message::Ping(tungstenite::Bytes::new())).is_err() {
                break "gone";
            }
        }
        match heard(&mut ws) {
            Err(()) | Ok(Some(Message::Close(_))) => break "gone",
            Ok(Some(_)) => last = Instant::now(),
            Ok(None) if last.elapsed() > SILENCE => break "silent",
            Ok(None) => {}
        }
    };
    alive.store(false, Ordering::Release);
    links.leave(&session.device_id, arrival);
    session.auth().audit_for(session, "link", AuditResult::Ok, Some(why.into()), None);
    tracing::info!(peer = %session.device_id, why, "the other Moe is off the line");
    net::close(&mut ws, CloseCode::Away, why);
}

/// The connection of a Moe that dialled back: once it says it is ready, the socket goes to the thread of the device that waits for it.
pub(crate) fn hand_over(ws: Ws, waiting: &Sender<TcpStream>) {
    let Stream::Tcp(mut tcp) = ws.into_inner() else { return };
    let _ = tcp.set_read_timeout(Some(ANSWER_WITHIN));
    let mut ready = [0];
    if tcp.read_exact(&mut ready).is_ok() && ready[0] == GO {
        let _ = waiting.send(tcp);
    }
}

/// Carries what a device and the Moe it asked for say to each other, until one of them ends it, the device is revoked or has another scope
/// than it came in with, or the line of the other Moe goes.
pub(crate) fn carry(ws: Ws, way: &Way, session: &Session, scope: Scope, stop: &AtomicBool, revalidate: Duration) {
    let Stream::Tcp(device) = ws.into_inner() else { return };
    let mut looked = Instant::now();
    join(&device, &way.back, || {
        if stop.load(Ordering::Acquire) || session.is_closed() || !way.alive.load(Ordering::Acquire) {
            return true;
        }
        if looked.elapsed() < revalidate {
            return false;
        }
        looked = Instant::now();
        session.scope_now() != Ok(scope)
    });
}

/// Bytes both ways, each direction on a thread, until an end closes or `over`. A side that stops reading stops only its own pair.
pub(crate) fn join(a: &TcpStream, b: &TcpStream, mut over: impl FnMut() -> bool) {
    let ended = AtomicBool::new(false);
    for s in [a, b] {
        let _ = s.set_nodelay(true);
        let _ = s.set_read_timeout(Some(LOOK));
        let _ = s.set_write_timeout(Some(STALL));
    }
    let pour = |mut from: &TcpStream, mut to: &TcpStream, over: &mut dyn FnMut() -> bool| {
        let mut buf = vec![0; 64 * 1024];
        while !ended.load(Ordering::Acquire) && !over() {
            match from.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if to.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                Err(_) => break,
            }
        }
        ended.store(true, Ordering::Release);
        let _ = a.shutdown(Shutdown::Both);
        let _ = b.shutdown(Shutdown::Both);
    };
    std::thread::scope(|s| {
        s.spawn(|| pour(b, a, &mut || false));
        pour(a, b, &mut over);
    });
}

// ---- the Moe that offers itself ----------------------------------------------------------------------------------------------

/// Where the hub is: its listener as seen from here, or the central server of the person's account (card MOE-1378), which is no Moe. The first
/// carries the bytes of a connection, the second its messages.
#[derive(Clone, Debug)]
pub enum Place {
    Moe(SocketAddr),
    Central(Central),
}

/// How the hub is reached this time, and the token this Moe has there.
pub struct Reached {
    pub at: Place,
    pub token: Secret,
    pub tunnel: Option<Tunnel>,
}

/// The way to the hub.
pub struct Reach {
    /// Asked before each attempt; it may take as long as `ssh` does, or as the person does to say yes in a browser.
    pub to: Box<dyn Fn(&Asking) -> Result<Reached, String> + Send>,
    /// The hub refused the token: the next time the person turns this on, it pairs again.
    pub forget: Box<dyn Fn() + Send>,
}

/// What a [`Reach`] that has to ask the person does meanwhile: whether it still has to, and where they say yes (`None`: they did).
pub struct Asking<'a> {
    stop: &'a AtomicBool,
    open: &'a dyn Fn(Option<&str>),
}

/// This Moe on the line of another one. Dropping it hangs up, and with that ends every connection that came through.
pub struct Offer {
    machine: String,
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    linked: bool,
    since: i64,
    problem: Option<String>,
    stopped: bool,
    /// How the hub was reached the last time. The way stays the same while this offer lasts, so a client of it comes back by itself.
    hub: Option<(Place, Secret)>,
    /// The other computers of the account, as the central server says them.
    others: Vec<Peer>,
    /// Where the person says yes.
    open: Option<String>,
    /// What the hub runs on, as it said when the line opened.
    kind: Option<&'static str>,
    /// Here so that hanging up ends `ssh` even while the thread waits for it.
    tunnel: Option<Tunnel>,
}

/// The id of the hub in the list of a Moe that offers itself: the line goes both ways.
pub const HUB: &str = "hub";

/// Why a line ended.
enum Fell {
    /// It may work the next time.
    Lost(String),
    /// The hub does not know this Moe any more: only the person here starts it again.
    Refused(String),
}

impl Offer {
    pub(crate) fn start(remote: Weak<Remote>, machine: String, reach: Reach) -> std::io::Result<Self> {
        let offer = Self { machine: machine.clone(), stop: Arc::default(), state: Arc::default() };
        let (stop, state) = (offer.stop.clone(), offer.state.clone());
        std::thread::Builder::new().name("moe-link".into()).spawn(move || {
            let mut wait = RETRY_FIRST;
            while !stop.load(Ordering::Acquire) {
                let began = Instant::now();
                let open = |page: Option<&str>| {
                    {
                        let mut s = hold(&state);
                        s.open = page.map(Into::into);
                        s.problem = None;
                    }
                    // They pressed for it a moment ago, at this computer.
                    if let Some(page) = page
                        && !moe_host::IN_MEMORY_STORE
                        && let Err(error) = moe_host::platform::open_path(page.as_ref())
                    {
                        tracing::info!(%error, "the page of the account did not open by itself");
                    }
                };
                let fell = match (reach.to)(&Asking { stop: &stop, open: &open }) {
                    Ok(at) => stay(&remote, &machine, at, &stop, &state),
                    Err(why) => Fell::Lost(why),
                };
                let refused = matches!(fell, Fell::Refused(_));
                let (Fell::Lost(why) | Fell::Refused(why)) = fell;
                {
                    let mut s = hold(&state);
                    s.linked = false;
                    s.tunnel = None;
                    s.open = None;
                    s.others.iter_mut().for_each(|p| p.away = true);
                    s.problem = Some(why.clone());
                    s.stopped = refused;
                    if refused {
                        s.hub = None;
                    }
                }
                tracing::info!(%machine, %why, refused, "off the line of the other Moe");
                if refused {
                    if let Some(remote) = remote.upgrade() {
                        remote.forget_through(&machine);
                    }
                    return (reach.forget)();
                }
                if began.elapsed() > SILENCE {
                    wait = RETRY_FIRST;
                }
                let end = Instant::now() + wait;
                while Instant::now() < end && !stop.load(Ordering::Acquire) {
                    std::thread::sleep(LOOK);
                }
                wait = (wait * 2).min(RETRY_LAST);
            }
        })?;
        Ok(offer)
    }

    /// Another Moe, for the window of this one, by its id in [`Offer::others`]: with the token this one has at the hub, the person here is one
    /// of its devices.
    pub fn way_to(&self, id: &str) -> Option<WsConfig> {
        let s = hold(&self.state);
        match s.hub.as_ref()? {
            (Place::Moe(addr), token) if id == HUB => Some(WsConfig::new(addr.to_string(), token.clone())),
            (Place::Central(at), token) if s.others.iter().any(|p| p.id == id) => Some(WsConfig::of_account(at.clone(), id, token.clone())),
            _ => None,
        }
    }

    /// Gives a computer of the account a name, there: every device of the person shows it then.
    pub(crate) fn name(&self, id: &str, name: &str) -> Result<(), String> {
        let to = hold(&self.state).hub.clone();
        let Some((at @ Place::Central(_), token)) = to else { return Err("the line to the account is not up".into()) };
        let why = |fell: Fell| match fell {
            Fell::Refused(why) | Fell::Lost(why) => why,
        };
        let (mut ws, _) = dial(&at, &format!("/v1/name/{id}"), Some(&token)).map_err(why)?;
        let _ = ws.get_ref().set_read_timeout(Some(ANSWER_WITHIN));
        ws.send(Message::text(serde_json::json!({ "name": name }).to_string())).map_err(|e| e.to_string())?;
        match heard(&mut ws) {
            Ok(Some(Message::Text(_))) => {
                moe_host::run_task::remote::renamed(id, name);
                Ok(())
            }
            _ => Err("the account did not take the name".into()),
        }
    }

    /// Who else is on the other side: the hub, or the computers of the account.
    pub(crate) fn others(&self) -> Vec<Peer> {
        let s = hold(&self.state);
        if Central::parse(&self.machine).is_some() {
            return s.others.clone();
        }
        vec![Peer { id: HUB.into(), name: self.machine.clone(), since: s.since, away: !s.linked, kind: s.kind.map(Into::into) }]
    }

    /// Whether this Moe is in an account, and not on the line of another Moe.
    pub(crate) fn is_of_account(&self) -> bool {
        Central::parse(&self.machine).is_some()
    }

    pub fn through(&self) -> Through {
        let s = hold(&self.state);
        Through { machine: self.machine.clone(), linked: s.linked, problem: s.problem.clone(), stopped: s.stopped, open: s.open.clone() }
    }
}

impl Drop for Offer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        hold(&self.state).tunnel = None;
        if self.is_of_account() {
            moe_host::run_task::remote::set_of_account(Vec::new());
        }
    }
}

/// How the machine `host` is reached: the `ssh` of the person, and the token of this Moe there, asked for once if there is none.
pub(crate) fn by_ssh(remote: &Weak<Remote>, host: String) -> Reach {
    let (remote, theirs, there) = (remote.clone(), remote.clone(), host.clone());
    let forget = move || {
        if let Some(r) = theirs.upgrade()
            && let Err(e) = devbox::forget(&r.tokens(), r.data_dir(), &there)
        {
            tracing::warn!(error = %e, "the token another Moe refused could not be forgotten");
        }
    };
    // One port for as long as this lasts: whoever is on the hub through it finds it again after `ssh` starts over.
    let port = std::cell::OnceCell::new();
    let to = move |_: &Asking| {
        let (ssh, tokens, dir) = {
            let r = remote.upgrade().ok_or("this Moe is closing")?;
            (r.ssh(), Arc::new(r.tokens()), r.data_dir().to_path_buf())
        };
        let mut setup = devbox::Setup::to_reach(&ssh, &host, tokens.clone(), dir.clone()).map_err(|e| e.to_string())?;
        setup.tunnel_local_port = port.get().copied();
        let token = match devbox::saved_token(&tokens, &dir, &host).map_err(|e| e.to_string())?.0 {
            Some(t) => t,
            None => {
                let (token, _) = devbox::pair(&setup).map_err(|e| e.to_string())?;
                devbox::store_token(&setup, &token).map_err(|e| e.to_string())?;
                Secret::new(&token)
            }
        };
        let tunnel = devbox::open_tunnel(&setup, Some("cat")).map_err(|e| e.to_string())?;
        let _ = port.set(tunnel.local_port);
        Ok(Reached { at: Place::Moe(SocketAddr::from(([127, 0, 0, 1], tunnel.local_port))), token, tunnel: Some(tunnel) })
    };
    Reach { to: Box::new(to), forget: Box::new(forget) }
}

/// The way to the central server of the person's account. With no token of it there is nothing to reach yet: the person says yes in a browser,
/// signed in there, and this waits for it.
pub(crate) fn by_account(remote: &Weak<Remote>, central: Central) -> Reach {
    let (remote, theirs, there) = (remote.clone(), remote.clone(), central.address());
    let forget = move || {
        if let Some(r) = theirs.upgrade()
            && let Err(e) = r.tokens().delete(&there)
        {
            tracing::warn!(error = %e, "the token the central server refused could not be forgotten");
        }
    };
    let to = move |asking: &Asking| {
        let tokens = remote.upgrade().ok_or("this Moe is closing")?.tokens();
        let had = tokens.get(&central.address()).map_err(|e| e.to_string())?;
        let token = match had {
            Some(t) => t,
            None => {
                let token = join_account(&central, asking)?;
                tokens.set(&central.address(), &token).map_err(|e| e.to_string())?;
                token
            }
        };
        Ok(Reached { at: Place::Central(central.clone()), token, tunnel: None })
    };
    Reach { to: Box::new(to), forget: Box::new(forget) }
}

/// `moe-daemon account <address>`: the same for a computer with no screen. The page is told with `tell`, to be opened anywhere, and the token kept
/// for the daemon, which goes on the line when it starts.
pub fn sign_in(central: &Central, tokens: &moe_host::token_store::TokenStore, tell: &dyn Fn(&str)) -> Result<(), String> {
    let open = |page: Option<&str>| page.into_iter().for_each(tell);
    let token = join_account(central, &Asking { stop: &AtomicBool::new(false), open: &open })?;
    tokens.set(&central.address(), &token).map(|_| ()).map_err(|e| e.to_string())
}

/// Asks to be of the account of whoever says yes, and gives the token of this computer there.
fn join_account(central: &Central, asking: &Asking) -> Result<Secret, String> {
    #[derive(serde::Deserialize)]
    struct Said {
        open: Option<String>,
        token: Option<String>,
    }
    let ended = |_: Fell| "the server of the account does not answer".to_string();
    let (mut ws, _) = dial(&Place::Central(central.clone()), "/v1/ask", None).map_err(ended)?;
    let _ = ws.get_ref().set_read_timeout(Some(LOOK));
    let hello = serde_json::json!({ "name": crate::devbox::this_computer(), "kind": kind_here() });
    ws.send(Message::text(hello.to_string())).map_err(|e| e.to_string())?;
    let mut last = Instant::now();
    while !asking.stop.load(Ordering::Acquire) && last.elapsed() < SILENCE {
        match heard(&mut ws) {
            Err(()) | Ok(Some(Message::Close(_))) => return Err("nobody said yes in time".into()),
            Ok(Some(Message::Text(text))) => {
                last = Instant::now();
                match serde_json::from_str::<Said>(&text) {
                    // It is opened in a browser: only an address of that very server.
                    Ok(Said { open: Some(open), .. }) if open.starts_with(&format!("{}/#", central.address())) => (asking.open)(Some(&open)),
                    Ok(Said { token: Some(token), .. }) if !token.is_empty() => {
                        (asking.open)(None);
                        return Ok(Secret::new(token));
                    }
                    _ => return Err("the server of the account said something this Moe does not know; update Moe".into()),
                }
            }
            Ok(Some(_)) => last = Instant::now(),
            Ok(None) => {}
        }
        let _ = ws.flush();
    }
    Err("turned off".into())
}

/// At the start of Moe, away from its thread: the keychain may take a moment. See [`Remote::resume`].
pub(crate) fn resume(remote: &Arc<Remote>) {
    let remote = remote.clone();
    let start = move || {
        remote.resume(|machine| {
            if let Some(central) = Central::parse(machine) {
                let known = remote.tokens().get(&central.address()).ok()?.is_some();
                return known.then(|| by_account(&Arc::downgrade(&remote), central));
            }
            let host = crate::machines::address(machine).ok()?;
            let known = devbox::saved_token(&remote.tokens(), remote.data_dir(), &host).ok()?.0.is_some();
            known.then(|| by_ssh(&Arc::downgrade(&remote), host))
        });
    };
    if let Err(error) = std::thread::Builder::new().name("moe-link-start".into()).spawn(start) {
        tracing::warn!(%error, "no thread to open through the other machine again");
    }
}

/// Dials `path` of the hub. The answer to the upgrade is the last thing the hub says before what `path` is for.
fn dial(at: &Place, path: &str, token: Option<&Secret>) -> Result<(Ws, Option<&'static str>), Fell> {
    use tungstenite::client::IntoClientRequest as _;
    let lost = |e: String| Fell::Lost(e);
    let (url, stream) = match at {
        Place::Central(central) => (central.socket(path), central.connect(ANSWER_WITHIN).map_err(|e| lost(e.to_string()))?),
        Place::Moe(addr) => {
            // `addr` is the near end of an `ssh` that never got through.
            let no_way = |e: std::io::Error| if e.kind() == ErrorKind::ConnectionRefused { "ssh does not get there".into() } else { e.to_string() };
            let tcp = TcpStream::connect_timeout(addr, ANSWER_WITHIN).map_err(|e| lost(no_way(e)))?;
            let _ = tcp.set_nodelay(true);
            let _ = tcp.set_read_timeout(Some(ANSWER_WITHIN));
            (format!("ws://{addr}{path}"), Stream::Tcp(tcp))
        }
    };
    let _ = stream.set_write_timeout(Some(STALL));
    let mut req = url.into_client_request().map_err(|e| lost(e.to_string()))?;
    if let Some(token) = token {
        let mut value = tungstenite::http::HeaderValue::from_str(&format!("Bearer {}", token.expose())).map_err(|_| Fell::Refused("the token is not one".into()))?;
        value.set_sensitive(true);
        req.headers_mut().insert("Authorization", value);
    }
    req.headers_mut().insert(KIND, tungstenite::http::HeaderValue::from_static(kind_here()));
    match tungstenite::client::client_with_config(req, stream, Some(config())) {
        Ok((ws, said)) => Ok((ws, kind_said(said.headers()))),
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r))) => match r.status().as_u16() {
            401 | 403 => Err(Fell::Refused("the other Moe does not take this one any more".into())),
            404 => Err(lost("the Moe there is older than this one; update it".into())),
            s => Err(lost(format!("the other Moe answered HTTP {s}"))),
        },
        Err(e) => Err(lost(e.to_string())),
    }
}

/// A `ssh` that was just started takes a moment to listen.
fn dial_retrying(at: &Place, token: &Secret, stop: &AtomicBool) -> Result<(Ws, Option<&'static str>), Fell> {
    let end = Instant::now() + ANSWER_WITHIN;
    loop {
        match dial(at, net::LINK_PATH, Some(token)) {
            Err(Fell::Lost(_)) if matches!(at, Place::Moe(_)) && Instant::now() < end && !stop.load(Ordering::Acquire) => std::thread::sleep(LOOK),
            other => return other,
        }
    }
}

fn stay(remote: &Weak<Remote>, machine: &str, at: Reached, stop: &Arc<AtomicBool>, state: &Mutex<State>) -> Fell {
    let Reached { at, token, tunnel } = at;
    {
        let mut s = hold(state);
        s.tunnel = tunnel;
        // Hung up while `ssh` was starting: nobody else would end it.
        if stop.load(Ordering::Acquire) {
            s.tunnel = None;
        }
    }
    let (mut ws, kind) = match dial_retrying(&at, &token, stop) {
        Ok(on) => on,
        Err(fell) => return fell,
    };
    let _ = ws.get_ref().set_read_timeout(Some(LOOK));
    {
        let mut s = hold(state);
        s.linked = true;
        s.since = moe_db::now();
        s.problem = None;
        s.hub = Some((at.clone(), token.clone()));
        s.kind = kind;
    }
    tracing::info!(%machine, "this Moe can be opened through the other one");
    // Ends what came through when the line does, also on the way out of here.
    struct Up(Arc<AtomicBool>);
    impl Drop for Up {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let up = Up(Arc::default());
    let mut last = Instant::now();
    loop {
        if stop.load(Ordering::Acquire) {
            net::close(&mut ws, CloseCode::Away, "turned off");
            return Fell::Lost("turned off".into());
        }
        match heard(&mut ws) {
            Err(()) => return Fell::Lost("the line fell".into()),
            Ok(Some(Message::Close(f))) => {
                let why = f.map_or_else(String::new, |f| f.reason.to_string());
                return if why == "revoked" { Fell::Refused("the other Moe does not take this one any more".into()) } else { Fell::Lost(format!("the other Moe hung up: {why}")) };
            }
            Ok(Some(Message::Text(text))) => {
                last = Instant::now();
                if let Ok(Computers { machines }) = serde_json::from_str(&text) {
                    // Who gets a link of a view comes by here, to this computer.
                    let me = machines.iter().find(|m| m.here).map(|m| m.id.clone());
                    if let (Place::Central(central), Some(me), Some(views)) = (&at, me, remote.upgrade().and_then(|r| r.views())) {
                        views.set_door(Some(format!("{}/v/#{me}.", central.address())));
                    }
                    let others = machines.into_iter().filter(|m| !m.here);
                    let (of, others): (Vec<_>, Vec<Peer>) = others.map(|m| (OfAccount { id: m.id.clone(), host: m.host.clone().unwrap_or_else(|| m.label.clone()), name: m.label.clone() }, m.into())).unzip();
                    // Each of them may run the tasks of a project (ADR 0206).
                    moe_host::run_task::remote::set_of_account(of);
                    hold(state).others = others;
                    continue;
                }
                if let (Place::Central(central), Ok(Belongs { account })) = (&at, serde_json::from_str(&text)) {
                    if let Some(remote) = remote.upgrade() {
                        remote.is_of(Some(Whose { name: account.name, at: central.address(), photo: account.photo }));
                    }
                    continue;
                }
                let ask = match serde_json::from_str::<LinkAsk>(&text) {
                    Ok(ask) => Caller::Device(ask),
                    // Only the central server has guests: a hub knows its devices, and a view is not shared through one.
                    Err(_) if matches!(at, Place::Central(_)) => match serde_json::from_str::<GuestAsk>(&text) {
                        Ok(GuestAsk { open, site: Some(pass), .. }) => Caller::Site(open, pass),
                        Ok(GuestAsk { open, guest: true, .. }) => Caller::Guest(open),
                        _ => continue,
                    },
                    Err(_) => continue,
                };
                let (remote, machine, at, token, over) = (remote.clone(), machine.to_string(), at.clone(), token.clone(), up.0.clone());
                let work = move || answer(&remote, &machine, &at, &token, &ask, &over);
                if let Err(e) = std::thread::Builder::new().name("moe-link-conn".into()).spawn(work) {
                    tracing::error!(error = %e, "no thread for a device that came through the other Moe");
                }
            }
            Ok(Some(_)) => last = Instant::now(),
            Ok(None) if last.elapsed() > SILENCE => return Fell::Lost("the other Moe went silent".into()),
            Ok(None) => {}
        }
        // A pong is queued by the read and goes out with the next write.
        let _ = ws.flush();
    }
}

/// The computers of the account, as the central server says them on the line whenever one comes or goes.
#[derive(serde::Deserialize)]
struct Computers {
    machines: Vec<Computer>,
}

/// Whose the account is, as it says when the line opens and when they change their name or photo.
#[derive(serde::Deserialize)]
struct Belongs {
    account: Person,
}

#[derive(serde::Deserialize)]
struct Person {
    name: String,
    photo: Option<String>,
}

#[derive(serde::Deserialize)]
struct Computer {
    id: String,
    label: String,
    /// What it calls itself. A central server from before MOE-1415 does not say, and there a name is never another.
    host: Option<String>,
    kind: String,
    on: bool,
    at: i64,
    #[serde(default)]
    here: bool,
}

impl From<Computer> for Peer {
    fn from(c: Computer) -> Self {
        let kind = KINDS.contains(&c.kind.as_str()).then_some(c.kind);
        Self { id: c.id, name: c.label, since: c.at / 1000, away: !c.on, kind }
    }
}

fn config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(MAX_FRAME)).max_frame_size(Some(MAX_FRAME))
}

/// Who the other side asks this Moe to dial back for.
enum Caller {
    Device(LinkAsk),
    /// Someone with a link of a view, as they say: the key is in the first thing they send, and the central server does not read it.
    Guest(u64),
    /// One connection of a guest's browser to the app of a view, and what lets them.
    Site(u64, String),
}

#[derive(serde::Deserialize)]
struct GuestAsk {
    open: u64,
    guest: bool,
    #[serde(default)]
    site: Option<String>,
}

/// Dials back for one device, or for a guest of a view, and serves it with this Moe's own rules, for as long as the line is up.
fn answer(remote: &Weak<Remote>, machine: &str, at: &Place, token: &Secret, caller: &Caller, over: &AtomicBool) {
    let back = |open: u64| match dial(at, &format!("{}{open}", net::BACK_PATH), Some(token)) {
        Ok((ws, _)) => Some(ws),
        Err(Fell::Lost(why) | Fell::Refused(why)) => {
            tracing::info!(%machine, %why, "could not dial back for a device");
            None
        }
    };
    let ask = match caller {
        Caller::Device(ask) => ask,
        Caller::Site(open, pass) => {
            let Some(ws) = back(*open) else { return };
            let Some(views) = remote.upgrade().and_then(|r| r.views()) else { return };
            return crate::views::serve_site(ws, &views, pass, over);
        }
        Caller::Guest(open) => {
            let Some(ws) = back(*open) else { return };
            let Some((views, auth)) = remote.upgrade().and_then(|r| Some((r.views()?, r.auth().clone()))) else { return };
            return crate::views::serve_guest(ws, &views, over, &|what| {
                auth.audit(AuditEntry { target: Some(what.into()), ..AuditEntry::new("view_guest", AuditResult::Ok) });
            });
        }
    };
    let Some(scope) = Scope::parse(&ask.scope) else { return };
    let Some(ws) = back(ask.open) else { return };
    // A Moe carries the bytes, so the device is at the other end of this very socket. The central server passes messages on.
    let ws = match at {
        Place::Central(_) => ws,
        Place::Moe(_) => {
            let mut stream = ws.into_inner();
            if stream.write_all(&[GO]).and_then(|()| stream.flush()).is_err() {
                return;
            }
            WebSocket::from_raw_socket(stream, Role::Server, Some(config()))
        }
    };
    let Some(remote) = remote.upgrade() else { return };
    let session = remote.auth().guest_session(&ask.device, &format!("{} ({machine})", ask.name), scope);
    let (hub, cfg) = (remote.hub().clone(), crate::remote::config(&remote));
    drop(remote);
    net::serve_guest(ws, session, &hub, &cfg, over);
}
