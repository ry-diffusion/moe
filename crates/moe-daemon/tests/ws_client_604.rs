//! Card #604 (ADR 0049 section 9 phase D, ADR 0063, ADR 0085): the native client's WebSocket transport against a real daemon.
//!
//! A headless Host (in-memory store, disposable HOME, a fake agent that speaks ACP), the daemon's own network server with a freshly paired
//! device, and a `moe_host::ws_client::WsClient` (`Transport::WebSocket`) on the other end. The client lists the sessions, sends a message to
//! the fake agent and sees its answer, steers (on an idle session the daemon serves it as a send), sees a card change lane, survives a
//! dropped link by resuming, and is refused for good on a bad token. The test re-runs itself as a child process with a disposable `HOME`
//! (as `headless_564.rs` does) and never touches the user's `moe.db`; every wait has a ceiling.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use moe_daemon::auth::{Auth, AuthConfig, Clock};
use moe_daemon::mcp::handle;
use moe_daemon::net::{self, Config, Role};
use moe_daemon::policy::Scope;
use moe_host::actor::HostActor;
use moe_host::host::{AgentCommand, Host};
use moe_host::hub::{BoardMirror, Client as _, SessionMirror, Transport};
use moe_host::orchestra::project_key;
use moe_host::ws_client::{Link, Refusal, Secret, WsClient, WsConfig};
use moe_proto::{Command as Cmd, ErrorCode, Event, Lane, Reply, RequestId, SessionsReply};
use serde_json::json;

const CHILD: &str = "MOE_TEST_604_CHILD";
const TEST: &str = "native_client_over_websocket_lists_sends_and_sees_a_card_move";
/// The whole scenario's ceiling; each wait below has its own, smaller one.
const CEILING: Duration = Duration::from_secs(150);
const STEP: Duration = Duration::from_secs(40);

fn git(d: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(d)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// The parent: starts the child on a disposable HOME and waits for it, with a ceiling.
#[test]
fn native_client_over_websocket_lists_sends_and_sees_a_card_move() {
    if std::env::var_os(CHILD).is_some() {
        scenario();
        return;
    }
    let home = moe_tmp::TempPath::new("m604", "");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let exe = std::env::current_exe().unwrap();
    let mut cmd = Command::new(exe);
    cmd.args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env(CHILD, &*home)
        .env("HOME", &*home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for var in [
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
    ] {
        cmd.env_remove(var);
    }
    let mut child = cmd.spawn().expect("start the child test process");
    let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let drain = |mut pipe: Box<dyn std::io::Read + Send>| {
        std::thread::Builder::new().name("moe-test-pipe".into()).spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        }).unwrap()
    };
    let readers = [drain(Box::new(out)), drain(Box::new(err))];
    let started = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break Some(s);
        }
        if started.elapsed() > CEILING + Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut logs = readers.into_iter().map(|r| r.join().unwrap_or_default());
    let (stdout, stderr) = (
        logs.next().unwrap_or_default(),
        logs.next().unwrap_or_default(),
    );
    let _ = std::fs::remove_dir_all(&home);
    let status = status.unwrap_or_else(|| panic!("the child scenario hung past its ceiling and was killed\n--- stdout\n{stdout}\n--- stderr\n{stderr}"));
    assert!(
        status.success(),
        "the child scenario failed ({status})\n--- stdout\n{stdout}\n--- stderr\n{stderr}"
    );
}


/// A TCP forwarder between the client and the daemon (what an SSH tunnel is), so a test can cut the link without touching the server.
struct Proxy {
    addr: std::net::SocketAddr,
    live: Arc<std::sync::Mutex<Vec<std::net::TcpStream>>>,
}

