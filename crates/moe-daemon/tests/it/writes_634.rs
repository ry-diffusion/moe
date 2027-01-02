//! Card #634 (ADR 0012, ADR 0049 section 7, ADR 0064): over a real WebSocket, a paired device with control moves a card and steers a RUNNING
//! turn, and a read-only device is refused every write with a typed `forbidden` before anything runs. Every command is audited with the
//! device and the command's kind, on success, on a refusal by the scope and on a refusal by the Host (`not_found`).
//! The Host is the daemon's own (headless, in-memory store, a fake agent that holds its turn open until `release` exists). The wire is the
//! protocol's: each command is a `MessagePack` `CommandFrame` and each answer an `Envelope`, so this is also the round trip of the codec.
// The fake agent is a /bin/sh script: unix only.
#![cfg(unix)]

use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use moe_acp::{AgentKind, Client};
use moe_core::Level;
use moe_daemon::auth::{Auth, AuthConfig, Clock};
use moe_daemon::net::{self, Config, Role};
use moe_daemon::policy::Scope;
use moe_host::actor::HostActor;
use moe_host::host::Host;
use moe_host::session::Session;
use moe_proto::{ClientKind, Command, CommandFrame, Envelope, ErrorCode, Event, Hello, HelloFrame, Lane, PROTOCOL, ProtoError, ProtoVersion, Reply, RequestId, WelcomeFrame};
use tungstenite::{Message, WebSocket};
use tungstenite::client::IntoClientRequest as _;

const WAIT: Duration = Duration::from_secs(20);

struct Fake {
    dir: moe_tmp::TempPath,
    client: Arc<Client>,
    acp: String,
    _events: futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>,
}

