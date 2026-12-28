//! Card MOE-1293 (ADR 0192): the mesh, with three Moes that are each a store, a hub and a server of their own: a device paired only with the
//! hub opens the other two through it. No `ssh` runs here (how the hub is reached is the test's own), and the prompt is a fake.

#![allow(clippy::disallowed_methods)] // tests may spawn unnamed threads
#![allow(clippy::result_large_err)] // tungstenite's own refusal

use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::links::{Asking, Place, Reach, Reached};
use moe_daemon::policy::Scope;
use moe_daemon::remote::{EnableError, LocalAuth, LocalAuthResult, Remote};
use moe_host::hub::Hub;
use moe_host::ws_client::Secret;
use moe_proto::{ClientKind, Command, CommandFrame, Envelope, ErrorCode, Event, Hello, HelloFrame, PROTOCOL, ProjectsReply, Reply, RequestId, WelcomeFrame};
use tungstenite::client::IntoClientRequest as _;
use tungstenite::{Message, WebSocket};

struct Prompt(Mutex<LocalAuthResult>);

impl LocalAuth for Prompt {
    fn confirm(&self, _: &str) -> LocalAuthResult {
        self.0.lock().unwrap().clone()
    }
}

pub struct Moe {
    pub remote: Arc<Remote>,
    auth: Arc<Auth>,
    prompt: Arc<Prompt>,
}

impl Moe {
    /// `project` is what its host answers when asked for its projects, so a test sees which Moe it is talking to.
    pub fn new(project: &'static str) -> Self {
        Self::new_in(moe_host::settings::data_dir(), project)
    }

    pub fn new_in(dir: std::path::PathBuf, project: &'static str) -> Self {
        let auth = Auth::new(moe_db::Db::memory().unwrap(), system_clock(), AuthConfig::default(), None);
        let hub = Hub::default();
        let host = hub.clone();
        hub.set_waker(move || {
            for (client, id, command) in host.take_commands() {
                let reply = match command {
                    Command::ListProjects => Ok(ProjectsReply { projects: vec![project.into()], ..Default::default() }.into()),
                    _ => Ok(Reply::Ack),
                };
                host.reply(client, id, reply, 1);
            }
        });
        let prompt = Arc::new(Prompt(Mutex::new(LocalAuthResult::Approved)));
        let remote = Remote::new_in(dir, auth.clone(), hub, Arc::new(move || vec![project.into()]), 0, prompt.clone(), true);
        Self { remote, auth, prompt }
    }

    pub fn pair(&self, scope: Scope, name: &str) -> String {
        let (code, _) = self.auth.issue_code(scope).unwrap();
        self.auth.pair(std::net::Ipv4Addr::LOCALHOST.into(), code.expose(), name).unwrap().token.expose().to_string()
    }

    /// Puts this Moe on the line of `hub`, and waits until it is there. Its id among the peers.
    pub fn joins(&self, hub: &Moe, name: &str) -> String {
        let token = hub.pair(Scope::Control, name);
        self.remote.offer("hub", reach(hub.remote.addr().unwrap(), &token)).unwrap();
        until("the other Moe is on the line", || hub.peer(name).is_some() && self.remote.through().is_some_and(|t| t.linked));
        hub.peer(name).unwrap()
    }

    fn peer(&self, name: &str) -> Option<String> {
        self.remote.links().peers().into_iter().find(|p| p.name == name).map(|p| p.id)
    }

    fn log(&self, kind: &str) -> Vec<(Option<String>, Option<String>, String)> {
        self.auth.audit_lines(200).into_iter().filter(|r| r.kind == kind).map(|r| (r.device_name, r.target, r.result)).collect()
    }
}

fn reach(addr: SocketAddr, token: &str) -> Reach {
    let token = token.to_string();
    Reach { to: Box::new(move |_| Ok(Reached { at: Place::Moe(addr), token: Secret::new(&token), tunnel: None })), forget: Box::new(|| ()) }
}

pub fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct Device(WebSocket<TcpStream>);

/// Opens `path` of the Moe at `at` and says hello; the status when it is refused.
fn open(at: &Moe, path: &str, token: &str) -> Result<Device, u16> {
    open_at(at.remote.addr().unwrap(), path, token)
}

fn open_at(addr: SocketAddr, path: &str, token: &str) -> Result<Device, u16> {
    let tcp = TcpStream::connect(addr).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let mut req = format!("ws://{addr}{path}").into_client_request().unwrap();
    req.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
    let (mut ws, _) = tungstenite::client(req, tcp).map_err(|e| match e {
        tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r)) => r.status().as_u16(),
        other => panic!("{other}"),
    })?;
    let hello = HelloFrame { hello: Hello { protocol: PROTOCOL, client: ClientKind::Desktop, resume_from: None } };
    ws.send(Message::Binary(hello.to_wire().unwrap().into())).unwrap();
    let mut device = Device(ws);
    WelcomeFrame::from_wire(&device.frame().expect("a welcome")).unwrap();
    Ok(device)
}

impl Device {
    fn frame(&mut self) -> Option<Vec<u8>> {
        loop {
            match self.0.read() {
                Ok(Message::Binary(b)) => return Some(b.to_vec()),
                Ok(Message::Ping(_) | Message::Pong(_)) => {}
                Ok(_) | Err(_) => return None,
            }
        }
    }

