//! Card MOE-1378: two Moes of one account open each other through the central server (`central/`), which is another program, in Go. So it runs only
//! by hand, where that was built (`cd central && go build -o /tmp/central .`), with `MOE_CENTRAL_BIN=/tmp/central` and the ignored tests on.

#![allow(clippy::disallowed_methods)] // tests may spawn unnamed threads
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command as Program};
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_daemon::admin;
use moe_daemon::auth::Actor;
use moe_host::ws_client::WsClient;
use moe_proto::client::Client as _;
use moe_proto::{Command, Event, Peer, Reply};
use sha2::Digest as _;

use moe_daemon::views::{Engine, Source, Views};
use moe_engine::wire::{Cast, Input, Size, Viewer};
use moe_host::central::Whose;
use moe_proto::{ViewAct, ViewKind, ViewShape};
use tungstenite::Message;

use crate::links_1293::{Moe, until};

const TOKEN: &str = "the-session-of-the-person";

struct Server {
    port: u16,
    /// Where it listens, when `port` is only the way there.
    inside: Option<u16>,
    dir: moe_tmp::TempPath,
    runs: Option<Child>,
}

impl Server {
    fn start(&mut self) {
        let program = std::env::var("MOE_CENTRAL_BIN").expect("MOE_CENTRAL_BIN");
        let mut run = Program::new(program);
        run.env("MOE_ADDRESS", self.address()).env("PORT", self.inside.unwrap_or(self.port).to_string()).env("MOE_DATA", self.dir.path()).env("MOE_SETUP", "UNUSED");
        // `MOE_FRONT`, its key and `MOE_APPS` are of whoever runs it by hand.
        self.runs = Some(run.spawn().unwrap());
        until("the central server is up", || self.says("GET", "/health").contains("200 OK"));
    }

    fn stop(&mut self) {
        let mut runs = self.runs.take().unwrap();
        runs.kill().unwrap();
        runs.wait().unwrap();
    }

    fn address(&self) -> String {
        format!("http://localhost:{}", self.port)
    }

    /// As the person's browser, which is signed in.
    fn says(&self, method: &str, path: &str) -> String {
        let Ok(mut tcp) = TcpStream::connect(("127.0.0.1", self.port)) else { return String::new() };
        let ask = format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost:{}\r\nOrigin: {}\r\nCookie: __Host-moe={TOKEN}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
            self.port,
            self.address()
        );
        tcp.write_all(ask.as_bytes()).unwrap();
        let mut said = String::new();
        let _ = tcp.read_to_string(&mut said);
        said
    }

    /// Somebody is signed in: how they came in is the other program's, with its own tests.
    fn person(&self) {
        let db = rusqlite::Connection::open(self.dir.path().join("central.db")).unwrap();
        let hash = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(TOKEN));
        let now = moe_db::now() * 1000;
        db.execute("INSERT INTO accounts (id, name, owner, made) VALUES ('me', 'Ana', 1, ?1)", [now]).unwrap();
        db.execute("INSERT INTO sessions (hash, id, account, name, made, seen) VALUES (?1, 's', 'me', 'Phone', ?2, ?2)", rusqlite::params![hash, now]).unwrap();
    }

    /// `moe` asks to be of the account, and the person says yes.
    fn takes(&self, moe: &Moe) {
        assert_eq!(admin::answer(&moe.remote, &Actor::Local, &Command::OfferThrough { machine: Some(self.address()) }), Ok(Reply::Ack));
        until("it says where to say yes", || {
            let now = moe.remote.through().unwrap();
            assert_eq!(now.problem, None);
            now.open.is_some()
        });
        let open = moe.remote.through().unwrap().open.unwrap();
        let code = open.strip_prefix(&format!("{}/#machine=", self.address())).expect("a page of the server");
        assert!(!moe.remote.through().unwrap().linked);
        let said = self.says("POST", &format!("/api/machines/asked/{code}"));
        assert!(said.contains("200 OK"), "{said}");
        until("it is on the line", || moe.remote.through().unwrap().linked);
        assert_eq!(moe.remote.through().unwrap().open, None);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if self.runs.is_some() {
            self.stop();
        }
    }
}