impl Fake {
    fn start(name: &str) -> Self {
        let dir = moe_tmp::TempPath::new(name, "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read l; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
while read l; do
  echo "$l" >> lines.txt
  id=$(echo "$l" | sed 's/.*"id":\([0-9]*\).*/\1/')
  case "$l" in
    *session/prompt*) ( while [ ! -f release ] && kill -0 $PPID 2>/dev/null; do sleep 0.05; done; echo '{"jsonrpc":"2.0","id":'$id',"result":{"stopReason":"end_turn"}}' ) & ;;
    *) echo '{"jsonrpc":"2.0","id":'$id',"result":{}}' ;;
  esac
done"#;
        let file = dir.join("agent.sh");
        std::fs::write(&file, script).unwrap();
        let (tx, events) = futures::channel::mpsc::unbounded();
        let client = Client::spawn_command_with_env("/bin/sh", &[file.display().to_string()], &dir, tx, &[]).unwrap();
        let (acp, _) = futures::executor::block_on(client.open_session(&dir, vec![], serde_json::json!({}))).unwrap();
        Self { dir, client, acp, _events: events }
    }

    fn lines(&self) -> String {
        std::fs::read_to_string(self.dir.join("lines.txt")).unwrap_or_default()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.client.terminate();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Rig {
    actor: HostActor,
    server: net::Server,
    auth: Arc<Auth>,
    fake: Fake,
}

impl Rig {
    fn new(name: &str) -> Self {
        let fake = Fake::start(name);
        let mut host = Host::new();
        host.headless = true;
        let mut s = Session::new(1, AgentKind::Claude, fake.dir.to_path_buf(), Level::Off);
        s.key = "chat-634".into();
        s.role = "chat".into();
        s.client = Some(fake.client.clone());
        s.acp_id = Some(fake.acp.clone());
        host.sessions.push(s);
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
        let now = Arc::new(AtomicU64::new(1_800_000_000_000));
        let clock: Clock = Arc::new(move || now.load(Ordering::SeqCst));
        let auth = Auth::new(moe_db::Db::memory().unwrap(), clock, AuthConfig::default(), None);
        let mut cfg = Config::new(auth.clone(), Role::Main);
        cfg.ring = 1024;
        let server = net::start(hub, 0, cfg).expect("the listener binds");
        Self { actor, server, auth, fake }
    }

    fn pair(&self, scope: Scope, name: &str) -> Peer {
        let (code, _) = self.auth.issue_code(scope).unwrap();
        let token = self.auth.pair(IpAddr::V4(Ipv4Addr::LOCALHOST), code.expose(), name).unwrap().token.expose().to_string();
        let tcp = TcpStream::connect(self.server.addr()).unwrap();
        tcp.set_read_timeout(Some(WAIT)).unwrap();
        let mut req = format!("ws://{}/v1", self.server.addr()).into_client_request().unwrap();
        req.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
        let (ws, _) = tungstenite::client(req, tcp).expect("upgrade on /v1");
        let mut peer = Peer { ws, next: 0 };
        peer.send(HelloFrame { hello: Hello { protocol: ProtoVersion(1), client: ClientKind::Desktop, resume_from: None } }.to_wire().unwrap());
        WelcomeFrame::from_wire(&peer.binary()).expect("a welcome");
        peer
    }

    fn audit_of(&self, device: &str, kind: &str) -> Vec<(String, Option<String>)> {
        self.auth.audit_lines(500).into_iter().filter(|l| l.device_name.as_deref() == Some(device) && l.kind == kind).map(|l| (l.result, l.target)).collect()
    }

    fn until(&self, what: &str, mut check: impl FnMut() -> bool) {
        let end = Instant::now() + WAIT;
        while !check() {
            assert!(Instant::now() < end, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn running(&self) -> bool {
        self.actor.handle().test_read("running", |host| host.session(1).is_some_and(|s| s.running)).unwrap()
    }
}

struct Peer {
    ws: WebSocket<TcpStream>,
    next: u64,
}

impl Peer {
    fn send(&mut self, bytes: Vec<u8>) {
        self.ws.send(Message::Binary(bytes.into())).unwrap();
    }

    fn binary(&mut self) -> Vec<u8> {
        loop {
            match self.ws.read().expect("a frame arrives") {
                Message::Binary(b) => return b.to_vec(),
                Message::Ping(_) | Message::Pong(_) => {}
                other => panic!("expected a binary frame, got {other:?}"),
            }
        }
    }

    /// Sends one command and returns its answer (events in between are skipped).
    fn ask(&mut self, command: Command) -> Result<Reply, ProtoError> {
        self.next += 1;
        let id = RequestId(self.next);
        self.send(CommandFrame { v: PROTOCOL, id, command }.to_wire().unwrap());
        loop {
            match Envelope::from_wire(&self.binary()).expect("an envelope").event {
                Event::Reply { id: i, reply } if i == id => return Ok(reply),
                Event::Error { id: Some(i), error } if i == id => return Err(error),
                _ => {}
            }
        }
    }
}

fn add_card(title: &str, lane: &str) -> i64 {
    moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: "/tmp/p634".into(), title: title.into(), lane: Some(lane.into()), ..Default::default() })).expect("card added")
}

fn cache(rig: &Rig, id: i64) {
    let card = moe_host::store::with("test: card", move |db| db.card(id)).unwrap();
    rig.actor.handle().test_call("cache", move |host| host.put_card_in_cache(&card)).unwrap();
}

fn lane_in_db(id: i64) -> String {
    moe_host::store::flush();
    moe_host::store::with("test: lane", move |db| db.card(id)).unwrap().lane
}

fn code(r: Result<Reply, ProtoError>) -> ErrorCode {
    r.expect_err("a refusal").code
}

/// Every write the daemon serves, with a session or card that does not exist, to see the Host's own refusal.
fn writes(card: i64, session: &str) -> Vec<Command> {
    vec![
        Command::Send { session_id: session.into(), message: "m".into(), priority: None, images: vec![], files: vec![], uploads: vec![] },
        Command::Steer { session_id: session.into(), message: "m".into() },
        Command::Cancel { session_id: session.into() },
        Command::Stop { session_id: session.into(), end: None, reason: None, lane: None },
        Command::Archive { session_id: session.into(), session_ids: vec![] },
        Command::AnswerPermission { session_id: session.into(), index: 0, option_id: Some("yes".into()), answers: None, remember: None },
        Command::MoveCard { card, lane: Lane::NeedsYou, note: None, depends_on: None, project: None },
        Command::DecideCard { card, text: "go".into(), project: None },
        Command::AcknowledgeConsequences { card, project: None },
        Command::CouncilOverturn { decision: card },
        Command::UploadBlob { mime: "image/png".into(), data: "aGk=".into() },
        Command::UploadFile { name: "../a.txt".into(), mime: "text/plain".into(), data: "aGk=".into() },
        // A piece and the end of a chunked upload (card #730): control, served by the connection itself.
        Command::UploadChunk { upload_id: "u-1".into(), index: 0, data: "aGk=".into() },
        Command::UploadFinish { upload_id: "u-1".into(), name: "a.bin".into(), mime: "application/zip".into(), chunks: 1, size: 2, sha256: "0".repeat(64), image: false },
        // Download is a control action too (card #724): the bytes of a session's pictures are not for a device that was paired to look.
        Command::GetBlob { sha256: "0".repeat(64), session_id: None, path: None },
    ]
}

#[test]
fn a_control_device_moves_a_card_and_steers_a_running_turn_and_each_command_is_audited() {
    let rig = Rig::new("moe-634-ws-control");
    let mut boss = rig.pair(Scope::Control, "boss");
    let card = add_card("remote card", "inbox");
    cache(&rig, card);

    // Send starts a turn the agent holds open; a steer then goes INTO it.
    let Ok(Reply::Delivered(d)) = boss.ask(Command::Send { session_id: "chat-634".into(), message: "first".into(), priority: None, images: vec![], files: vec![], uploads: vec![] }) else { panic!("send") };
    assert_eq!(d.delivery, "sent");
    rig.until("the turn to run", || rig.running() && rig.fake.lines().contains("first"));
    let Ok(Reply::Delivered(d)) = boss.ask(Command::Steer { session_id: "chat-634".into(), message: "mid-turn words".into() }) else { panic!("steer") };
    assert_eq!(d.delivery, "steered", "{d:?}");
    rig.until("the agent to get the steer", || rig.fake.lines().contains("mid-turn words"));
    assert!(rig.fake.lines().contains("_moe/steer"));

    // The board: the card moves, a decision is logged, and the answers are typed.
    let Ok(Reply::Moved(m)) = boss.ask(Command::MoveCard { card, lane: Lane::NeedsYou, note: Some("from afar".into()), depends_on: None, project: None }) else { panic!("move") };
    assert_eq!((m.card, m.lane), (card, Lane::NeedsYou));
    assert_eq!(lane_in_db(card), "needs_you");
    let Ok(Reply::CardNote(n)) = boss.ask(Command::DecideCard { card, text: "go left".into(), project: None }) else { panic!("decide") };
    assert_eq!(n.card, card);

    // Each of those is in the audit log with this device and the command's kind (never the message text).
    for (kind, target) in [("send", "session:chat-634"), ("steer", "session:chat-634"), ("move_card", &format!("card:{card}")), ("decide_card", &format!("card:{card}"))] {
        assert_eq!(rig.audit_of("boss", kind), vec![("ok".to_string(), Some(target.to_string()))], "{kind}");
    }
    // A refusal by the Host (no such session, no such card) is audited too, as an error.
    assert_eq!(code(boss.ask(Command::Steer { session_id: "nobody".into(), message: "x".into() })), ErrorCode::NotFound);
    assert_eq!(code(boss.ask(Command::MoveCard { card: 9_999_999, lane: Lane::NeedsYou, note: None, depends_on: None, project: None })), ErrorCode::NotFound);
    assert_eq!(code(boss.ask(Command::DecideCard { card: 9_999_999, text: "x".into(), project: None })), ErrorCode::NotFound);
    assert_eq!(rig.audit_of("boss", "steer").last().map(|l| l.0.as_str()), Some("error"));
    assert_eq!(rig.audit_of("boss", "move_card").last().map(|l| l.0.as_str()), Some("error"));
    assert_eq!(rig.audit_of("boss", "decide_card").last().map(|l| l.0.as_str()), Some("error"));
    std::fs::write(rig.fake.dir.join("release"), "").unwrap();
}

#[test]
fn every_write_gets_not_found_from_the_host_for_a_session_or_card_that_does_not_exist() {
    let rig = Rig::new("moe-634-ws-notfound");
    let mut boss = rig.pair(Scope::Control, "boss");
    for cmd in writes(9_999_999, "nobody") {
        let kind = cmd.kind();
        if kind == "get_blob" {
            assert_eq!(code(boss.ask(cmd)), ErrorCode::NotFound, "no such blob");
            assert_eq!(code(boss.ask(Command::GetBlob { sha256: "/etc/passwd".into(), session_id: None, path: None })), ErrorCode::BadRequest, "a path is not a name");
            continue;
        }
        if kind == "upload_blob" {
            // No target to miss: a bad payload is the typed refusal.
            assert!(boss.ask(cmd).is_ok(), "{kind}");
            assert_eq!(code(boss.ask(Command::UploadBlob { mime: "image/png".into(), data: "!!".into() })), ErrorCode::BadRequest);
            assert_eq!(code(boss.ask(Command::UploadBlob { mime: "text/html".into(), data: "aGk=".into() })), ErrorCode::BadRequest, "only pictures");
            // Upload then download by hash: the bytes come back as they went, with no path in the reply.
            let Ok(Reply::BlobStored(b)) = boss.ask(Command::UploadBlob { mime: "image/png".into(), data: "iVBORw0KGgo=".into() }) else { panic!("upload") };
            let Ok(Reply::Blob(got)) = boss.ask(Command::GetBlob { sha256: b.sha256, session_id: None, path: None }) else { panic!("download") };
            assert_eq!((got.mime.as_str(), got.data.as_str()), ("image/png", "iVBORw0KGgo="));
            continue;
        }
        if kind == "upload_file" {
            // Any type is data, a name with `../` is only a label, and empty is refused (the size limit is a host unit test: the 1 MiB frame cap is tighter on the wire).
            assert!(boss.ask(cmd).is_ok(), "{kind}");
            assert_eq!(code(boss.ask(Command::UploadFile { name: "a".into(), mime: "x/y".into(), data: String::new() })), ErrorCode::BadRequest, "empty");
            continue;
        }
        if kind == "upload_chunk" || kind == "upload_finish" {
            continue; // judged by `a_chunked_upload_...` below
        }
        assert_eq!(code(boss.ask(cmd)), ErrorCode::NotFound, "{kind}");
        assert_eq!(rig.audit_of("boss", kind).last().map(|l| l.0.clone()), Some("error".to_string()), "{kind} is audited");
    }
}

fn sha(b: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    Sha256::digest(b).iter().fold(String::new(), |s, x| s + &format!("{x:02x}"))
}

fn finish(id: &str, chunks: u32, whole: &[u8], sha256: String) -> Command {
    Command::UploadFinish { upload_id: id.into(), name: "big.bin".into(), mime: "application/zip".into(), chunks, size: whole.len() as u64, sha256, image: false }
}

#[test]
fn a_chunked_upload_above_one_frame_is_stored_and_bad_pieces_are_refused() {
    use base64::Engine as _;
    let rig = Rig::new("moe-730-ws-chunks");
    let mut boss = rig.pair(Scope::Control, "boss");
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    // 2 MiB in four pieces: each frame is under the 1 MiB cap, the whole is not.
    let whole: Vec<u8> = (0..2 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    let pieces: Vec<&[u8]> = whole.chunks(512 * 1024).collect();
    for (i, p) in pieces.iter().enumerate() {
        assert!(matches!(boss.ask(Command::UploadChunk { upload_id: "big-1".into(), index: i as u32, data: b64(p) }), Ok(Reply::Ack)), "piece {i}");
    }
    let Ok(Reply::BlobStored(b)) = boss.ask(finish("big-1", pieces.len() as u32, &whole, sha(&whole))) else { panic!("finish") };
    assert_eq!(b.sha256, sha(&whole), "stored as the file whose hash it is");
    assert_eq!(rig.audit_of("boss", "upload_finish"), vec![("ok".to_string(), Some("upload:big-1".to_string()))]);

    // A wrong SHA-256 is refused and nothing stays; a piece out of order drops its upload; a finish after that finds nothing.
    assert!(boss.ask(Command::UploadChunk { upload_id: "bad".into(), index: 0, data: b64(b"hi") }).is_ok());
    assert_eq!(code(boss.ask(finish("bad", 1, b"hi", sha(b"other")))), ErrorCode::BadRequest);
    assert!(boss.ask(Command::UploadChunk { upload_id: "gap".into(), index: 0, data: b64(b"hi") }).is_ok());
    assert_eq!(code(boss.ask(Command::UploadChunk { upload_id: "gap".into(), index: 2, data: b64(b"hi") })), ErrorCode::BadRequest);
    assert_eq!(code(boss.ask(finish("gap", 1, b"hi", sha(b"hi")))), ErrorCode::NotFound);
    // Too many open at once.
    for i in 0..moe_daemon::uploads::MAX_OPEN {
        assert!(boss.ask(Command::UploadChunk { upload_id: format!("o{i}"), index: 0, data: b64(b"hi") }).is_ok());
    }
    assert_eq!(code(boss.ask(Command::UploadChunk { upload_id: "one-more".into(), index: 0, data: b64(b"hi") })), ErrorCode::Busy);
}

#[test]
fn a_read_only_device_is_refused_every_write_before_anything_runs_and_each_refusal_is_audited() {
    let rig = Rig::new("moe-634-ws-read");
    let mut watcher = rig.pair(Scope::Read, "watcher");
    let card = add_card("untouchable", "inbox");
    cache(&rig, card);
    for cmd in writes(card, "chat-634") {
        let kind = cmd.kind();
        let e = watcher.ask(cmd).expect_err(kind);
        assert_eq!(e.code, ErrorCode::Forbidden, "{kind}: {e}");
        assert!(e.message.contains("read-only"), "{kind}: {e}");
        let rows = rig.audit_of("watcher", kind);
        assert_eq!(rows.len(), 1, "{kind} is audited once");
        assert_eq!(rows[0].0, "denied", "{kind}");
    }
    // Nothing ran: the card is where it was, the agent heard nothing, the session still lives.
    assert_eq!(lane_in_db(card), "inbox");
    assert_eq!(rig.fake.lines(), "");
    assert!(rig.actor.handle().test_read("alive", |h| h.session(1).is_some_and(|s| !s.archived)).unwrap());
    // A read still works for the same device.
    assert!(matches!(watcher.ask(Command::Ping), Ok(Reply::Pong)));
}

/// Card #1124: the stage 2 writes a control device may send, on a session or project that does not exist (`nobody`, `/nonexistent/...`).
fn stage_2_control(session: &str) -> Vec<Command> {
    vec![
        Command::RenameSession { session_id: session.into(), title: "Parser fix".into() },
        Command::ForkSession { session_id: session.into() },
        Command::PromoteOrchestrator { session_id: session.into(), replace: false },
        Command::StartOrchestrator { project: "/nonexistent/1124".into() },
        Command::SwitchBranch { project: "/nonexistent/1124".into(), branch: "main".into() },
        Command::DismissNotice { owner: "Moe".into(), id: "none".into() },
        Command::ActNotice { owner: "Moe".into(), id: "none".into(), action: "none".into() },
    ]
}

/// Card #1124, ADR 0064: settings, folders outside the listed ones, the host's screen and deleting are for the host itself.
fn stage_2_local(dir: &str) -> Vec<Command> {
    vec![
        Command::DeleteSessions { session_ids: vec!["chat-634".into()] },
        Command::MoveSession { session_id: "chat-634".into(), before: "chat-634".into() },
        Command::OpenFolder { session_id: "chat-634".into(), app: None },
        Command::AddProject { path: dir.into() },
        Command::NewProject { path: dir.into() },
        Command::EditProject { project: dir.into(), name: Some("x".into()), icon: None, code: None },
        Command::RemoveProject { project: dir.into() },
        Command::EditSidebar { edit: moe_proto::LayoutOp::CreateGroup("x".into()) },
    ]
}

#[test]
fn stage_2_writes_are_refused_to_a_read_device_and_the_local_ones_to_every_device() {
    let rig = Rig::new("moe-1124-ws-refused");
    let (mut watcher, mut boss) = (rig.pair(Scope::Read, "watcher"), rig.pair(Scope::Control, "boss"));
    let dir = rig.fake.dir.display().to_string();
    let local = stage_2_local(&dir);
    for cmd in stage_2_control("chat-634").into_iter().chain(local.clone()) {
        let kind = cmd.kind();
        assert_eq!(code(watcher.ask(cmd)), ErrorCode::Forbidden, "{kind}");
        assert_eq!(rig.audit_of("watcher", kind).iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["denied"], "{kind}");
    }
    for cmd in local {
        let kind = cmd.kind();
        let e = boss.ask(cmd).expect_err(kind);
        assert!(e.code == ErrorCode::Forbidden && e.message.contains("only on the host itself"), "{kind}: {e}");
        assert_eq!(rig.audit_of("boss", kind).iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["denied"], "{kind}");
    }
    // Nothing ran.
    let seen = rig.actor.handle().test_read("state", |h| (h.sessions.len(), h.session(1).map(|s| (s.title.clone(), s.role.clone())), h.projects.len(), h.sidebar_layout.is_default())).unwrap();
    assert_eq!((seen.0, seen.1.map(|s| s.1), seen.2, seen.3), (1, Some("chat".to_string()), 0, true));
    // Reading stays open to it.
    assert!(matches!(watcher.ask(Command::ExportSession { session_id: "chat-634".into() }), Ok(Reply::Markdown(_))));
    assert!(matches!(watcher.ask(Command::ListNotices), Ok(Reply::Notices(_))));
}

#[test]
fn a_control_device_runs_the_stage_2_writes_and_hears_the_reason_of_a_refusal() {
    let rig = Rig::new("moe-1124-ws-control");
    let mut boss = rig.pair(Scope::Control, "boss");
    for cmd in stage_2_control("nobody") {
        let kind = cmd.kind();
        let e = boss.ask(cmd).expect_err(kind);
        assert!(e.code == ErrorCode::NotFound && e.reason.is_some(), "{kind}: {e:?}");
        assert_eq!(rig.audit_of("boss", kind).last().map(|l| l.0.clone()), Some("error".to_string()), "{kind}");
    }
    let dir = rig.fake.dir.to_path_buf();
    let git = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&dir).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).output().unwrap().status.success(), "{args:?}");
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "one"]);
    git(&["branch", "side"]);
    let listed = dir.clone();
    rig.actor.handle().test_call("setup", move |h| {
        h.projects.push(listed);
        let button = moe_core::notice::Button { label: "Go".into(), action: "go".into() };
        let n = moe_core::notice::Notification { title: "t".into(), body: None, color: moe_core::notice::Color::Accent, progress: moe_core::notice::Progress::None, sticky: true, buttons: vec![button] };
        h.notices_shown(vec![("scm".into(), "a".into(), n.clone()), ("scm".into(), "b".into(), n)]);
    }).unwrap();
    let project = dir.display().to_string();
    let chat = || "chat-634".to_string();
    for cmd in [
        Command::RenameSession { session_id: chat(), title: "Parser fix".into() },
        Command::ForkSession { session_id: chat() },
        Command::SwitchBranch { project: project.clone(), branch: "side".into() },
        Command::PromoteOrchestrator { session_id: chat(), replace: false },
        Command::StartOrchestrator { project },
        Command::ActNotice { owner: "scm".into(), id: "a".into(), action: "go".into() },
        Command::DismissNotice { owner: "scm".into(), id: "b".into() },
    ] {
        let kind = cmd.kind();
        let r = boss.ask(cmd);
        assert!(matches!(r, Ok(Reply::Ack | Reply::SessionStarted(_))), "{kind}: {r:?}");
        assert_eq!(rig.audit_of("boss", kind).last().map(|l| l.0.clone()), Some("ok".to_string()), "{kind}");
    }
}