impl Proxy {
    fn start(to: std::net::SocketAddr) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let live: Arc<std::sync::Mutex<Vec<std::net::TcpStream>>> = Arc::default();
        let l = live.clone();
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let Ok(server) = std::net::TcpStream::connect(to) else { continue };
                for s in [&client, &server] {
                    if let Ok(c) = s.try_clone() {
                        l.lock().unwrap().push(c);
                    }
                }
                for (mut from, mut into) in [(client.try_clone().unwrap(), server.try_clone().unwrap()), (server, client)] {
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut from, &mut into);
                        let _ = into.shutdown(std::net::Shutdown::Both);
                    });
                }
            }
        });
        Self { addr, live }
    }

    /// Cuts every connection now; new ones are accepted.
    fn sever(&self) {
        for s in self.live.lock().unwrap().drain(..) {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// The client side of the scenario: the transport as the screens hold it, and the mirrors they read.
struct Screen {
    t: Transport,
    board: BoardMirror,
    sessions: SessionMirror,
    /// Every envelope seen, oldest first, for a failure message and for the checks.
    seen: Vec<moe_proto::Envelope>,
}

impl Screen {
    fn new(t: Transport) -> Self {
        Self { t, board: BoardMirror::default(), sessions: SessionMirror::default(), seen: Vec::new() }
    }

    /// One turn of what a view does: fetch what the mirrors want, fold in what arrived.
    fn pump(&mut self) {
        let link_up = matches!(&self.t, Transport::WebSocket(w) if w.is_connected());
        if link_up && self.board.needs_fetch() {
            let id = self.t.send(Cmd::BoardSnapshot { project: None, card: None, lanes: vec![], all: Some(true) });
            self.board.fetch_sent(id);
        }
        if link_up && self.sessions.needs_list() {
            let id = self.t.send(SessionMirror::list_command());
            self.sessions.list_sent(id);
        }
        if link_up {
            for (key, cmd) in self.sessions.wanted(moe_host::hub::FIRST_PAGE) {
                let id = self.t.send(cmd);
                self.sessions.sent(&key, id);
            }
        }
        for env in self.t.poll() {
            self.board.apply(env.clone());
            self.sessions.apply(env.clone());
            self.seen.push(env);
        }
    }

    fn until(&mut self, what: &str, mut check: impl FnMut(&mut Screen) -> bool) {
        let end = Instant::now() + STEP;
        loop {
            self.pump();
            if check(self) {
                return;
            }
            assert!(Instant::now() < end, "timed out after {STEP:?}: {what}\nlink: {:?}\nseen: {:?}\nmirror: {:?}", self.link(), self.seen.iter().map(|e| (e.seq, e.event.kind())).collect::<Vec<_>>(), self.sessions.keys().map(|k| (k.to_string(), self.sessions.session(k).map(|s| (s.is_fetched(), s.window().iter().map(|i| format!("{i:?}").chars().take(90).collect::<String>()).collect::<Vec<_>>())))).collect::<Vec<_>>());
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn link(&self) -> Option<Link> {
        match &self.t {
            Transport::WebSocket(w) => Some(w.link()),
            Transport::InProcess(_) => None,
        }
    }

    /// Sends and waits for the answer to exactly this command.
    fn ask(&mut self, cmd: Cmd) -> Result<Reply, moe_proto::ProtoError> {
        let id: RequestId = self.t.send(cmd);
        let mut out = None;
        self.until("the answer to a command", |s| {
            out = s.seen.iter().find_map(|e| match &e.event {
                Event::Reply { id: i, reply } if *i == id => Some(Ok(reply.clone())),
                Event::Error { id: Some(i), error } if *i == id => Some(Err(error.clone())),
                _ => None,
            });
            out.is_some()
        });
        out.unwrap()
    }

    fn card_lane(&self, id: i64) -> Option<Lane> {
        self.seen.iter().rev().find_map(|e| match &e.event {
            Event::CardChanged { card } if card.id == id => Some(card.lane),
            _ => None,
        })
    }

    fn transcript_has(&self, key: &str, text: &str) -> bool {
        self.sessions.session(key).is_some_and(|s| s.window().iter().any(|i| format!("{i:?}").contains(text)))
    }
}

fn ws(t: &Transport) -> &WsClient {
    match t {
        Transport::WebSocket(w) => w,
        Transport::InProcess(_) => panic!("not a websocket"),
    }
}

fn cfg(addr: std::net::SocketAddr, token: &str) -> WsConfig {
    let mut c = WsConfig::new(addr.to_string(), Secret::new(token));
    c.backoff_min = Duration::from_millis(50);
    c.backoff_max = Duration::from_millis(200);
    c
}

fn scenario() {
    let started = Instant::now();
    // 0. Nothing here may touch the user's data: the child's data directory is under the disposable HOME, the store is in memory.
    let home = PathBuf::from(std::env::var_os(CHILD).unwrap());
    assert!(moe_db::data_dir().starts_with(&home), "the data dir is not under the disposable HOME");
    const { assert!(moe_host::IN_MEMORY_STORE, "this test runs on the in-memory store, never on moe.db") };
    // The preference that opens the listener is off in a fresh store (card #604: the remote path stays off by default).
    assert!(!moe_host::settings::remote_enabled(), "remote.enabled is false by default");

    // 1. A project, a card in its inbox with a brief and its consequences report on file (as headless_564 does).
    let dir = home.join("proj");
    std::fs::create_dir_all(dir.join(".moe")).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join(".moe/worktree.toml"), "gates = 'true'\nmin_free_gb = 0\n").unwrap();
    std::fs::write(dir.join("a"), "a").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "a"]);
    moe_host::orchestra::set_base_branch(&dir, "main");
    let project = project_key(&dir);

    // 2. A fake agent: answers every prompt with the text "pong" and ends the turn.
    let agent_dir = home.join("agent");
    std::fs::create_dir_all(&agent_dir).unwrap();
    let prompts = agent_dir.join("prompts.txt");
    let script = format!(
        r#"read l; echo '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1}}}}'
read l; echo '{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"s1"}}}}'
while read l; do
  case "$l" in
    *session/prompt*)
      echo "$l" >> "{}"
      id=$(echo "$l" | sed 's/.*"id":\([0-9]*\).*/\1/')
      echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"pong"}}}}}}}}'
      echo '{{"jsonrpc":"2.0","id":'$id',"result":{{"stopReason":"end_turn"}}}}' ;;
  esac
