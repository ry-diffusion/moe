//! Card #546 (ADR 0049 section 7.1, ADR 0064 item 4): the desktop's Settings action turns the listener on through `Remote`, the one owner
//! shared with `moe-daemon run --listen`. Each rule has a test: loopback only, refusal with no paired device, off by default with no
//! environment switch, the prompt before the bind (cancel and failure bind nothing), turning off closes the sockets at once, and a revoke
//! deletes the secret from the file and closes the device's socket in the same step. The store is a file under a temporary directory; the
//! user's own data directory is never opened.

#![allow(unsafe_code)] // `std::env::set_var` in one test

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::policy::Scope;
use moe_daemon::remote::{EnableError, LocalAuth, LocalAuthResult, Remote};
use moe_host::hub::Hub;
use moe_proto::{ClientKind, Hello, HelloFrame, ProtoVersion, WelcomeFrame};
use tungstenite::client::IntoClientRequest as _;
use tungstenite::{Message, WebSocket};

/// The prompt, answered by the test; it counts how many times it was asked and whether a listener already existed when it was.
struct FakePrompt {
    answer: Mutex<LocalAuthResult>,
    asked: AtomicUsize,
    /// Set by the test to the address probe: called inside `confirm`, to see that nothing is bound yet.
    probe: Mutex<Option<Box<dyn Fn() -> bool + Send>>>,
    bound_while_asking: Mutex<Option<bool>>,
}

impl FakePrompt {
    fn new(answer: LocalAuthResult) -> Arc<Self> {
        Arc::new(Self { answer: Mutex::new(answer), asked: AtomicUsize::new(0), probe: Mutex::new(None), bound_while_asking: Mutex::new(None) })
    }
    fn says(&self, a: LocalAuthResult) {
        *self.answer.lock().unwrap() = a;
    }
}

impl LocalAuth for FakePrompt {
    fn confirm(&self, _: &str) -> LocalAuthResult {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if let Some(p) = self.probe.lock().unwrap().as_ref() {
            *self.bound_while_asking.lock().unwrap() = Some(p());
        }
        self.answer.lock().unwrap().clone()
    }
}

struct Rig {
    _dir: moe_tmp::TempPath,
    db_path: std::path::PathBuf,
    auth: Arc<Auth>,
    remote: Arc<Remote>,
    prompt: Arc<FakePrompt>,
}

fn rig(answer: LocalAuthResult, available: bool) -> Rig {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = moe_tmp::TempPath::dir(&format!("remote-546-{}", N.fetch_add(1, Ordering::SeqCst)));
    let db_path = dir.path().join("moe.db");
    let db = moe_db::Db::open(&db_path).unwrap();
    let auth = Auth::new(db, system_clock(), AuthConfig::default(), None);
    let prompt = FakePrompt::new(answer);
    let remote = Remote::new(auth.clone(), Hub::default(), Arc::new(|| vec!["/projects/app".into()]), 0, prompt.clone(), available);
    Rig { _dir: dir, db_path, auth, remote, prompt }
}

fn pair(r: &Rig, name: &str) -> String {
    pair_with_hash(r, name).0
}

/// The token and the hash the store keeps for it.
fn pair_with_hash(r: &Rig, name: &str) -> (String, String) {
    let (code, _) = r.auth.issue_code(Scope::Control).unwrap();
    let p = r.auth.pair(IpAddr::V4(Ipv4Addr::LOCALHOST), &code.expose(), name).unwrap();
    (p.token.expose().to_string(), p.token.hash().as_hex().to_string())
}

fn connect(addr: SocketAddr, token: &str) -> WebSocket<TcpStream> {
    let tcp = TcpStream::connect(addr).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let mut req = format!("ws://{addr}/v1").into_client_request().unwrap();
    req.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
    let (mut ws, _) = tungstenite::client(req, tcp).expect("upgrade");
    let hello = HelloFrame { hello: Hello { protocol: ProtoVersion(1), client: ClientKind::Desktop, resume_from: None } };
    ws.send(Message::Binary(hello.to_wire().unwrap().into())).unwrap();
    loop {
        if let Message::Binary(b) = ws.read().unwrap() {
            WelcomeFrame::from_wire(&b).expect("a welcome");
            return ws;
        }
    }
}

fn closed(ws: &mut WebSocket<TcpStream>) -> bool {
    loop {
        match ws.read() {
            Ok(Message::Close(_)) | Err(_) => return true,
            Ok(_) => {}
        }
    }
}

fn refuses_connections(addr: SocketAddr) -> bool {
    TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err()
}