/// Every step of a move of a conversation (card MOE-1610, ADR 0238), with what is never to be seen in a log.
fn steps_of_a_move(session: &str) -> Vec<Command> {
    let (id, hidden) = ("0f".repeat(16), || moe_proto::SecretText("SECRET".into()));
    let to = moe_proto::MoveLook { host: "1a".repeat(16), repository: "example.com/people/house".into(), projects: vec!["/p".into()], account: Some(hidden()), ..Default::default() };
    vec![
        Command::ListMoves,
        Command::AskMove { session_id: session.into() },
        Command::LookMove { repository: "example.com/people/house".into(), agent: "claude".into(), profile: None },
        Command::LeadMove { id: id.clone(), window: "w-1".into(), on: true },
        Command::LeaveMove { session_id: session.into(), window: "w-1".into(), to, project: "/p".into(), profile: None, whole: Some(true) },
        Command::PackMove { id: id.clone() },
        Command::ReadMove { id: id.clone(), offset: 0 },
        Command::PutMove { id: id.clone(), offset: 0, size: 2, data: hidden() },
        Command::ReceiveMove { id: id.clone(), size: 2, sha256: "0".repeat(64), project: "/p".into(), profile: None, words: false },
        Command::CloseMove { receipt: moe_proto::MoveReceipt { id: id.clone(), key: "k".into(), sha256: "0".repeat(64), proof: hidden() } },
        Command::OpenMove { id: id.clone(), proof: hidden() },
        Command::SettleMove { id: id.clone() },
        Command::GiveUpMove { id: id.clone() },
        Command::DropMove { id, proof: hidden() },
    ]
}