fn others(moe: &Moe) -> Vec<Peer> {
    let Ok(Reply::Peers(all)) = admin::answer(&moe.remote, &Actor::Local, &Command::ListPeers) else { panic!("no peers") };
    all.peers
}

/// What the other computer of the account says its projects are, opened from the window of `moe`.
fn projects(moe: &Moe) -> Option<Vec<String>> {
    let id = others(moe).into_iter().find(|p| !p.away)?.id;
    let mut client = WsClient::connect(moe.remote.way_to(&id)?, None);
    let end = Instant::now() + Duration::from_secs(5);
    while !client.is_connected() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    let asked = client.send(Command::ListProjects);
    while Instant::now() < end {
        for env in client.poll() {
            match env.event {
                Event::Reply { id, reply: Reply::Projects(p) } if id == asked => return Some(p.projects),
                Event::Error { .. } => return None,
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

#[test]
#[ignore = "needs the central server, which is built with go"]
fn central_1378_two_computers_of_an_account_open_each_other() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut server = Server { port, inside: None, dir: moe_tmp::TempPath::dir("central-1378"), runs: None };
    server.start();
    server.person();
    let (laptop, desk) = (Moe::new_in(server.dir.path().join("a"), "/laptop"), Moe::new_in(server.dir.path().join("b"), "/desk"));
    server.takes(&laptop);
    assert_eq!(others(&laptop), [], "it is alone, and is not told of itself");
    until("it knows whose it is", || Whose::now().is_some_and(|w| w.name == "Ana" && w.at == server.address() && w.photo.is_none()));
    server.takes(&desk);
    until("each hears of the other", || others(&laptop).len() == 1 && others(&desk).len() == 1);
    until("the desk opens the laptop", || projects(&desk).is_some_and(|p| p == ["/laptop"]));
    until("the laptop opens the desk", || projects(&laptop).is_some_and(|p| p == ["/desk"]));

    // Card MOE-1415: named on one of them, it is that in the account and on the other.
    {
        use moe_host::run_task::remote;
        std::fs::create_dir_all(remote::hosts_path().with_file_name("task-host-names")).unwrap();
        std::fs::write(remote::hosts_path(), "oficina = \"ana@example.com\"\n").unwrap();
        let host = others(&desk)[0].name.clone();
        std::fs::write(remote::hosts_path().with_file_name("task-host-names").join("oficina"), &host).unwrap();
        let m = |name: &str| moe_proto::MachineAddress { name: name.into(), address: "ana@example.com".into() };
        let edit = Command::EditMachines { edit: moe_proto::MachineEdit::Edit { from: m("oficina"), to: m("Oficina SP") } };
        assert_eq!(admin::answer(&desk.remote, &Actor::Local, &edit), Ok(Reply::Ack));
        let account = server.says("GET", "/api/me");
        assert!(account.contains("Oficina SP") && account.contains(&format!("\"host\":\"{host}\"")), "{account}");
        until("a computer of the account hears it", || others(&desk).iter().chain(&others(&laptop)).any(|p| p.name == "Oficina SP"));
        std::fs::remove_file(remote::hosts_path()).unwrap();
    }

    // Railway stops it for a moment at each new version.
    server.stop();
    until("the line fell", || !desk.remote.through().unwrap().linked);
    assert!(others(&desk).iter().all(|p| p.away));
    server.start();
    until("both are back by themselves", || desk.remote.through().unwrap().linked && laptop.remote.through().unwrap().linked);
    until("and open again", || projects(&desk).is_some_and(|p| p == ["/laptop"]));

    // The person takes the laptop off, and it does not try for ever.
    let id = others(&desk)[0].id.clone();
    let said = server.says("DELETE", &format!("/api/machines/{id}"));
    assert!(said.contains("200 OK"), "{said}");
    until("the laptop knows", || laptop.remote.through().unwrap().stopped);
    until("and the desk does", || others(&desk).is_empty());
    assert!(laptop.remote.way_to(&id).is_none());
}

/// Card MOE-1385: what a task sends and gets goes through the server too, over a network that is late and slow, both ways at once.
#[test]
#[cfg(unix)]
#[ignore = "needs the central server, which is built with go"]
fn central_1385_a_command_of_one_computer_runs_on_the_other() {
    use moe_host::run_task::line::Line;
    use moe_host::ws_client::WsConfig;
    use moe_proto::exec::Part;
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut server = Server { port: far_from(port), inside: Some(port), dir: moe_tmp::TempPath::dir("central-1385"), runs: None };
    server.start();
    server.person();
    let (laptop, desk) = (Moe::new_in(server.dir.path().join("a"), "/laptop-1385"), Moe::new_in(server.dir.path().join("b"), "/desk-1385"));
    server.takes(&laptop);
    server.takes(&desk);
    until("each hears of the other", || others(&laptop).len() == 1 && others(&desk).len() == 1);
    let there = others(&desk).remove(0);
    moe_host::orchestra::set_environment(std::path::Path::new("/desk-1385"), Some(&there.name));
    let owner = moe_host::ownership::acquire(server.dir.path(), moe_host::ownership::Owner::Desktop).unwrap();
    let here = moe_daemon::local::open_with(&owner, &desk.remote, moe_daemon::ports::Ports::off()).unwrap();

    let all: Vec<u8> = (0..=255).cycle().take(3 * 1024 * 1024).collect();
    let mut parts = vec![Part::Run("cat; echo beside >&2; exit 3".into())];
    parts.extend(all.chunks(16 * 1024).map(|c| Part::In(c.to_vec())));
    parts.push(Part::InEnds);
    let began = Instant::now();
    let mut line = Line::open(WsConfig::local(here.path().to_path_buf()), &format!("exec:{}", there.id));
    let (out, err, code) = crate::exec_1385::hear(&mut line, &parts);
    println!("3 MB there and back in {:?}", began.elapsed());
    assert_eq!((String::from_utf8_lossy(&err), code), ("beside\n".into(), Ok(3)), "{} of {} bytes", out.len(), all.len());
    assert!(out == all);
}

/// An app that draws itself, as far as the views see it.
#[derive(Default)]
struct App(std::sync::Mutex<Vec<String>>);

impl Engine for App {
    fn gone(&self) -> bool {
        false
    }
    fn size(&self, _: u64, _: Size) {}
    fn input(&self, _: u64, input: Input) {
        self.0.lock().unwrap().push(format!("{input:?}"));
    }
    fn watch(&self, _: u64, _: Option<Cast>) {}
    fn shot(&self, _: u64, seen: u64) -> Option<(u64, std::sync::Arc<str>)> {
        // The first is small, and the others are as large as the ones of a screen full of things.
        let of = |n: u64| if n == 1 { vec![0xff, 0xd8, 9] } else { large(n) };
        (seen < 12).then(|| (seen + 1, base64::engine::general_purpose::STANDARD.encode(of(seen + 1)).into()))
    }
}

fn large(n: u64) -> Vec<u8> {
    let noise = (0..700_000_u64).map(|i| (i.wrapping_mul(2_654_435_761).wrapping_add(n) >> 7) as u8);
    [0xff, 0xd8].into_iter().chain(noise).collect()
}

struct NoEngine;
impl Source for NoEngine {
    fn ready(&self) -> bool {
        false
    }
    fn start(&self) -> Result<std::sync::Arc<dyn Engine>, String> {
        Err("no engine".into())
    }
}

/// The way there of a real network: everything comes in pieces, late and slowly, both ways. Its port.
fn far_from(port: u16) -> u16 {
    let near = TcpListener::bind("127.0.0.1:0").unwrap();
    let here = near.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for from in near.incoming().flatten() {
            let Ok(to) = TcpStream::connect(("127.0.0.1", port)) else { continue };
            for (mut a, mut b) in [(from.try_clone().unwrap(), to.try_clone().unwrap()), (to, from)] {
                std::thread::spawn(move || {
                    let mut piece = [0; 8 * 1024];
                    while let Ok(n @ 1..) = a.read(&mut piece) {
                        std::thread::sleep(Duration::from_millis(4));
                        if b.write_all(&piece[..n]).is_err() {
                            break;
                        }
                    }
                    let _ = (a.shutdown(std::net::Shutdown::Both), b.shutdown(std::net::Shutdown::Both));
                });
            }
        }
    });
    here
}

/// The page of somebody with a link and nothing else.
struct Guest(tungstenite::WebSocket<TcpStream>);

impl Guest {
    fn comes(server: &Server, link: &str, name: &str) -> Self {
        let (machine, key) = link.strip_prefix(&format!("{}/v/#", server.address())).unwrap().split_once('.').unwrap();
        let tcp = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let (ws, _) = tungstenite::client(format!("ws://localhost:{}/v1/view/{machine}", server.port), tcp).unwrap();
        let mut guest = Self(ws);
        guest.says(&serde_json::json!({ "key": key, "name": name }).to_string());
        guest
    }

    fn says(&mut self, what: &str) {
        self.0.send(Message::text(what)).unwrap();
    }

    /// The next thing that `f` takes; why it ended, if it does.
    fn hears<T>(&mut self, f: impl Fn(&Message) -> Option<T>) -> Result<T, String> {
        loop {
            match self.0.read().map_err(|e| e.to_string())? {
                Message::Close(why) => return Err(why.map_or_else(String::new, |c| c.reason.to_string())),
                m => {
                    if let Some(is) = f(&m) {
                        return Ok(is);
                    }
                }
            }
        }
    }

    fn told(&mut self, name: &str) -> Result<serde_json::Value, String> {
        self.hears(|m| {
            let said: serde_json::Value = serde_json::from_str(m.to_text().ok()?).ok()?;
            said.get(name).cloned()
        })
    }
}

/// Card MOE-1379: the link of a view opens that view to who has no account, and nothing else of the computer.
#[test]
#[ignore = "needs the central server, which is built with go"]
fn central_1379_a_guest_sees_and_touches_the_view_of_their_link() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    // Everybody comes by the far end of a slow network, as they do to the real one.
    let mut server = Server { port: far_from(port), inside: Some(port), dir: moe_tmp::TempPath::dir("central-1379"), runs: None };
    server.start();
    server.person();
    let desk = Moe::new_in(server.dir.path().join("a"), "/desk");
    let views = Views::new(Box::new(NoEngine));
    desk.remote.set_views(views.clone());
    let app = std::sync::Arc::new(App::default());
    let no = views.show(ViewKind::App, app.clone(), "Loja".into(), Size { width: 390, height: 844, scale: 1.0 }, None);
    server.takes(&desk);
    let share = |on: bool| views.command(&Command::ShareView { view: no, on, mode: Default::default(), direct: None }, moe_daemon::policy::Scope::Control).unwrap();
    until("there is a way to it", || share(true).is_ok());
    let link = views.list()[0].shared.clone().unwrap().link;

    let mut ana = Guest::comes(&server, &link, "Ana");
    assert_eq!(ana.told("title").unwrap(), "Loja");
    ana.says(r#"{"Room":{"width":390,"height":700,"scale":2.0}}"#);
    let picture = ana.hears(|m| matches!(m, Message::Binary(_)).then(|| m.clone().into_data())).unwrap();
    assert_eq!(picture[..], [3, 0, 0, 0, 134, 1, 76, 3, 0xff, 0xd8, 9]);
    for n in 2..=12 {
        ana.says(r#""Got""#);
        let picture = ana.hears(|m| matches!(m, Message::Binary(_)).then(|| m.clone().into_data())).unwrap();
        assert!(picture[8..] == large(n), "picture {n} came with {} bytes", picture.len());
    }
    ana.says(r#"{"Input":{"Down":{"x":5.0,"y":6.0}}}"#);
    until("the app is touched", || *app.0.lock().unwrap() == ["Down { x: 5.0, y: 6.0 }"]);
    let mut bia = Guest::comes(&server, &link, "Bia");
    let points = |g: &mut Guest| loop {
        let who = g.told("who").unwrap();
        if let Some(at) = who.as_array().unwrap().iter().find(|w| w["name"] == "Ana").map(|w| w["at"].clone()) {
            break at;
        }
    };
    assert_eq!(points(&mut bia), serde_json::json!([5.0, 6.0]));
    assert_eq!(views.list()[0].shared.as_ref().unwrap().guests.len(), 2);

    // Not a word of the protocol of Moe is one of theirs: each command there is ends the guest who says it.
    for kind in Command::KINDS {
        let mut eve = Guest::comes(&server, &link, "Eve");
        eve.told("you").unwrap();
        eve.says(&serde_json::json!({ "id": 1, "type": kind, "data": {} }).to_string());
        assert_eq!(eve.told("result").unwrap_err(), "what", "{kind}");
    }
    let wrong = format!("{}x", &link[..link.len() - 1]);
    assert_eq!(Guest::comes(&server, &wrong, "Eve").told("you").unwrap_err(), "ended");

    share(false).unwrap();
    assert_eq!(ana.hears(|_| None::<()>).unwrap_err(), "ended");
    assert_eq!(bia.hears(|_| None::<()>).unwrap_err(), "ended");
    assert_eq!(Guest::comes(&server, &link, "Ana").told("you").unwrap_err(), "ended");
    until("none is left", || desk.remote.auth().audit_lines(1000).iter().filter(|r| r.kind == "view_guest").count() >= 4);
}

/// To look at the page of a guest by hand: a view that moves, shared for `MOE_STAY` seconds, with its link in the file `MOE_LINK`.
#[test]
#[ignore = "by hand"]
fn central_1379_stays_for_a_look() {
    struct Moves(Vec<u8>, Instant);
    impl Engine for Moves {
        fn gone(&self) -> bool {
            false
        }
        fn size(&self, _: u64, _: Size) {}
        fn input(&self, _: u64, input: Input) {
            println!("{:?} {input:?}", self.1.elapsed());
        }
        fn watch(&self, _: u64, cast: Option<Cast>) {
            println!("{:?} {cast:?}", self.1.elapsed());
        }
        fn shot(&self, _: u64, seen: u64) -> Option<(u64, std::sync::Arc<str>)> {
            let n = self.1.elapsed().as_millis() as u64 / 100 + 1;
            (seen < n).then(|| (n, base64::engine::general_purpose::STANDARD.encode(&self.0).into()))
        }
    }
    let var = |name: &str| std::env::var(name).expect(name);
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut server = Server { port: far_from(port), inside: Some(port), dir: moe_tmp::TempPath::dir("central-1379-look"), runs: None };
    server.start();
    server.person();
    let desk = Moe::new_in(server.dir.path().join("a"), "/desk");
    let app = std::sync::Arc::new(Moves(std::fs::read(var("MOE_PICTURE")).unwrap(), Instant::now()));
    struct Has(std::sync::Arc<Moves>);
    impl Source for Has {
        fn ready(&self) -> bool {
            true
        }
        fn start(&self) -> Result<std::sync::Arc<dyn Engine>, String> {
            Ok(self.0.clone())
        }
    }
    // With `MOE_ENGINE_PROGRAM` the page of `MOE_APP` is a real one, that all of them are in.
    let real = std::env::var_os("MOE_ENGINE_PROGRAM").is_some();
    let source: Box<dyn Source> = if real { Box::new(moe_daemon::views::Installed::new(server.dir.path(), true)) } else { Box::new(Has(app.clone())) };
    let views = Views::new(source);
    desk.remote.set_views(views.clone());
    // With `MOE_APP`, a program that is on here, each one opens that by themselves; with `MOE_TURNS` it is presented.
    let program = std::env::var("MOE_APP").ok();
    let no = match &program {
        Some(at) => views.open(at, None, None).unwrap(),
        None => views.show(ViewKind::App, app, "Loja".into(), Size { width: 1280, height: 800, scale: 2.0 }, None),
    };
    let mode = match (&program, std::env::var("MOE_TURNS")) {
        (_, Ok(_)) => moe_proto::ViewMode::Turns,
        (Some(_), _) if !real => moe_proto::ViewMode::Each,
        _ => moe_proto::ViewMode::Together,
    };
    server.takes(&desk);
    let share = || views.command(&Command::ShareView { view: no, on: true, mode, direct: Some(true) }, moe_daemon::policy::Scope::Control).unwrap();
    until("there is a way to it", || share().is_ok());
    std::fs::write(var("MOE_LINK"), views.list()[0].shared.clone().unwrap().link).unwrap();
    let end = Instant::now() + Duration::from_secs(var("MOE_STAY").parse().unwrap());
    // With `MOE_OWNER` the person points in it too: their mouse goes down the page, rests, and goes up.
    if let Ok(room) = std::env::var("MOE_OWNER") {
        let (width, height) = room.split_once('x').unwrap();
        let room = Size { width: width.parse().unwrap(), height: height.parse().unwrap(), scale: 2.0 };
        let (mut mine, views) = (views.look(no).unwrap(), views.clone());
        // With `MOE_SIZES` they also give the page one size after another, and the one of a phone.
        let sizes = std::env::var_os("MOE_SIZES").is_some();
        let act = move |act| drop(views.command(&Command::ActOnView { view: no, act }, moe_daemon::policy::Scope::Control));
        std::thread::spawn(move || {
            mine.say(Viewer::Room(room), true);
            for n in 0..u32::MAX {
                match n % 10 {
                    2 if sizes => act(ViewAct::Size(Some((1920, 1080)))),
                    4 if sizes => act(ViewAct::Size(Some((1280, 960)))),
                    6 if sizes => act(ViewAct::Shape(ViewShape::Phone)),
                    8 if sizes => act(ViewAct::Shape(ViewShape::Computer)),
                    9 if sizes => act(ViewAct::Size(None)),
                    _ => {}
                }
                for step in 0..60 {
                    let by = if n % 2 == 0 { step } else { 59 - step } as f32 / 59.0;
                    mine.say(Viewer::Input(Input::Move { x: 200.0 + 500.0 * by, y: 150.0 + 300.0 * by }), true);
                    std::thread::sleep(Duration::from_millis(8));
                }
                std::thread::sleep(Duration::from_millis(1000));
                // With `MOE_PANEL` one opens in their window while the mouse rests, and closes: the page has another size in each frame of it.
                for step in (0..=25).chain((0..25).rev()).filter(|_| std::env::var_os("MOE_PANEL").is_some()) {
                    let by = |of: u32, most: u32| of - most * step / 25;
                    mine.say(Viewer::Room(Size { width: by(room.width, 320), height: by(room.height, 90), ..room }), true);
                    std::thread::sleep(Duration::from_millis(if step == 25 { 600 } else { 16 }));
                }
                std::thread::sleep(Duration::from_millis(1000));
            }
        });
    }
    while Instant::now() < end {
        std::thread::sleep(Duration::from_secs(2));
        // The person hands the first turn on, two seconds after somebody asked for it.
        if views.list()[0].shared.as_ref().is_some_and(|s| s.turn == 0 && !s.line.is_empty()) {
            let _ = views.command(&Command::PassTurn { view: no, to: None }, moe_daemon::policy::Scope::Control);
        }
    }
    println!("{:?}", desk.remote.auth().audit_lines(100).into_iter().filter(|r| r.kind == "view_guest").map(|r| r.target).collect::<Vec<_>>());
}