#[test]
fn it_is_off_until_asked_and_no_environment_variable_turns_it_on() {
    // Every spelling someone might try; none of them is read, and the typed preference alone opens nothing either.
    // SAFETY: nothing else in this test binary reads these variables; they are set only to show that no code path looks at them.
    for k in ["MOE_REMOTE", "MOE_REMOTE_ENABLED", "MOE_LISTEN", "MOE_DAEMON_LISTEN", "REMOTE_ENABLED"] {
        unsafe { std::env::set_var(k, "1") };
    }
    let r = rig(LocalAuthResult::Approved, true);
    pair(&r, "phone");
    moe_host::settings::set_remote_enabled(true);
    assert_eq!(r.remote.addr(), None, "constructing a Remote and a stored 'on' preference bind nothing");
    assert_eq!(r.prompt.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn it_binds_loopback_only_after_the_prompt_approved() {
    let r = rig(LocalAuthResult::Approved, true);
    let token = pair(&r, "phone");
    let remote = r.remote.clone();
    *r.prompt.probe.lock().unwrap() = Some(Box::new(move || remote.addr().is_some()));
    let addr = r.remote.enable().expect("enabled");
    assert_eq!(addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST), "127.0.0.1 and nothing else");
    assert_eq!(r.remote.addr(), Some(addr));
    assert_eq!(*r.prompt.bound_while_asking.lock().unwrap(), Some(false), "nothing was bound while the prompt was up: it comes first");
    assert_eq!(r.prompt.asked.load(Ordering::SeqCst), 1);
    // It serves: the paired device gets in.
    let _ws = connect(addr, &token);
    assert_eq!(r.remote.enable(), Err(EnableError::AlreadyOn), "a second click opens no second listener and asks nothing");
    assert_eq!(r.prompt.asked.load(Ordering::SeqCst), 1);
}

#[test]
fn it_refuses_with_no_paired_device_and_does_not_even_prompt() {
    let r = rig(LocalAuthResult::Approved, true);
    assert_eq!(r.remote.enable(), Err(EnableError::NoDevice));
    assert_eq!((r.remote.addr(), r.prompt.asked.load(Ordering::SeqCst)), (None, 0));
}

#[test]
fn a_cancelled_or_failed_prompt_binds_nothing() {
    let r = rig(LocalAuthResult::Cancelled, true);
    pair(&r, "phone");
    assert_eq!(r.remote.enable(), Err(EnableError::Cancelled));
    assert_eq!(r.remote.addr(), None);
    r.prompt.says(LocalAuthResult::Failed("no passcode set".into()));
    assert_eq!(r.remote.enable(), Err(EnableError::AuthFailed("no passcode set".into())));
    assert_eq!(r.remote.addr(), None);
    assert_eq!(r.prompt.asked.load(Ordering::SeqCst), 2);
    // The refusals are in the audit log (the host as the actor), and the screen can try again.
    let lines = r.auth.audit_lines(10);
    assert_eq!(lines.iter().filter(|l| l.kind == "remote_enable" && l.result == "denied").count(), 2);
    r.prompt.says(LocalAuthResult::Approved);
    assert!(r.remote.enable().is_ok());
}

#[test]
fn a_build_that_does_not_offer_the_action_refuses_before_anything_else() {
    let r = rig(LocalAuthResult::Approved, false);
    pair(&r, "phone");
    assert_eq!(r.remote.enable(), Err(EnableError::Unavailable));
    assert_eq!((r.remote.addr(), r.prompt.asked.load(Ordering::SeqCst)), (None, 0));
}

#[test]
fn turning_off_closes_the_listener_and_every_open_socket_at_once() {
    let r = rig(LocalAuthResult::Approved, true);
    let (t1, t2) = (pair(&r, "phone"), pair(&r, "laptop"));
    let addr = r.remote.enable().unwrap();
    let (mut a, mut b) = (connect(addr, &t1), connect(addr, &t2));
    r.remote.disable();
    assert_eq!(r.remote.addr(), None);
    assert!(closed(&mut a) && closed(&mut b), "both open sockets are closed");
    assert!(refuses_connections(addr), "and the port no longer accepts");
    // Off needs no prompt, and on again asks again.
    assert_eq!(r.prompt.asked.load(Ordering::SeqCst), 1);
    r.remote.enable().unwrap();
    assert_eq!(r.prompt.asked.load(Ordering::SeqCst), 2);
}

#[test]
fn revoke_deletes_the_secret_from_the_file_and_closes_that_devices_socket_in_one_step() {
    let r = rig(LocalAuthResult::Approved, true);
    let keep = pair(&r, "keeper");
    let (doomed, hash) = pair_with_hash(&r, "doomed");
    let addr = r.remote.enable().unwrap();
    let (mut k, mut d) = (connect(addr, &keep), connect(addr, &doomed));
    // The hash is in the file now (read through a second connection to the same file).
    let on_disk = |h: &str| moe_db::Db::open_read_only(&r.db_path).unwrap().devices().unwrap().iter().any(|row| row.token_hash == h);
    assert!(on_disk(&hash), "the doomed device's hash is stored");
    let gone = r.remote.revoke("doomed").unwrap();
    assert_eq!(gone.name, "doomed");
    assert!(!on_disk(&hash), "the secret is gone from the disk");
    assert!(closed(&mut d), "and its open socket was closed by the same call");
    assert_eq!(r.remote.devices().len(), 1);
    // The token is dead for new connections, the other device still works, and the listener stays up.
    let tcp = TcpStream::connect(addr).unwrap();
    let mut req = format!("ws://{addr}/v1").into_client_request().unwrap();
    req.headers_mut().insert("Authorization", format!("Bearer {doomed}").parse().unwrap());
    assert!(tungstenite::client(req, tcp).is_err(), "the revoked token no longer upgrades");
    assert!(r.remote.addr().is_some());
    k.send(Message::Ping(vec![1].into())).unwrap();
}

#[test]
fn revoking_the_last_device_also_closes_the_listener() {
    let r = rig(LocalAuthResult::Approved, true);
    let token = pair(&r, "only");
    let addr = r.remote.enable().unwrap();
    let mut ws = connect(addr, &token);
    r.remote.revoke("only").unwrap();
    assert!(closed(&mut ws));
    assert_eq!(r.remote.addr(), None, "a listener needs a paired device");
    assert!(refuses_connections(addr));
}

/// Belt and braces for "no environment variable turns it on": the listener's own code never reads the environment.
#[test]
fn the_listener_code_reads_no_environment_variable() {
    for file in ["remote.rs", "net.rs"] {
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file)).unwrap();
        assert!(!text.contains("env::var") && !text.contains("env!("), "{file} reads the environment");
    }
}