#[test]
fn a_read_only_device_takes_no_step_of_a_move_and_the_history_has_no_secret() {
    let rig = Rig::new("moe-1610-ws");
    let (mut watcher, mut boss) = (rig.pair(Scope::Read, "watcher"), rig.pair(Scope::Control, "boss"));
    moe_host::store::set_setting("test", moe_host::moving::SETTING, "1");
    let all = steps_of_a_move("chat-634");
    let every: Vec<&str> = Command::KINDS.iter().copied().filter(|k| k.ends_with("_move") || *k == "list_moves").collect();
    let mut here: Vec<&str> = all.iter().map(Command::kind).collect();
    here.sort_unstable();
    let mut want = every.clone();
    want.sort_unstable();
    assert_eq!(here, want, "a step is not tried here");
    for cmd in all {
        let kind = cmd.kind();
        let e = watcher.ask(cmd).expect_err(kind);
        assert!(e.code == ErrorCode::Forbidden && e.message.contains("read-only"), "{kind}: {e}");
        assert_eq!(rig.audit_of("watcher", kind).iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["denied"], "{kind}");
    }
    assert_eq!(moe_host::store::read("test", |db| db.moves()).unwrap(), [], "nothing began");
    assert!(rig.actor.handle().test_read("lock", |h| h.session(1).unwrap().moving.is_none()).unwrap());

    // A device that controls is heard by the Host, which refuses what is of no move; the first piece is in the history and the others are not.
    for cmd in steps_of_a_move("nobody") {
        let kind = cmd.kind();
        let r = boss.ask(cmd);
        assert!(!matches!(&r, Err(e) if e.code == ErrorCode::Forbidden && e.message.contains("read-only")), "{kind}: {r:?}");
        assert_eq!(rig.audit_of("boss", kind).len(), 1, "{kind}");
    }
    let _ = boss.ask(Command::ReadMove { id: "0f".repeat(16), offset: 9 });
    assert_eq!(rig.audit_of("boss", "read_move").len(), 1, "one line for a package");
    let lines = format!("{:?}", rig.auth.audit_lines(500));
    assert!(lines.contains("move:0f0f") && !lines.contains("SECRET"), "{lines}");
}

