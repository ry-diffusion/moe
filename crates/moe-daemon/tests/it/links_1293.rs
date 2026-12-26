//! Card MOE-1293 (ADR 0192): the mesh, with three Moes that are each a store, a hub and a server of their own: a device paired only with the
//! hub opens the other two through it. No `ssh` runs here (how the hub is reached is the test's own), and the prompt is a fake.

#![allow(clippy::result_large_err)] // tungstenite's own refusal

use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::links::{Reach, Reached};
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

struct Moe {
    remote: Arc<Remote>,
    auth: Arc<Auth>,
    prompt: Arc<Prompt>,
}

impl Moe {
    /// `project` is what its host answers when asked for its projects, so a test sees which Moe it is talking to.
    fn new(project: &'static str) -> Self {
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
        let remote = Remote::new(auth.clone(), hub, Arc::new(move || vec![project.into()]), 0, prompt.clone(), true);
        Self { remote, auth, prompt }
    }

    fn pair(&self, scope: Scope, name: &str) -> String {
        let (code, _) = self.auth.issue_code(scope).unwrap();
        self.auth.pair(std::net::Ipv4Addr::LOCALHOST.into(), code.expose(), name).unwrap().token.expose().to_string()
    }

    /// Puts this Moe on the line of `hub`, and waits until it is there. Its id among the peers.
    fn joins(&self, hub: &Moe, name: &str) -> String {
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
    Reach { to: Box::new(move || Ok(Reached { addr, token: Secret::new(&token), tunnel: None })), forget: Box::new(|| ()) }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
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
            match Envelope::from_wire(&self.frame().expect("an answer")).unwrap().event {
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
    assert!(laptop.remote.hub_of_offer().is_none());
    let to = laptop.joins(&hub, "Laptop");
    let way = laptop.remote.hub_of_offer().expect("the hub");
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
    assert!(laptop.remote.hub_of_offer().is_none());
}

#[test]
fn it_comes_back_after_the_line_falls() {
    let (hub, phone) = hub();
    let laptop = Moe::new("/laptop");
    let token = hub.pair(Scope::Control, "Laptop");
    let at = Arc::new(Mutex::new(hub.remote.addr().unwrap()));
    let where_ = at.clone();
    let to = move || Ok(Reached { addr: *where_.lock().unwrap(), token: Secret::new(&token), tunnel: None });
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