done"#,
        prompts.display()
    );
    std::fs::write(agent_dir.join("agent.sh"), script).unwrap();

    // 3. The daemon's pieces: a headless Host serving the hub, the network server over it, one paired device.
    let mut host = Host::new();
    host.headless = true;
    host.agent_command = Some(AgentCommand { bin: "/bin/sh".into(), args: vec![agent_dir.join("agent.sh").display().to_string()] });
    let actor = HostActor::start(host);
    let h = actor.handle();
    let hub = moe_host::hub::Hub::default();
    let shell = Arc::new(std::sync::Mutex::new(Vec::new()));
    {
        let (hub, shell) = (hub.clone(), shell.clone());
        h.set_hook(move |host| host.serve_hub_headless(&hub, &shell));
    }
    let waker = h.clone();
    hub.set_waker(move || waker.wake());

    // The daemon's pump applies the agent's event streams to the sessions (without it the fake agent's text never reaches a transcript).
    let pump = moe_daemon::pump::start(&h, hub.clone());

    let now = Arc::new(AtomicU64::new(1_800_000_000_000));
    let clock: Clock = Arc::new(move || now.load(Ordering::SeqCst));
    let auth = Auth::new(moe_db::Db::memory().unwrap(), clock, AuthConfig::default(), None);
    let (code, _) = auth.issue_code(Scope::Control).unwrap();
    let token = auth.pair(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), &code.expose(), "native client test").unwrap().token.expose().to_string();
    let mut netcfg = Config::new(auth.clone(), Role::Main);
    netcfg.ring = 1024;
    let server = net::start(hub.clone(), 0, netcfg).expect("the listener binds");
    let addr = server.addr();

    // 4. A worker session with the fake agent, started the way Autopilot starts it (the explicit per-project setting), for the card.
    let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: project.clone(), title: "remote card".into(), spec: "make the thing".into(), ..Default::default() })).expect("card added");
    let card = moe_host::store::with("test: card", move |db| db.card(id)).unwrap();
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).expect("report stored");
    let cached = card.clone();
    h.test_call("cache", move |host| host.put_card_in_cache(&cached)).unwrap();
    moe_host::store::set_setting("test: autopilot on", &format!("autopilot:{project}"), "1");
    moe_host::store::flush();
    h.post(Host::autopilot_tick);
    let end = Instant::now() + STEP;
    let (key, epoch) = loop {
        moe_host::store::flush();
        if let Some(c) = moe_host::store::with("test: card", move |db| db.card(id)).filter(|c| c.lane == "building" && c.session_key.is_some()) {
            break (c.session_key.unwrap(), c.lease_epoch);
        }
        assert!(Instant::now() < end, "Autopilot did not start the worker");
        std::thread::sleep(Duration::from_millis(30));
    };
    let end = Instant::now() + STEP;
    while !std::fs::read_to_string(&prompts).is_ok_and(|p| p.contains("make the thing")) {
        assert!(Instant::now() < end, "the fake agent never got the brief");
        std::thread::sleep(Duration::from_millis(30));
    }

    let proxy = Proxy::start(addr);

    // 5. The native client connects by WebSocket with the paired token.
    let mut screen = Screen::new(Transport::WebSocket(WsClient::connect(cfg(proxy.addr, &token), None)));
    screen.until("the connection", |s| s.link().is_some_and(|l| matches!(l, Link::Connected { .. })));

    // 6. It lists the sessions (a typed reply) and its mirror learns of them from the events.
    let Ok(Reply::Sessions(SessionsReply { sessions, .. })) = screen.ask(Cmd::ListSessions { all: Some(true), status: None, project: None, session_id: None }) else { panic!("ListSessions did not answer with the sessions") };
    assert!(sessions.iter().any(|s| s.session_id == key), "the worker's session is listed: {sessions:?}");
    screen.until("the session mirror to know the worker", |s| s.sessions.session(&key).is_some());
    screen.sessions.want(&key);

    // 7. Send: the fake agent gets the text and its answer arrives as a transcript item.
    let Ok(Reply::Delivered(d)) = screen.ask(Cmd::Send { session_id: key.clone(), message: "hello from the native client".into(), priority: None, images: vec![], files: vec![] }) else { panic!("Send was not delivered") };
    assert!(d.delivery == "sent" || d.delivery == "queued", "{d:?}");
    screen.until("the agent to get the message", |_| std::fs::read_to_string(&prompts).is_ok_and(|p| p.contains("hello from the native client")));
    screen.until("the answer in the transcript", |s| s.transcript_has(&key, "pong"));
    screen.until("the user's message in the transcript", |s| s.transcript_has(&key, "hello from the native client"));

    // 8. Steer on an idle session is a send; steer into a running turn is the daemon's typed "not available", never silence.
    screen.until("the turn to end", |s| {
        let _ = s;
        h.test_read("idle", {
            let key = key.clone();
            move |host| host.sessions.iter().any(|x| x.key == key && !x.running && x.turn_started.is_none())
        })
        .unwrap_or(false)
    });
    match screen.ask(Cmd::Steer { session_id: key.clone(), message: "steering words".into() }) {
        Ok(Reply::Delivered(_)) => {}
        Err(e) => assert_eq!(e.code, ErrorCode::NotAvailable, "a steer the daemon cannot serve is a typed error: {e}"),
        other => panic!("unexpected steer answer {other:?}"),
    }

    // 9. The board: the snapshot has the card, and a move made on the host (the worker's own board_move) arrives as CardChanged.
    screen.until("the board snapshot", |s| s.board.loaded());
    assert!(screen.board.project(&project).iter().any(|c| c.id == id), "the card is on the remote board");
    let proof = moe_host::store::with("test: tokens", |db| db.session_tokens()).and_then(|t| t.into_iter().find(|(k, _)| *k == key).map(|(_, t)| t)).expect("the worker has a token");
    let said = handle(&h, &hub, &moe_mcp::Request { tool: "board_move".into(), args: json!({"card": id, "lane": "needs_you", "epoch": epoch, "note": "a question"}), from: Some(key.clone()), token: Some(proof) });
    assert!(said.is_ok(), "board_move: {said:?}");
    screen.until("the card to show needs_you", |s| s.card_lane(id) == Some(Lane::NeedsYou));
    screen.until("the board mirror to agree", |s| s.board.project(&project).iter().any(|c| c.id == id && c.lane == Lane::NeedsYou));

    // 10. A dropped link: the client reconnects by itself and resumes (no resync needed inside the ring); a command sent while
    // it is down fails at once with a typed error and is never replayed.
    let before = ws(&screen.t).link();
    assert!(matches!(before, Link::Connected { .. }));
    proxy.sever();
    screen.until("the client to notice the drop", |s| !matches!(s.link(), Some(Link::Connected { .. })));
    let lost = screen.t.send(Cmd::Ping);
    screen.until("an error for the command sent while down", |s| s.seen.iter().any(|e| matches!(&e.event, Event::Error { id: Some(i), error } if *i == lost && error.code == ErrorCode::NotAvailable)));
    screen.until("the client to be connected again", |s| s.link().is_some_and(|l| matches!(l, Link::Connected { .. })));
    let Ok(_) = screen.ask(Cmd::Ping) else { panic!("a ping after the reconnect") };

    // 11. A bad token is refused for good: nothing retries, and commands still get an answer.
    let mut bad = Screen::new(Transport::WebSocket(WsClient::connect(cfg(addr, "not-a-device-token"), None)));
    bad.until("the refusal", |s| matches!(s.link(), Some(Link::Refused(Refusal::Token))));
    let id = bad.t.send(Cmd::Ping);
    bad.until("an error on a refused link", |s| s.seen.iter().any(|e| matches!(&e.event, Event::Error { id: Some(i), .. } if *i == id)));
    assert!(matches!(bad.link(), Some(Link::Refused(Refusal::Token))), "still refused, no retry");

    assert!(started.elapsed() < CEILING, "the scenario took too long");
    drop(screen);
    drop(bad);
    drop(server);
    pump.stop();
    drop(actor);
}