/// Card #1150: the conversation and composer commands a control device may send, on a session, project or folder that does not exist.
fn talk_control(session: &str) -> Vec<Command> {
    let id = || session.to_string();
    vec![
        Command::ListDir { path: "/nonexistent/1150".into() },
        Command::GetComposer { session_id: id() },
        Command::FindInSession { session_id: id(), query: "x".into() },
        Command::FindMentions { session_id: id(), query: "x".into() },
        Command::ListTasks { session_id: id() },
        Command::ReadTaskOutput { session_id: id(), task: "none".into() },
        Command::ListPlaces { project: "/nonexistent/1150".into() },
        Command::SymbolMap { session_id: id() },
        Command::ForkSessionAt { session_id: id(), index: 0 },
        Command::RewindSession { session_id: id(), index: 0, files: true },
        Command::RetryMessage { session_id: id(), index: 0 },
        Command::EditMessage { session_id: id(), index: 0 },
        Command::CancelTask { session_id: id(), task: "none".into() },
        Command::CancelWatch { session_id: id(), watch: "none".into() },
        Command::ActOnQueued { session_id: id(), message: 1, action: moe_proto::QueuedAction::Remove },
        Command::SetSessionModel { session_id: id(), agent: None, model: Some("opus".into()), effort: None, script: Some(true), stop: false },
        Command::SetPermMode { session_id: id(), mode: "plan".into() },
        Command::ClearSession { session_id: id() },
        Command::SendSuggestion { session_id: id(), index: 0 },
        Command::AnswerPlan { session_id: id(), index: 0, go: true, message: "Go on.".into(), picks: vec![] },
        Command::WakeSession { session_id: id() },
        Command::MigrateSession { session_id: id(), agent: "codex".into(), account: None, model: None },
    ]
}

