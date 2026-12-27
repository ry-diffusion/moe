//! Card MOE-1378: two Moes of one account open each other through the central server (`central/`), which is another program, in Go. So it runs only
//! by hand, where that was built (`cd central && go build -o /tmp/central .`), with `MOE_CENTRAL_BIN=/tmp/central` and the ignored tests on.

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

use crate::links_1293::{Moe, until};

const TOKEN: &str = "the-session-of-the-person";

struct Server {
    port: u16,
    dir: moe_tmp::TempPath,
    runs: Option<Child>,
}

impl Server {
    fn start(&mut self) {
        let program = std::env::var("MOE_CENTRAL_BIN").expect("MOE_CENTRAL_BIN");
        let mut run = Program::new(program);
        run.env("MOE_ADDRESS", self.address()).env("PORT", self.port.to_string()).env("MOE_DATA", self.dir.path()).env("MOE_SETUP", "UNUSED");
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
    let mut server = Server { port, dir: moe_tmp::TempPath::dir("central-1378"), runs: None };
    server.start();
    server.person();
    let (laptop, desk) = (Moe::new_in(server.dir.path().join("a"), "/laptop"), Moe::new_in(server.dir.path().join("b"), "/desk"));
    server.takes(&laptop);
    assert_eq!(others(&laptop), [], "it is alone, and is not told of itself");
    server.takes(&desk);
    until("each hears of the other", || others(&laptop).len() == 1 && others(&desk).len() == 1);
    until("the desk opens the laptop", || projects(&desk).is_some_and(|p| p == ["/laptop"]));
    until("the laptop opens the desk", || projects(&laptop).is_some_and(|p| p == ["/desk"]));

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