    fn tell(&mut self, id: u64, command: Command) {
        self.0.send(Message::Binary(CommandFrame { v: PROTOCOL, id: RequestId(id), command }.to_wire().unwrap().into())).unwrap();
    }

    fn ask(&mut self, id: u64, command: Command) -> Result<Reply, ErrorCode> {
        self.tell(id, command);
        loop {
            // A frame of a stream may come between.
            let Ok(env) = Envelope::from_wire(&self.frame().expect("an answer")) else { continue };
            match env.event {
                Event::Reply { id: i, reply } if i.0 == id => return Ok(reply),
                Event::Error { id: Some(i), error } if i.0 == id => return Err(error.code),
                _ => {}
            }
        }
    }

    fn projects(&mut self) -> Vec<String> {
        match self.ask(7, Command::ListProjects) {
            Ok(Reply::Projects(p)) => p.projects,
            other => panic!("{other:?}"),
        }
    }

    /// Whether the other end goes, with nothing more said.
    fn ends(&mut self) -> bool {
        self.0.get_ref().set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let began = Instant::now();
        while self.frame().is_some() {}
        began.elapsed() < Duration::from_secs(4)
    }
}

/// The hub listens, with a phone paired; the token of the phone.
fn hub() -> (Moe, String) {
    let hub = Moe::new("/hub");
    let phone = hub.pair(Scope::Control, "Phone");
    hub.remote.enable().unwrap();
    (hub, phone)
}