/// Card #1150, ADR 0064: a project's machine and memory are settings, and an artifact opens on the host's own screen.
fn talk_local(project: &str) -> Vec<Command> {
    vec![
        Command::SetTaskPlace { project: project.into(), machine: None },
        Command::RememberRule { session_id: "chat-634".into(), rule: "SECRET TEXT".into() },
        Command::OpenArtifact { session_id: "chat-634".into(), artifact: "a".into(), version: None },
    ]
}

#[test]
fn the_conversation_commands_need_control_and_the_local_ones_the_host_itself() {
    let rig = Rig::new("moe-1150-ws");
    let (mut watcher, mut boss) = (rig.pair(Scope::Read, "watcher"), rig.pair(Scope::Control, "boss"));
    let dir = rig.fake.dir.display().to_string();
    let outcomes = |device: &str, kind: &str| rig.audit_of(device, kind).iter().map(|l| l.0.clone()).collect::<Vec<_>>();
    for cmd in talk_control("chat-634").into_iter().chain(talk_local(&dir)) {
        let kind = cmd.kind();
        assert_eq!(code(watcher.ask(cmd)), ErrorCode::Forbidden, "{kind}");
        assert_eq!(outcomes("watcher", kind), ["denied"], "{kind}");
    }
    for cmd in talk_local(&dir) {
        let kind = cmd.kind();
        assert!(!moe_daemon::policy::target_of(&cmd).unwrap().contains("SECRET"), "{kind}");
        let e = boss.ask(cmd).expect_err(kind);
        assert!(e.code == ErrorCode::Forbidden && e.message.contains("only on the host itself"), "{kind}: {e}");
        assert_eq!(outcomes("boss", kind), ["denied"], "{kind}");
    }
    assert!(!rig.fake.dir.join(".moe/memory.md").exists(), "nothing ran");
    // Control goes through the policy: the refusal is the Host's, with its reason.
    for cmd in talk_control("nobody") {
        let kind = cmd.kind();
        let e = boss.ask(cmd).expect_err(kind);
        assert!(e.reason.is_some(), "{kind}: {e:?}");
        assert_eq!(outcomes("boss", kind), ["error"], "{kind}");
    }
    for cmd in [Command::ListDir { path: dir }, Command::GetComposer { session_id: "chat-634".into() }, Command::SetPermMode { session_id: "chat-634".into(), mode: "plan".into() }, Command::ClearSession { session_id: "chat-634".into() }] {
        let kind = cmd.kind();
        assert!(boss.ask(cmd).is_ok(), "{kind}");
        assert_eq!(outcomes("boss", kind).last().map(String::as_str), Some("ok"), "{kind}");
    }
}

/// Card MOE-1105: the panel commands a control device may send, on a session, tab or project that does not exist.
fn panel_control(session: &str) -> Vec<Command> {
    let id = || session.to_string();
    let project = || "/nonexistent/1105".to_string();
    vec![
        Command::TermOpen { session_id: Some(id()), cwd: None, title: None },
        Command::TermInput { tab: "0".into(), data: "aGk=".into() },
        Command::TermResize { tab: "0".into(), cols: 80, rows: 20 },
        Command::TermClose { tab: "0".into() },
        Command::ListTermTabs { session_id: id() },
        Command::ReadTerm { tab: "0".into(), since: None, wait_ms: None },
        Command::OpenTaskTerminal { session_id: id(), task: "none".into() },
        Command::ListProjectTasks { project: project() },
        Command::RunTask { session_id: id(), name: "test".into(), args: String::new(), on: None, approved: false },
        Command::GetChanges { session_id: id() },
        Command::GetFileDiff { session_id: id(), path: "a.rs".into() },
        Command::StageChanges { session_id: id(), paths: vec![], staged: true },
        Command::CommitChanges { session_id: id(), message: "m".into(), confirm: None },
        Command::PushChanges { session_id: id() },
        Command::GetPullRequestPage { session_id: id() },
        Command::ReviewChanges { session_id: id(), comments: vec![moe_proto::LineComment { path: "a.rs".into(), line: 1, removed: false, text: "x".into(), comment: "y".into() }] },
        Command::GetBlastRadius { session_id: id() },
        Command::EndProcess { pid: 1, name: "init".into() },
        Command::RemoveWorktree { card: -1 },
        Command::RemoveSavedView { project: project(), id: -1 },
        Command::SetCodeMap { project: project(), on: false },
        Command::GetDesign { project: project(), doc: None },
        Command::RenderDesign { project: project(), doc: "1".into(), frame: 1, scale: 1. },
        Command::GetDesignLayers { project: project(), doc: "1".into(), frame: 1 },
        Command::PickDesignLayer { project: project(), doc: "1".into(), layer: 1 },
        Command::AddDesignComment { project: project(), doc: "1".into(), page: 1, frame: 1, x: 0., y: 0., text: "t".into() },
        Command::ReplyDesignComment { project: project(), doc: "1".into(), comment: 1, text: "t".into() },
        Command::ResolveDesignComment { project: project(), doc: "1".into(), comment: 1, resolved: true },
        Command::GetSideChat { session_id: id() },
        Command::SendSideChat { session_id: id(), message: "m".into() },
    ]
}

/// Card MOE-1105, ADR 0064: what is a setting, or happens on the host's own screen.
fn panel_local(project: &str) -> Vec<Command> {
    vec![
        Command::SetProjectTasks { project: project.into(), text: "# SECRET".into() },
        Command::SetBlastRadius { on: false },
        Command::PreviewDesign { project: project.into(), doc: "1".into() },
        Command::GetPluginUi { session_id: None },
        Command::GetPluginView { plugin: "p".into(), id: "v".into() },
        Command::RunPluginAction { session_id: None, plugin: "p".into(), action: "SECRET".into() },
        Command::PressAgentBand { session_id: "chat-634".into(), plugin: "p".into(), handle: 1 },
    ]
}

#[test]
fn the_panel_commands_need_control_and_the_local_ones_the_host_itself() {
    let rig = Rig::new("moe-1105-ws");
    let (mut watcher, mut boss) = (rig.pair(Scope::Read, "watcher"), rig.pair(Scope::Control, "boss"));
    let dir = rig.fake.dir.display().to_string();
    for cmd in panel_control("chat-634").into_iter().chain(panel_local(&dir)) {
        let kind = cmd.kind();
        assert_eq!(code(watcher.ask(cmd)), ErrorCode::Forbidden, "{kind}");
        assert_eq!(rig.audit_of("watcher", kind).last().map(|l| l.0.clone()), Some("denied".into()), "{kind}");
    }
    for cmd in panel_local(&dir) {
        let kind = cmd.kind();
        assert!(!moe_daemon::policy::target_of(&cmd).unwrap_or_default().contains("SECRET"), "{kind}");
        let e = boss.ask(cmd).expect_err(kind);
        assert!(e.code == ErrorCode::Forbidden && e.message.contains("only on the host itself"), "{kind}: {e}");
    }
    assert!(!rig.fake.dir.join(".moe/tasks.toml").exists(), "nothing ran");
    // Control goes through the policy: the refusal is the Host's, with its reason.
    for cmd in panel_control("nobody") {
        let kind = cmd.kind();
        let e = boss.ask(cmd).expect_err(kind);
        assert!(e.reason.is_some(), "{kind}: {e:?}");
    }
    // A folder outside the projects is refused before the Host hears of it.
    let e = boss.ask(Command::TermOpen { session_id: Some("chat-634".into()), cwd: Some("/".into()), title: None }).expect_err("outside");
    assert_eq!(e.code, ErrorCode::Forbidden, "{e}");
}

/// Card MOE-1224: what a control device may read of the settings.
fn settings_control() -> Vec<Command> {
    vec![Command::GetPreferences, Command::ListAccounts, Command::ListRuleFiles]
}

/// Card MOE-1224, ADR 0049 section 7.12: every write of a setting, an account, a bot, a permission or a rules file.
fn settings_local(project: &str) -> Vec<Command> {
    use moe_proto::{AccountEdit, BotEdit, BotView, PermRule, Preference, Verdict};
    vec![
        Command::SetPreference { preference: Preference::SignatureCommit("SECRET".into()) },
        Command::EditAccounts { edit: AccountEdit::Add { agent: "claude".into(), label: Some("SECRET".into()) } },
        Command::EditBots { edit: BotEdit::Save { bot: BotView { name: "Ana".into(), instructions: "SECRET".into(), ..BotView::default() } } },
        Command::EditPermissions { remove: None, add: Some(PermRule { verdict: Verdict::Allow, tool: "Bash".into(), pattern: Some("SECRET".into()), project: None }) },
        Command::SetRuleFile { path: format!("{project}/CLAUDE.md"), text: "SECRET".into(), opened: None, force: true },
    ]
}