#[test]
fn a_device_of_the_hub_opens_each_of_the_others_through_it() {
    let (hub, phone) = hub();
    let (laptop, desk) = (Moe::new("/laptop"), Moe::new("/desk"));
    let (to_laptop, to_desk) = (laptop.joins(&hub, "Laptop"), desk.joins(&hub, "Desk"));
    // Neither of them listens to anybody.
    assert!(laptop.remote.addr().is_none() && desk.remote.addr().is_none());
    let mut here = open(&hub, "/v1", &phone).unwrap();
    match here.ask(1, Command::ListPeers) {
        Ok(Reply::Peers(p)) => assert_eq!(p.peers.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Desk", "Laptop"]),
        other => panic!("{other:?}"),
    }
    // The three at once, each with its own answers.
    let mut at_laptop = open(&hub, &format!("/v1/to/{to_laptop}"), &phone).unwrap();
    let mut at_desk = open(&hub, &format!("/v1/to/{to_desk}"), &phone).unwrap();
    for _ in 0..3 {
        assert_eq!((here.projects(), at_laptop.projects(), at_desk.projects()), (vec!["/hub".into()], vec!["/laptop".into()], vec!["/desk".into()]));
    }
    // Both logs say who came: the one that was opened names the device and the way it came.
    assert!(laptop.log("auth").contains(&(Some("Phone (hub)".into()), Some("connect_through".into()), "ok".into())), "{:?}", laptop.log("auth"));
    assert!(hub.log("open_through").contains(&(Some("Phone".into()), Some(format!("peer:{to_laptop}")), "ok".into())), "{:?}", hub.log("open_through"));
}

#[test]
fn a_device_keeps_its_scope_on_the_other_side_and_is_never_the_local_user() {
    let (hub, phone) = hub();
    let reader = hub.pair(Scope::Read, "Reader");
    let laptop = Moe::new("/laptop");
    let path = format!("/v1/to/{}", laptop.joins(&hub, "Laptop"));
    let send = |d: &mut Device| d.ask(2, Command::Send { session_id: "s".into(), message: "hi".into(), priority: None, images: vec![], files: vec![], uploads: vec![] });
    let mut read = open(&hub, &path, &reader).unwrap();
    assert_eq!(read.projects(), ["/laptop"]);
    assert_eq!(send(&mut read), Err(ErrorCode::Forbidden));
    let mut control = open(&hub, &path, &phone).unwrap();
    assert_eq!(send(&mut control), Ok(Reply::Ack));
    // What only the person at the computer does stays theirs.
    assert_eq!(control.ask(3, Command::OfferThrough { machine: None }), Err(ErrorCode::Forbidden));
    // Another scope at the hub ends the connection, which was let in with the old one.
    let id = hub.auth.devices().into_iter().find(|d| d.name == "Phone").unwrap().id;
    hub.auth.grant(&id, "read", &moe_daemon::auth::Actor::Host).unwrap();
    assert!(control.ends());
}

#[test]
fn only_a_program_that_controls_the_hub_offers_itself_and_only_a_known_way_opens() {
    let (hub, phone) = hub();
    let reader = hub.pair(Scope::Read, "Reader");
    assert_eq!(open(&hub, "/v1/link", &reader).err(), Some(403));
    assert_eq!(open(&hub, "/v1/link/1", &phone).err(), Some(404));
    assert_eq!(open(&hub, "/v1/link/x", &phone).err(), Some(404));
    assert_eq!(open(&hub, "/v1/to/nobody", &phone).err(), Some(404));
    assert_eq!(open(&hub, "/v1/to/", &phone).err(), Some(404));
    assert_eq!(open(&hub, "/v1/to/nobody", "wrong").err(), Some(401));
}

#[test]
fn a_revoke_at_the_hub_ends_the_device_and_the_offer() {
    let (hub, phone) = hub();
    let laptop = Moe::new("/laptop");
    let to = laptop.joins(&hub, "Laptop");
    let mut there = open(&hub, &format!("/v1/to/{to}"), &phone).unwrap();
    assert_eq!(there.projects(), ["/laptop"]);
    let phone_id = hub.auth.devices().into_iter().find(|d| d.name == "Phone").unwrap().id;
    hub.remote.revoke(&phone_id).unwrap();
    assert!(there.ends());
    // The one that offers itself is a device too. Taken off, it does not come back by itself.
    let again = hub.pair(Scope::Control, "Again");
    let mut there = open(&hub, &format!("/v1/to/{to}"), &again).unwrap();
    hub.remote.revoke(&to).unwrap();
    assert!(there.ends());
    until("the laptop knows it was taken off", || laptop.remote.through().is_some_and(|t| t.stopped && t.problem.is_some()));
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(hub.peer("Laptop"), None);
    Moe::new("/laptop").remote.resume(|_| panic!("it was taken off: the next start does not try"));
}

/// Card MOE-1311.
#[test]
fn what_was_left_on_comes_back_at_the_next_start_and_nothing_else_does() {
    let (hub, _) = hub();
    let start = || {
        let moe = Moe::new("/laptop");
        // Nobody is at the prompt when Moe starts.
        *moe.prompt.0.lock().unwrap() = LocalAuthResult::Cancelled;
        moe
    };
    start().remote.resume(|_| panic!("nobody ever turned it on"));

    let laptop = Moe::new("/laptop");
    laptop.joins(&hub, "Laptop");
    laptop.remote.stop();
    until("the hub sees it go", || hub.peer("Laptop").is_none());

    let (next, token, addr) = (start(), hub.pair(Scope::Control, "Laptop again"), hub.remote.addr().unwrap());
    next.remote.resume(|machine| {
        assert_eq!(machine, "hub");
        Some(reach(addr, &token))
    });
    until("it is on the line again", || hub.peer("Laptop again").is_some());

    next.remote.withdraw();
    start().remote.resume(|_| panic!("the person turned it off"));

    // With no token of that machine it would have to pair, and that is only done at the person's word.
    Moe::new("/laptop").joins(&hub, "Once more");
    let unpaired = start();
    unpaired.remote.resume(|_| None);
    assert_eq!(unpaired.remote.through(), None);
    unpaired.remote.resume(|_| panic!("it stays off"));
}

/// Card MOE-1361: with no word of it, a computer whose network was off was just missing from the phone.
#[test]
fn a_computer_that_fell_off_the_line_stays_in_the_list_until_it_is_taken_off() {
    let (hub, phone) = hub();
    let mut here = open(&hub, "/v1", &phone).unwrap();
    let mut listed = || match here.ask(1, Command::ListPeers) {
        Ok(Reply::Peers(p)) => p.peers.into_iter().map(|p| (p.name, p.away)).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert!(listed().is_empty(), "a phone is no computer");
    let laptop = Moe::new("/laptop");
    let to = laptop.joins(&hub, "Laptop");
    assert_eq!(listed(), [("Laptop".into(), false)]);
    laptop.remote.stop();
    until("the hub sees it go", || hub.peer("Laptop").is_none());
    assert_eq!(listed(), [("Laptop".into(), true)]);
    // Each side says what it runs on, and it is still known of the one that left (card MOE-1368).
    let kinds = |moe: &Moe| match moe_daemon::admin::answer(&moe.remote, &moe_daemon::auth::Actor::Local, &Command::ListPeers) {
        Ok(Reply::Peers(p)) => (p.here, p.peers.into_iter().map(|p| p.kind).collect::<Vec<_>>()),
        other => panic!("{other:?}"),
    };
    let (here, others) = kinds(&hub);
    assert!(here.is_some() && others == [here.clone()], "both are this computer: {here:?}, {others:?}");
    assert_eq!(open(&hub, &format!("/v1/to/{to}"), &phone).err(), Some(404));
    // It paired again, and the old pairing is still there: one computer.
    let again = Moe::new("/laptop").joins(&hub, "Laptop");
    assert_eq!(listed(), [("Laptop".into(), false)]);
    hub.remote.revoke(&to).unwrap();
    hub.remote.revoke(&again).unwrap();
    until("it was taken off", || listed().is_empty());
}

#[test]
fn turning_it_off_closes_what_came_through_and_a_no_opens_nothing() {
    let (hub, phone) = hub();
    let laptop = Moe::new("/laptop");
    let to = laptop.joins(&hub, "Laptop");
    let mut there = open(&hub, &format!("/v1/to/{to}"), &phone).unwrap();
    laptop.remote.withdraw();
    assert!(there.ends());
    assert_eq!(laptop.remote.through(), None);
    until("the hub sees it go", || hub.peer("Laptop").is_none());
    assert_eq!(open(&hub, &format!("/v1/to/{to}"), &phone).err(), Some(404));
    *laptop.prompt.0.lock().unwrap() = LocalAuthResult::Cancelled;
    assert_eq!(laptop.remote.offer("hub", reach(hub.remote.addr().unwrap(), "x")), Err(EnableError::Cancelled));
    assert_eq!(laptop.remote.through(), None);
}

#[test]
fn the_one_that_offers_itself_opens_the_hub_too_and_does_not_tell_its_devices_of_it() {
    let (hub, phone) = hub();
    let laptop = Moe::new("/laptop");
    assert!(laptop.remote.way_to("hub").is_none());
    let to = laptop.joins(&hub, "Laptop");
    let way = laptop.remote.way_to("hub").expect("the hub");
    let mut there = open_at(way.addr.parse().unwrap(), "/v1", way.token.expose()).unwrap();
    assert_eq!(there.projects(), ["/hub"]);
    let peers = |by: &moe_daemon::auth::Actor| match moe_daemon::admin::answer(&laptop.remote, by, &Command::ListPeers) {
        Ok(Reply::Peers(p)) => p.peers.into_iter().map(|p| (p.id, p.name)).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(peers(&moe_daemon::auth::Actor::Local), [("hub".into(), "hub".into())]);
    let mut from_phone = open(&hub, &format!("/v1/to/{to}"), &phone).unwrap();
    match from_phone.ask(1, Command::ListPeers) {
        Ok(Reply::Peers(p)) => assert!(p.peers.is_empty(), "{p:?}"),
        other => panic!("{other:?}"),
    }
    laptop.remote.withdraw();
    assert!(laptop.remote.way_to("hub").is_none());
}

#[test]
fn it_comes_back_after_the_line_falls() {
    let (hub, phone) = hub();
    let laptop = Moe::new("/laptop");
    let token = hub.pair(Scope::Control, "Laptop");
    let at = Arc::new(Mutex::new(hub.remote.addr().unwrap()));
    let where_ = at.clone();
    let to = move |_: &Asking| Ok(Reached { at: Place::Moe(*where_.lock().unwrap()), token: Secret::new(&token), tunnel: None });
    let reach = Reach { to: Box::new(to), forget: Box::new(|| ()) };
    laptop.remote.offer("hub", reach).unwrap();
    until("on the line", || hub.peer("Laptop").is_some());
    hub.remote.disable();
    until("off the line", || hub.peer("Laptop").is_none() && laptop.remote.through().is_some_and(|t| !t.linked));
    hub.remote.enable().unwrap();
    *at.lock().unwrap() = hub.remote.addr().unwrap();
    until("on the line again", || hub.peer("Laptop").is_some());
    let mut there = open(&hub, &format!("/v1/to/{}", hub.peer("Laptop").unwrap()), &phone).unwrap();
    assert_eq!(there.projects(), ["/laptop"]);
}

/// The whole way, with the real `ssh` and a real machine that has a Moe with the mesh: `MOE_LINK_HOST=user@host cargo nextest run
/// -p moe-daemon --run-ignored only -E 'test(a_real_machine)'`. It pairs two devices there and takes both off.
#[cfg(unix)]
#[test]
#[ignore = "needs a machine of the person"]
fn a_real_machine_opens_this_computer_to_its_devices() {
    let host = std::env::var("MOE_LINK_HOST").expect("MOE_LINK_HOST");
    let mut here = crate::devices_1224::rig("1293-real", false);
    here.remote.set_ssh("ssh");
    here.ok(Command::EditMachines { edit: moe_proto::MachineEdit::Add { machine: moe_proto::MachineAddress { name: "hub".into(), address: host.clone() } } });
    here.ok(Command::OfferThrough { machine: Some("hub".into()) });
    let began = Instant::now();
    until("linked", || {
        let t = here.remote.through().unwrap();
        assert!(!t.stopped && t.problem.is_none(), "{t:?}");
        t.linked
    });
    println!("on the line in {:?}", began.elapsed());

    let dir = here.dir().join("phone");
    let tokens = Arc::new(moe_host::token_store::TokenStore::file_only(dir.join("secrets")));
    let setup = moe_daemon::devbox::Setup::to_reach("ssh", &host, tokens, dir).unwrap();
    let (phone, _) = moe_daemon::devbox::pair(&setup).unwrap();
    let tunnel = moe_daemon::devbox::open_tunnel(&setup, Some("cat")).unwrap();
    let at = SocketAddr::from(([127, 0, 0, 1], tunnel.local_port));
    until("the tunnel", || TcpStream::connect(at).is_ok());
    let mut hub = open_at(at, "/v1", &phone).unwrap();
    let Ok(Reply::Devices(all)) = hub.ask(1, Command::ListDevices) else { panic!("no devices") };
    let mut mine: Vec<_> = all.devices.into_iter().collect();
    mine.sort_by_key(|d| d.paired_at);
    let mine: Vec<String> = mine.into_iter().rev().take(2).map(|d| d.device_id).collect();
    let Ok(Reply::Peers(peers)) = hub.ask(2, Command::ListPeers) else { panic!("no peers") };
    let peer = peers.peers.iter().find(|p| mine.contains(&p.id)).expect("this computer is on the line").clone();
    let mut through = open_at(at, &format!("/v1/to/{}", peer.id), &phone).unwrap();
    for id in 3..13 {
        let sent = Instant::now();
        // The machine has devices and this Moe has none: the answer says which of the two gave it.
        assert!(matches!(through.ask(id, Command::ListDevices), Ok(Reply::Devices(d)) if d.devices.is_empty()));
        println!("answered through the machine in {:?}", sent.elapsed());
    }
    // Long enough for the person to open it from a phone too, when they ask for it.
    if let Some(stay) = std::env::var("MOE_LINK_STAY").ok().and_then(|s| s.parse().ok()) {
        std::thread::sleep(Duration::from_secs(stay));
    }
    // The other device is this computer's own at the hub: taking it off ends the line.
    let own = mine.iter().position(|id| *id == peer.id).unwrap();
    assert_eq!(hub.ask(20, Command::RevokeDevice { device_id: mine[own].clone() }), Ok(Reply::Ack));
    assert!(through.ends());
    until("this computer knows", || here.remote.through().is_some_and(|t| t.stopped));
    // Its own, which closes this very connection.
    hub.tell(21, Command::RevokeDevice { device_id: mine[1 - own].clone() });
    assert!(hub.ends());
}

/// Card MOE-1319 (ADR 0197): a view of a Moe, looked at and touched by a device of the hub.
mod views {
    use std::sync::atomic::{AtomicU64, Ordering};

    use moe_daemon::views::{Engine, Slot, Source, Views};
    use moe_engine::wire::{Cast, Input, Nav, PICTURE_HEADER, Size, Viewer};
    use moe_proto::mux::{ClientMux, Out};
    use moe_proto::wire::Frame;
    use moe_proto::{ViewAct, ViewDriver, ViewInfo, ViewShape};

    use super::*;

    #[derive(Default)]
    struct Fake {
        inputs: Mutex<Vec<Input>>,
        casts: Mutex<Vec<Option<Cast>>>,
        sizes: Mutex<Vec<Size>>,
        /// The number of the picture there is now.
        shot: AtomicU64,
    }

    /// A JPEG only as far as its first bytes: `n` says which.
    fn jpeg(n: u64) -> Vec<u8> {
        let mut all = vec![0xff, 0xd8];
        all.extend(n.to_le_bytes());
        // Larger than a chunk of a stream.
        all.resize(40_000, 7);
        all
    }

    impl Engine for Fake {
        fn open(&self, _url: &str, _size: Size, _slot: Slot) -> u64 {
            1
        }
        fn close(&self, _: u64) {}
        fn go(&self, _: u64, _: &str) {}
        fn nav(&self, _: u64, _: Nav) {}
        fn run(&self, _: u64, _: &str) -> u64 {
            1
        }
        fn ran(&self, _: u64, _: u64) -> Option<String> {
            Some(r#"{"url":"http://localhost/","title":"Home","lines":[]}"#.into())
        }
        fn loaded(&self, _: u64) -> bool {
            true
        }
        fn refused(&self, _: u64) -> Option<String> {
            None
        }
        fn console(&self, _: u64) -> Vec<(String, String)> {
            Vec::new()
        }
        fn crashed(&self, _: u64) -> bool {
            false
        }
        fn gone(&self) -> bool {
            false
        }
        fn size(&self, _: u64, size: Size) {
            self.sizes.lock().unwrap().push(size);
        }
        fn input(&self, _: u64, input: Input) {
            self.inputs.lock().unwrap().push(input);
        }
        fn watch(&self, _: u64, cast: Option<Cast>) {
            self.casts.lock().unwrap().push(cast);
        }
        fn freeze(&self, _: u64, _: bool) {}
        fn shot(&self, _: u64, seen: u64) -> Option<(u64, Arc<str>)> {
            use base64::Engine as _;
            let n = self.shot.load(Ordering::SeqCst);
            (n != seen).then(|| (n, base64::engine::general_purpose::STANDARD.encode(jpeg(n)).into()))
        }
        fn at(&self, _: u64) -> Option<(String, String)> {
            Some(("http://localhost/".into(), "Home".into()))
        }
        fn popups(&self, _: u64) -> Vec<String> {
            Vec::new()
        }
    }

    struct With(Arc<Fake>);

    impl Source for With {
        fn ready(&self) -> bool {
            true
        }
        fn start(&self) -> Result<Arc<dyn Engine>, String> {
            Ok(self.0.clone())
        }
    }

    struct Look {
        mux: ClientMux,
        stream: u32,
        got: Vec<u8>,
        id: u64,
    }

    impl Look {
        fn open(d: &mut Device, view: u16) -> Self {
            let Ok(Reply::StreamOpened(o)) = d.ask(20, Command::OpenStream { port: view, kind: Some("view".into()) }) else { panic!("no stream") };
            let mut all = Self { mux: ClientMux::new(1 << 20), stream: o.stream, got: Vec::new(), id: 100 };
            all.mux.opened(o.stream, o.window);
            all.flush(d);
            all
        }

        fn flush(&mut self, d: &mut Device) {
            for out in self.mux.take_out() {
                match out {
                    Out::Frame(f) => d.0.send(Message::Binary(f.encode().into())).unwrap(),
                    Out::Command(c) => {
                        self.id += 1;
                        d.tell(self.id, c);
                    }
                }
            }
        }

        fn say(&mut self, d: &mut Device, said: &Viewer) {
            let mut line = serde_json::to_vec(said).unwrap();
            line.push(b'\n');
            self.mux.write(self.stream, &line).unwrap();
            self.flush(d);
        }

        /// The next whole picture, whatever it is of.
        fn whole(&mut self, d: &mut Device) -> Vec<u8> {
            loop {
                if let Some(jpeg) = self.take() {
                    return jpeg;
                }
                let bytes = d.frame().expect("a picture");
                self.hear(d, &bytes);
            }
        }

        /// How many pictures came in `time`, and the last of them.
        fn drain(&mut self, d: &mut Device, time: Duration) -> (u32, Vec<u8>) {
            let (end, mut n, mut last) = (Instant::now() + time, 0, Vec::new());
            loop {
                while let Some(jpeg) = self.take() {
                    (n, last) = (n + 1, jpeg);
                }
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return (n, last);
                }
                d.0.get_ref().set_read_timeout(Some(left)).unwrap();
                let bytes = d.frame();
                d.0.get_ref().set_read_timeout(Some(Duration::from_secs(20))).unwrap();
                if let Some(bytes) = bytes {
                    self.hear(d, &bytes);
                }
            }
        }

        fn take(&mut self) -> Option<Vec<u8>> {
            let head = self.got.get(..PICTURE_HEADER)?;
            let len = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
            (self.got.len() >= PICTURE_HEADER + len).then(|| self.got.drain(..PICTURE_HEADER + len).skip(PICTURE_HEADER).collect())
        }

        fn hear(&mut self, d: &mut Device, bytes: &[u8]) {
            match Frame::parse(bytes).unwrap() {
                Frame::Stream(f) => {
                    // A frame of a stream that was closed meanwhile.
                    if self.mux.on_frame(f).is_ok() {
                        let all = self.mux.read(self.stream, usize::MAX);
                        self.got.extend(all);
                    }
                }
                Frame::Message(_) => self.mux.on_event(&Envelope::from_wire(bytes).unwrap().event),
            }
            self.flush(d);
        }

        /// The number of the next picture, with the page's size.
        fn picture(&mut self, d: &mut Device) -> (u64, (u16, u16)) {
            loop {
                if let Some(head) = self.got.get(..PICTURE_HEADER) {
                    let len = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
                    let size = (u16::from_le_bytes(head[4..6].try_into().unwrap()), u16::from_le_bytes(head[6..8].try_into().unwrap()));
                    if self.got.len() >= PICTURE_HEADER + len {
                        let all: Vec<u8> = self.got.drain(..PICTURE_HEADER + len).skip(PICTURE_HEADER).collect();
                        return (u64::from_le_bytes(all[2..10].try_into().unwrap()), size);
                    }
                }
                let bytes = d.frame().expect("a picture");
                match Frame::parse(&bytes).unwrap() {
                    Frame::Stream(f) => {
                        self.mux.on_frame(f).unwrap();
                        let all = self.mux.read(self.stream, usize::MAX);
                        self.got.extend(all);
                    }
                    Frame::Message(_) => self.mux.on_event(&Envelope::from_wire(&bytes).unwrap().event),
                }
                self.flush(d);
            }
        }
    }

    fn listed(d: &mut Device) -> Vec<ViewInfo> {
        match d.ask(30, Command::ListViews) {
            Ok(Reply::Views(v)) => v.views,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_view_of_another_moe_is_seen_and_touched_through_the_hub_and_a_touch_takes_it() {
        let (hub, phone) = hub();
        let reader = hub.pair(Scope::Read, "Reader");
        let laptop = Moe::new("/laptop");
        let engine = Arc::new(Fake::default());
        let views = Views::new(Box::new(With(engine.clone())));
        laptop.remote.set_views(views.clone());
        engine.shot.store(1, Ordering::SeqCst);
        // The agent of a session opens a page with nobody looking.
        let said = views.tool("s1", "browser_open", &serde_json::json!({ "url": "http://localhost:3000/" })).unwrap();
        assert!(said.contains("loaded: true"), "{said}");
        assert!(engine.casts.lock().unwrap().is_empty(), "nothing is drawn for nobody");

        let path = format!("/v1/to/{}", laptop.joins(&hub, "Laptop"));
        let mut read = open(&hub, &path, &reader).unwrap();
        let view = listed(&mut read).remove(0);
        assert_eq!((view.session_id.as_deref(), view.driver), (Some("s1"), ViewDriver::Agent));
        let open_url = Command::OpenView { url: "http://localhost:1/".into(), session_id: None, shape: ViewShape::Computer };
        assert_eq!(read.ask(31, open_url), Err(ErrorCode::Forbidden), "reading does not open");

        let mut look = Look::open(&mut read, view.view);
        look.say(&mut read, &Viewer::Room(Size { width: 400, height: 800, scale: 2.0 }));
        // The agent has it: a viewer does not change the page's size.
        assert_eq!(look.picture(&mut read), (1, (1280, 800)));
        assert!(engine.sizes.lock().unwrap().is_empty());
        // Several pictures came while one was on its way: only the newest is sent.
        engine.shot.store(5, Ordering::SeqCst);
        assert_eq!(look.picture(&mut read).0, 5);
        // A device that only reads touches nothing.
        look.say(&mut read, &Viewer::Input(Input::Down { x: 1.0, y: 2.0 }));
        assert_eq!(listed(&mut read)[0].driver, ViewDriver::Agent);
        assert!(engine.inputs.lock().unwrap().is_empty());

        let mut control = open(&hub, &path, &phone).unwrap();
        let mut hand = Look::open(&mut control, view.view);
        hand.say(&mut control, &Viewer::Room(Size { width: 390, height: 700, scale: 3.0 }));
        hand.say(&mut control, &Viewer::Input(Input::Text("ação".into())));
        until("the touch arrived", || !engine.inputs.lock().unwrap().is_empty());
        assert_eq!(engine.inputs.lock().unwrap()[0], Input::Text("ação".into()));
        until("the page is drawn for who has the hand", || engine.sizes.lock().unwrap().last().is_some_and(|s| s.width == 390));
        assert_eq!(listed(&mut control)[0].driver, ViewDriver::Person);
        // Seen as a phone it keeps the size of one whatever the room, and as a computer it is drawn for the room again (card MOE-1352).
        let as_a = |control: &mut Device, id, shape| match control.ask(id, Command::ActOnView { view: view.view, act: ViewAct::Shape(shape) }) {
            Ok(Reply::Views(v)) => v.views[0].shape,
            other => panic!("{other:?}"),
        };
        let last = || engine.sizes.lock().unwrap().last().map(|s| (s.width, s.height));
        assert_eq!(as_a(&mut control, 33, ViewShape::Phone), ViewShape::Phone);
        assert_eq!(last(), Some((390, 844)));
        let room = Viewer::Room(Size { width: 900, height: 700, scale: 2.0 });
        hand.say(&mut control, &room);
        hand.say(&mut control, &Viewer::Input(Input::Text("b".into())));
        until("the touch arrived", || engine.inputs.lock().unwrap().contains(&Input::Text("b".into())));
        assert_eq!(last(), Some((390, 844)), "a larger room does not change a phone");
        assert_eq!(as_a(&mut control, 34, ViewShape::Computer), ViewShape::Computer);
        hand.say(&mut control, &room);
        until("the page has the room again", || last() == Some((900, 700)));
        let refused = views.tool("s1", "browser_press", &serde_json::json!({ "key": "Enter" })).unwrap_err();
        assert!(refused.starts_with("the person took over"), "{refused}");
        views.tool("s1", "browser_snapshot", &serde_json::json!({})).expect("it still reads");
        control.ask(32, Command::ActOnView { view: view.view, act: ViewAct::Give }).unwrap();
        views.tool("s1", "browser_press", &serde_json::json!({ "key": "Enter" })).expect("given back");

        // A revoke at the hub ends what came through, and nobody looks: the pictures stop.
        for device in hub.auth.devices().into_iter().filter(|d| d.name != "Laptop") {
            hub.remote.revoke(&device.id).unwrap();
        }
        assert!(read.ends() && control.ends());
        until("nothing is drawn any more", || engine.casts.lock().unwrap().last() == Some(&None));
    }

    /// What the pictures and the touches cost, on this computer. Run by hand with the engine installed:
    /// `MOE_ENGINE_PROGRAM` is its program, `MOE_VIEW_OUT` a folder that gets a few pictures.
    #[test]
    #[ignore = "needs the engine installed: MOE_ENGINE_PROGRAM and MOE_VIEW_OUT"]
    fn the_numbers_of_a_view_of_the_real_engine() {
        use moe_daemon::views::Installed;
        let out = std::path::PathBuf::from(std::env::var_os("MOE_VIEW_OUT").expect("MOE_VIEW_OUT"));
        let url = serve();
        let (hub, phone) = hub();
        let views = Views::new(Box::new(Installed::new(&out, true)));
        hub.remote.set_views(views.clone());
        let mut d = open(&hub, "/v1", &phone).unwrap();
        let opened = |d: &mut Device, path: &str| match d.ask(40, Command::OpenView { url: format!("{url}{path}"), session_id: None, shape: ViewShape::Computer }) {
            Ok(Reply::Views(v)) => v.views.last().unwrap().view,
            other => panic!("{other:?}"),
        };
        let room = Viewer::Room(Size { width: 390, height: 700, scale: 2.0 });
        // One picture, kept, with what it weighs.
        let save = |name: &str, jpeg: &[u8]| std::fs::write(out.join(name), jpeg).unwrap();

        let view = opened(&mut d, "tap");
        let mut look = Look::open(&mut d, view);
        let began = Instant::now();
        look.say(&mut d, &room);
        let first = look.whole(&mut d);
        println!("first picture of a new engine, ms: {}", began.elapsed().as_millis());
        let (more, last) = look.drain(&mut d, Duration::from_secs(2));
        save("tap.jpg", if more == 0 { &first } else { &last });
        let still = look.drain(&mut d, Duration::from_secs(2)).0;
        let mut took = Vec::new();
        for _ in 0..40 {
            let began = Instant::now();
            look.say(&mut d, &Viewer::Input(Input::Down { x: 100.0, y: 100.0 }));
            look.say(&mut d, &Viewer::Input(Input::Up { x: 100.0, y: 100.0 }));
            look.whole(&mut d);
            took.push(began.elapsed().as_secs_f64() * 1000.0);
            look.drain(&mut d, Duration::from_millis(200));
        }
        // Faster than pictures are made: the last one must still show how the page was left.
        for _ in 0..7 {
            look.say(&mut d, &Viewer::Input(Input::Down { x: 100.0, y: 100.0 }));
            look.say(&mut d, &Viewer::Input(Input::Up { x: 100.0, y: 100.0 }));
            std::thread::sleep(Duration::from_millis(12));
        }
        save("burst.jpg", &look.drain(&mut d, Duration::from_secs(1)).1);
        took.sort_by(f64::total_cmp);
        println!("pictures of a still page in 2 s: {still}");
        println!("input to picture, ms: median {:.0}, p95 {:.0}, worst {:.0}", took[20], took[37], took[39]);
        d.ask(41, Command::CloseStream { stream: look.stream }).unwrap();

        let run = |d: &mut Device, path: &str, scrolls: bool| {
            let view = opened(d, path);
            let mut look = Look::open(d, view);
            look.say(d, &room);
            save(&format!("{path}.jpg"), &look.drain(d, Duration::from_secs(2)).1);
            let (engine0, own0) = cpu();
            let began = Instant::now();
            let (mut pictures, mut bytes) = (0, 0);
            while began.elapsed() < Duration::from_secs(10) {
                if scrolls {
                    let down = if began.elapsed().as_secs() % 4 < 2 { 40.0 } else { -40.0 };
                    look.say(d, &Viewer::Input(Input::Wheel { x: 100.0, y: 300.0, dx: 0.0, dy: down }));
                }
                // As often as a finger tells of itself, whether or not a picture came.
                let (more, jpeg) = look.drain(d, Duration::from_millis(16));
                (pictures, bytes) = (pictures + more, bytes + jpeg.len() * more as usize);
            }
            assert!(pictures > 0, "{path}: no picture of a page that moves");
            let secs = began.elapsed().as_secs_f64();
            let (engine1, own1) = cpu();
            println!(
                "{path}: {:.1} pictures/s, {:.2} Mbit/s, {} KB a picture; CPU engine {:.0}%, daemon (with this viewer, no decoding) {:.0}%",
                f64::from(pictures) / secs,
                bytes as f64 * 8.0 / 1e6 / secs,
                bytes / pictures as usize / 1000,
                (engine1 - engine0) / secs * 100.0,
                (own1 - own0) / secs * 100.0
            );
            d.ask(41, Command::CloseStream { stream: look.stream }).unwrap();
            view
        };
        let scrolled = run(&mut d, "scroll", true);
        let video = run(&mut d, "video", false);
        for (what, wait) in [("just left", 1), ("frozen", 75)] {
            std::thread::sleep(Duration::from_secs(wait));
            let (engine0, own0) = cpu();
            std::thread::sleep(Duration::from_secs(10));
            let (engine1, own1) = cpu();
            println!("nobody looks ({what}): CPU engine {:.1}%, daemon {:.1}%", (engine1 - engine0) * 10.0, (own1 - own0) * 10.0);
        }
        for v in [scrolled, video] {
            d.ask(42, Command::CloseView { view: v }).unwrap();
        }
        views.shutdown();
    }

    /// Seconds of CPU used so far: by the processes this one started (the engine and its own), and by this one.
    fn cpu() -> (f64, f64) {
        let ps = std::process::Command::new("/bin/ps").args(["-A", "-o", "pid=,ppid=,time="]).output().unwrap();
        let seconds = |t: &str| t.split(':').fold(0.0, |all, part| all * 60.0 + part.parse::<f64>().unwrap_or_default());
        let all: Vec<(u32, u32, f64)> = String::from_utf8_lossy(&ps.stdout)
            .lines()
            .filter_map(|l| {
                let mut w = l.split_whitespace();
                Some((w.next()?.parse().ok()?, w.next()?.parse().ok()?, seconds(w.next()?)))
            })
            .collect();
        let me = std::process::id();
        let mut mine = vec![me];
        let mut at = 0;
        while at < mine.len() {
            let parent = mine[at];
            mine.extend(all.iter().filter(|p| p.1 == parent).map(|p| p.0));
            at += 1;
        }
        let of = |pid: u32| all.iter().find(|p| p.0 == pid).map_or(0.0, |p| p.2);
        (mine.iter().skip(1).map(|p| of(*p)).sum(), of(me))
    }

    fn serve() -> String {
        use std::io::{BufRead, BufReader, Write};
        const TAP: &str = "<title>Tap</title><body style='margin:0;height:100vh;font:24px sans-serif;background:#fff' onpointerdown=\"n=(window.n||0)+1;this.style.background=n%2?'#246':'#fff';this.textContent='tocou '+n+' ação'\">Toque</body>";
        const SCROLL: &str = "<title>Scroll</title><body style='font:18px sans-serif'><script>for(let i=0;i<600;i++)document.write('<p style=\"background:hsl('+i*7+',60%,85%);padding:8px\">Linha '+i+' com acentuação e um texto para rolar.</p>')</script>";
        const VIDEO: &str = "<title>Video</title><body style='margin:0'><canvas id=c width=390 height=700></canvas><script>const x=c.getContext('2d');let t=0;(function f(){t++;const g=x.createLinearGradient(0,0,390,700);g.addColorStop(0,'hsl('+t*3+',70%,50%)');g.addColorStop(1,'hsl('+t*5+',70%,30%)');x.fillStyle=g;x.fillRect(0,0,390,700);for(let i=0;i<40;i++){x.fillStyle='hsl('+(i*37+t)+',80%,60%)';x.fillRect((i*53+t*4)%390,(i*97+t*3)%700,60,60)}requestAnimationFrame(f)})()</script>";
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/", server.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for mut to in server.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut lines = BufReader::new(to.try_clone().unwrap()).lines();
                    let asked = lines.next().and_then(Result::ok).unwrap_or_default();
                    while lines.next().and_then(Result::ok).is_some_and(|l| !l.is_empty()) {}
                    let page = if asked.contains("/scroll") { SCROLL } else if asked.contains("/video") { VIDEO } else { TAP };
                    let html = format!("<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'>{page}");
                    let _ = write!(to, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len());
                });
            }
        });
        url
    }
}