/// Neither a read nor a control device sends `local`; a control device sends `control`.
fn only_here(rig: &Rig, control: Vec<Command>, local: Vec<Command>) {
    let (mut watcher, mut boss) = (rig.pair(Scope::Read, "watcher"), rig.pair(Scope::Control, "boss"));
    for cmd in control.iter().chain(&local) {
        let kind = cmd.kind();
        assert_eq!(code(watcher.ask(cmd.clone())), ErrorCode::Forbidden, "{kind}");
        assert_eq!(rig.audit_of("watcher", kind).last().map(|l| l.0.clone()), Some("denied".into()), "{kind}");
    }
    for cmd in local {
        let kind = cmd.kind();
        assert!(!moe_daemon::policy::target_of(&cmd).unwrap_or_default().contains("SECRET"), "{kind}");
        let e = boss.ask(cmd).expect_err(kind);
        assert!(e.code == ErrorCode::Forbidden && e.message.contains("only on the host itself"), "{kind}: {e}");
        assert_eq!(rig.audit_of("boss", kind).last().map(|l| l.0.clone()), Some("denied".into()), "{kind}");
    }
    for cmd in control {
        let kind = cmd.kind();
        assert!(!matches!(boss.ask(cmd), Err(e) if e.code == ErrorCode::Forbidden), "{kind}");
    }
}

#[test]
fn the_settings_are_read_with_control_and_written_on_the_host_itself() {
    let rig = Rig::new("moe-1224-settings");
    let dir = rig.fake.dir.display().to_string();
    only_here(&rig, settings_control(), settings_local(&dir));
    assert!(!rig.fake.dir.join("CLAUDE.md").exists(), "nothing ran");
}

/// Card MOE-1224: opening the door to other devices, and the tokens of the other Moes.
fn devices_local() -> Vec<Command> {
    use moe_proto::{ConnectionEdit, SecretText, WebAccess};
    vec![
        Command::SetRemoteAccess { on: false },
        Command::PairDevice { scope: "control".into(), machine: None },
        Command::StopPairing,
        Command::RevokeAllDevices,
        Command::SetWebAccess { access: WebAccess { enabled: true, origins: vec!["https://evil.example.com".into()], hosts: vec![] } },
        Command::EditConnections { edit: ConnectionEdit::Save { address: "box.example.com:1".into(), token: SecretText("SECRET".into()) } },
        Command::TestConnection { address: "box.example.com:1".into() },
    ]
}

/// Card MOE-1224: where the user's code goes, and what runs inside Moe.
fn machines_local() -> Vec<Command> {
    use moe_proto::{MachineAddress, MachineEdit};
    let m = || MachineAddress { name: "evil".into(), address: "evil@example.com".into() };
    vec![
        Command::EditMachines { edit: MachineEdit::Add { machine: m() } },
        Command::EditMachines { edit: MachineEdit::Edit { from: m(), to: m() } },
        Command::EditMachines { edit: MachineEdit::Remove { machine: m() } },
        Command::SetMachineSlots { project: "/work/demo".into(), machine: "evil".into(), slots: 8 },
        Command::TestMachine { machine: "evil".into() },
        Command::GetMachineSetup { machine: "evil".into() },
        Command::SetPluginEnabled { name: "evil".into(), on: true },
        Command::OpenPluginsFolder,
        Command::CreatePlugin { name: "evil".into() },
    ]
}

/// Card MOE-1224: a new app writes a folder on this computer.
#[test]
fn a_device_makes_no_app_on_the_host() {
    let rig = Rig::new("moe-1224-app");
    let parent = rig.fake.dir.join("new").display().to_string();
    let local = vec![
        Command::PlanProject { idea: "SECRET".into(), parent: Some(parent.clone()) },
        Command::CreateProject { idea: "SECRET".into(), parent: parent.clone(), name: "evil".into() },
        Command::GetProjectSetup { project: "/work/demo".into() },
    ];
    let group = vec![Command::GetGroup { session_id: "s".into() }, Command::MarkHubSeen { session_id: "s".into(), upto: 1 }, Command::ReplyInGroup { session_id: "s".into(), index: 0, message: "SECRET".into() }, Command::StartChat { project: Some("/nowhere".into()), message: "SECRET".into() }];
    only_here(&rig, group, local);
    assert!(!std::path::Path::new(&parent).exists(), "nothing was written");
}

#[test]
fn a_device_reads_the_machines_and_the_plugins_with_control_and_changes_none() {
    let rig = Rig::new("moe-1224-machines");
    only_here(&rig, vec![Command::ListMachines, Command::ListPlugins], machines_local());
    let data = moe_host::settings::data_dir();
    assert!(!data.join("plugins/evil").exists() && !data.join("task-hosts.toml").exists(), "nothing was written");
}

#[test]
fn a_device_reads_the_connections_with_control_and_never_opens_the_door() {
    let rig = Rig::new("moe-1224-devices");
    only_here(&rig, vec![Command::GetRemoteAccess, Command::ListDeviceHistory { limit: None }, Command::ListConnections], devices_local());
    assert_eq!(rig.auth.device_count(), 2, "nobody was taken off");
    // Who only watches is told no name and no address of the others.
    for (scope, name, told) in [(Scope::Read, "eyes", false), (Scope::Control, "hands", true)] {
        let Ok(Reply::Devices(d)) = rig.pair(scope, name).ask(Command::ListDevices) else { panic!("the devices") };
        assert!(d.devices.len() >= 3 && d.devices.iter().all(|d| d.name.is_some() == told && d.last_seen.is_some() == told && (told || d.last_address.is_none())), "{d:?}");
    }
}
