//! Card #634 (ADR 0012, ADR 0064): the daemon's hub serves the session and board writes through the Host's own functions. A client of the hub
//! sends each command and gets the answer the desktop gets: success, `not_found`, and the refusals the shared functions make. The scope of the
//! device (read-only gets `forbidden`) is the daemon's policy and is tested in `moe-daemon/tests/writes_634.rs`.
//! The agent is a shell script that speaks ACP over stdio and holds a turn open until the test creates `release`, so a steer lands in a
//! RUNNING turn. The store is the in-memory one (`test_db.rs`); a test waits on the mailbox and on files with a ceiling, never on a bare sleep.
// The fake agent is a /bin/sh script: unix only.
#![cfg(unix)]

use std::time::{Duration, Instant};

use moe_acp::{AgentKind, Client};
use moe_core::{Item, Level};
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::hub::{Client as _, Hub};
use moe_host::hub_serve::Shell;
use moe_host::session::Session;
use moe_proto::{Command, ErrorCode, Event, Lane, ProtoError, Reply, RequestId};

const CEILING: Duration = Duration::from_secs(30);

struct Fake {
    dir: moe_tmp::TempPath,
    client: std::sync::Arc<Client>,
    acp: String,
    _events: futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>,
}

impl Fake {
    /// An agent that logs every line it gets to `lines.txt`, answers anything but a prompt at once, and ends a prompt's turn once `release` exists.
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

    fn release(&self) {
        std::fs::write(self.dir.join("release"), "").unwrap();
    }

    fn session(&self, id: u64, key: &str) -> Session {
        let mut s = Session::new(id, AgentKind::Claude, self.dir.to_path_buf(), Level::Off);
        s.key = key.into();
        s.role = "chat".into();
        s.client = Some(self.client.clone());
        s.acp_id = Some(self.acp.clone());
        s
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
    client: moe_host::hub::InProcess,
    fake: Fake,
}

fn rig(name: &str) -> Rig {
    let fake = Fake::start(name);
    let mut host = Host::new();
    host.sessions.push(fake.session(1, "chat-634"));
    let actor = HostActor::start(host);
    let hub = Hub::default();
    let shell: std::sync::Arc<Shell> = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let handle = actor.handle();
    {
        let (hub, shell) = (hub.clone(), shell.clone());
        handle.set_hook(move |host| host.serve_hub_headless(&hub, &shell));
    }
    let waker = handle.clone();
    hub.set_waker(move || waker.wake());
    let client = hub.connect_in_process();
    Rig { actor, client, fake }
}

impl Rig {
    fn h(&self) -> HostHandle {
        self.actor.handle()
    }

    /// Sends `cmd` and waits (with a ceiling) for its answer.
    fn ask(&mut self, cmd: Command) -> Result<Reply, ProtoError> {
        let id = self.client.send(cmd);
        let end = Instant::now() + CEILING;
        let mut seen = Vec::new();
        loop {
            self.h().test_read("barrier", |_| ()).expect("the actor answers");
            seen.extend(self.client.poll());
            if let Some(a) = seen.iter().find_map(|e| answer(&e.event, id)) {
                return a;
            }
            assert!(Instant::now() < end, "no answer for {id}: {seen:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn until(&self, what: &str, mut check: impl FnMut() -> bool) {
        let end = Instant::now() + CEILING;
        while !check() {
            assert!(Instant::now() < end, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn running(&self) -> bool {
        self.h().test_read("running", |host| host.session(1).is_some_and(|s| s.running)).unwrap()
    }

    fn start_turn(&mut self) {
        let Ok(Reply::Delivered(d)) = self.ask(Command::Send { session_id: "chat-634".into(), message: "first".into(), priority: None, images: vec![], files: vec![], uploads: vec![] }) else { panic!("the first send") };
        assert_eq!(d.delivery, "sent");
        self.until("the turn to run", || self.running());
        self.until("the agent to get the prompt", || self.fake.lines().contains("first"));
    }
}

fn answer(e: &Event, id: RequestId) -> Option<Result<Reply, ProtoError>> {
    match e {
        Event::Reply { id: i, reply } if *i == id => Some(Ok(reply.clone())),
        Event::Error { id: Some(i), error } if *i == id => Some(Err(error.clone())),
        _ => None,
    }
}

fn code(r: Result<Reply, ProtoError>) -> ErrorCode {
    r.expect_err("a refusal").code
}

fn add_card(title: &str, lane: &str) -> i64 {
    moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: "/tmp/p634".into(), title: title.into(), lane: Some(lane.into()), ..Default::default() })).expect("card added")
}

fn cache(r: &Rig, id: i64) {
    let card = moe_host::store::with("test: card", move |db| db.card(id)).unwrap();
    r.h().test_call("cache", move |host| host.put_card_in_cache(&card)).unwrap();
}

fn lane_in_db(id: i64) -> String {
    moe_host::store::flush();
    moe_host::store::with("test: lane", move |db| db.card(id)).unwrap().lane
}

#[test]
fn a_steer_into_a_running_turn_reaches_the_agent_the_way_the_desktop_does() {
    let mut r = rig("moe-634-steer");
    r.start_turn();
    let Ok(Reply::Delivered(d)) = r.ask(Command::Steer { session_id: "chat-634".into(), message: "steering words".into() }) else { panic!("the steer") };
    assert_eq!(d.delivery, "steered", "{d:?}");
    r.until("the agent to get the steer", || r.fake.lines().contains("steering words"));
    assert!(r.fake.lines().contains("_moe/steer"), "the steer travels as _moe/steer (ADR 0012): {}", r.fake.lines());
    // Send with priority next is the same steer; later waits for the turn's end.
    let Ok(Reply::Delivered(d)) = r.ask(Command::Send { session_id: "chat-634".into(), message: "next words".into(), priority: Some(moe_proto::Delivery::Next), images: vec![], files: vec![], uploads: vec![] }) else { panic!("send next") };
    assert_eq!(d.delivery, "steered");
    let Ok(Reply::Delivered(d)) = r.ask(Command::Send { session_id: "chat-634".into(), message: "later words".into(), priority: Some(moe_proto::Delivery::Later), images: vec![], files: vec![], uploads: vec![] }) else { panic!("send later") };
    assert_eq!(d.delivery, "queued");
    // Refusals are typed.
    assert_eq!(code(r.ask(Command::Steer { session_id: "nobody".into(), message: "x".into() })), ErrorCode::NotFound);
    r.fake.release();
}

#[test]
fn cancel_and_stop_act_on_the_running_turn_and_name_a_session_that_does_not_exist() {
    let mut r = rig("moe-634-cancel");
    r.start_turn();
    let Ok(Reply::Message(m)) = r.ask(Command::Cancel { session_id: "chat-634".into() }) else { panic!("cancel") };
    assert!(m.message.starts_with("cancelled"), "{m:?}");
    assert_eq!(code(r.ask(Command::Cancel { session_id: "nobody".into() })), ErrorCode::NotFound);
    assert_eq!(code(r.ask(Command::Stop { session_id: "nobody".into(), end: None, reason: None, lane: None })), ErrorCode::NotFound);
    // A lane without `end` is refused before anything stops.
    assert_eq!(code(r.ask(Command::Stop { session_id: "chat-634".into(), end: None, reason: None, lane: Some(Lane::NeedsYou) })), ErrorCode::BadRequest);
    let Ok(Reply::Message(m)) = r.ask(Command::Stop { session_id: "chat-634".into(), end: Some(true), reason: Some("done here".into()), lane: None }) else { panic!("stop") };
    assert!(m.message.starts_with("ended"), "{m:?}");
    assert!(r.h().test_read("archived", |h| h.session(1).is_some_and(|s| s.archived)).unwrap(), "an ended session is archived");
    r.fake.release();
}

#[test]
fn archive_toggles_the_session_and_upload_blob_stores_an_image() {
    let mut r = rig("moe-634-archive");
    let Ok(Reply::Archived(a)) = r.ask(Command::Archive { session_id: "chat-634".into(), session_ids: vec![] }) else { panic!("archive") };
    assert!(a.archived);
    let Ok(Reply::Archived(a)) = r.ask(Command::Archive { session_id: "chat-634".into(), session_ids: vec![] }) else { panic!("unarchive") };
    assert!(!a.archived);
    assert_eq!(code(r.ask(Command::Archive { session_id: "nobody".into(), session_ids: vec![] })), ErrorCode::NotFound);
    let Ok(Reply::BlobStored(b)) = r.ask(Command::UploadBlob { mime: "image/png".into(), data: "aGk=".into() }) else { panic!("upload") };
    assert_eq!(b.sha256.len(), 64);
    assert_eq!(code(r.ask(Command::UploadBlob { mime: "image/png".into(), data: "!!not base64!!".into() })), ErrorCode::BadRequest);
    // The stored image is what a Send names.
    let sent = r.ask(Command::Send { session_id: "chat-634".into(), message: "see".into(), priority: None, images: vec![moe_proto::ImageRef { mime: "image/png".into(), sha256: b.sha256 }], files: vec![], uploads: vec![] });
    assert!(matches!(sent, Ok(Reply::Delivered(_))), "{sent:?}");
    r.fake.release();
}

#[test]
fn a_permission_is_answered_once_and_an_unknown_one_is_not_found() {
    let mut r = rig("moe-634-perm");
    let p = serde_json::from_value(serde_json::json!({
        "rpc_id": 7, "title": "Run", "command": "ls", "answer": null, "tool": "Bash", "target": "ls",
        "options": [{"id": "yes", "name": "Allow", "kind": "allow_once"}]
    }))
    .unwrap();
    r.h().test_call("permission", move |host| host.session_mut(1).unwrap().t.items.push(Item::Permission(p))).unwrap();
    let ans = |index, option: &str| Command::AnswerPermission { session_id: "chat-634".into(), index, option_id: Some(option.into()), answers: None, remember: None };
    assert_eq!(code(r.ask(ans(0, "no-such-option"))), ErrorCode::BadRequest);
    assert!(matches!(r.ask(ans(0, "yes")), Ok(Reply::Answered(a)) if a.answered));
    assert_eq!(code(r.ask(ans(0, "yes"))), ErrorCode::Conflict, "answered already");
    assert_eq!(code(r.ask(ans(5, "yes"))), ErrorCode::NotFound);
    assert_eq!(code(r.ask(Command::AnswerPermission { session_id: "nobody".into(), index: 0, option_id: Some("yes".into()), answers: None, remember: None })), ErrorCode::NotFound);
    r.fake.release();
}

#[test]
fn a_card_moves_with_or_without_dependencies_and_an_unknown_card_is_not_found() {
    let mut r = rig("moe-634-move");
    let (a, b) = (add_card("a", "inbox"), add_card("b", "inbox"));
    cache(&r, a);
    cache(&r, b);
    let mv = |card, lane, depends_on| Command::MoveCard { card, lane, note: Some("why".into()), depends_on, project: None };
    let Ok(Reply::Moved(m)) = r.ask(mv(a, Lane::NeedsYou, None)) else { panic!("move") };
    assert_eq!((m.card, m.lane), (a, Lane::NeedsYou));
    assert_eq!(lane_in_db(a), "needs_you");
    // With dependencies it is the fenced write the MCP uses, with the role `user`.
    let Ok(Reply::Moved(m)) = r.ask(mv(b, Lane::NeedsYou, Some(vec![a]))) else { panic!("move with deps") };
    assert_eq!(m.lane, Lane::NeedsYou);
    assert_eq!(moe_host::store::with("test: deps", move |db| db.card_deps(b)).unwrap(), vec![a]);
    // A cycle is refused and the card stays where it is.
    assert_eq!(code(r.ask(mv(a, Lane::Inbox, Some(vec![b])))), ErrorCode::BadRequest);
    assert_eq!(code(r.ask(mv(9_999_999, Lane::NeedsYou, None))), ErrorCode::NotFound);
    assert_eq!(code(r.ask(mv(9_999_999, Lane::NeedsYou, Some(vec![a])))), ErrorCode::NotFound);
}

#[test]
fn a_decision_is_logged_on_a_card_that_exists_and_never_writes_the_orchestrators_read_record() {
    let mut r = rig("moe-634-decide");
    let a = add_card("a", "inbox");
    cache(&r, a);
    let Ok(Reply::CardNote(n)) = r.ask(Command::DecideCard { card: a, text: "go left".into(), project: None }) else { panic!("decide") };
    assert_eq!((n.card, n.message.as_str()), (a, format!("decision logged on card {a_code}", a_code = moe_host::store::code_of(a)).as_str()));
    moe_host::store::flush();
    assert!(moe_host::store::with("test: events", move |db| db.events(a)).unwrap().iter().any(|e| (e.kind.as_str(), e.text.as_str(), e.who.as_str()) == ("decision", "go left", "person")));
    assert_eq!(code(r.ask(Command::DecideCard { card: 9_999_999, text: "x".into(), project: None })), ErrorCode::NotFound);
    let read = moe_core::consequences::read_record(&moe_host::store::code_of(a), "ok");
    assert_eq!(code(r.ask(Command::DecideCard { card: a, text: read, project: None })), ErrorCode::Forbidden, "ADR 0085: only the orchestrator records that it read the diff");
}

#[test]
fn consequences_are_acknowledged_on_a_card_with_a_report_and_refused_without_one() {
    let mut r = rig("moe-634-ack");
    let (with, without) = (add_card("with report", "inbox"), add_card("no report", "inbox"));
    let card = moe_host::store::with("test: card", move |db| db.card(with)).unwrap();
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    moe_host::store::with("test: report", move |db| db.set_consequences(with, "spec", &rev, &json)).expect("report stored");
    cache(&r, with);
    cache(&r, without);
    let Ok(Reply::CardNote(n)) = r.ask(Command::AcknowledgeConsequences { card: with, project: None }) else { panic!("acknowledge") };
    assert_eq!(n.card, with);
    assert_eq!(code(r.ask(Command::AcknowledgeConsequences { card: without, project: None })), ErrorCode::NotFound, "no report yet");
    assert_eq!(code(r.ask(Command::AcknowledgeConsequences { card: 9_999_999, project: None })), ErrorCode::NotFound);
}

/// A card the gate holds: its report is high and nobody accepted it.
fn held_card(r: &Rig, title: &str) -> i64 {
    let id = add_card(title, "needs_you");
    let card = moe_host::store::with("test: card", move |db| db.card(id)).unwrap();
    let mut high = moe_core::consequences::Report::default();
    high.axes[0].score = moe_core::consequences::GATE_AT;
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&high).unwrap());
    moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).expect("report stored");
    cache(r, id);
    id
}

/// The plan as its orchestrator writes it, in the folder the session works in.
fn write_plan(r: &Rig, words: &str) -> &'static str {
    let folder = r.fake.dir.join("docs/plans");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("2027-01-01-pedidos.md"), format!("# Pedidos\n\n{words}")).unwrap();
    "docs/plans/2027-01-01-pedidos.md"
}

fn publish(r: &Rig, args: serde_json::Value) -> Result<String, String> {
    r.h().test_call("publish", move |host| host.publish_artifact(Some(1), &args)).unwrap()
}

fn answer_at(r: &Rig, index: usize) -> Option<moe_core::artifact::PlanAnswer> {
    r.h().test_read("plan", move |host| match &host.sessions[0].t.items[index] {
        Item::Artifact { plan: Some(p), .. } => p.answer.clone(),
        other => panic!("{other:?}"),
    }).unwrap()
}

/// MOE-1575: the person's yes accepts the cards of the plan and reaches the agent; the one of an older version does neither.
#[test]
fn a_plan_is_answered_once_and_its_yes_accepts_the_cards() {
    let mut r = rig("moe-1575-plan");
    let card = held_card(&r, "moves the orders");
    let path = write_plan(&r, "v1");
    let told = publish(&r, serde_json::json!({"plan": true, "path": path, "cards": [card]})).unwrap();
    assert!(told.contains("Pedidos v1") && told.contains("end your turn now"), "{told}");
    assert!(publish(&r, serde_json::json!({"id": "a1", "content": "v2"})).unwrap_err().contains("docs/plans"), "a plan is always its file");
    write_plan(&r, "v2");
    publish(&r, serde_json::json!({"id": "a1", "path": path})).unwrap();
    let answer = |index, go| Command::AnswerPlan { session_id: "chat-634".into(), index, go, message: "Pode começar.".into(), picks: if go { vec!["O novo".into()] } else { vec![] } };
    assert_eq!(code(r.ask(answer(0, true))), ErrorCode::Conflict, "a newer version took its place");
    assert_eq!(lane_in_db(card), "needs_you");
    assert!(matches!(r.ask(answer(1, false)), Ok(Reply::Ack)), "not now");
    assert_eq!(lane_in_db(card), "needs_you");
    assert!(matches!(r.ask(answer(1, true)), Ok(Reply::Ack)), "and then yes");
    moe_host::store::flush();
    assert_eq!(lane_in_db(card), "inbox", "it waits for the person no more");
    let c = moe_host::store::with("test: card", move |db| db.card(card)).unwrap();
    assert!(moe_host::orchestra::consequences::ack_stored(&c));
    assert!(c.note.is_some_and(|n| n.contains("Pedidos")), "how it was accepted is on the card");
    assert_eq!(answer_at(&r, 1).map(|a| (a.go, a.said, a.picks)), Some((true, None, vec!["O novo".to_string()])));
    assert_eq!(code(r.ask(answer(1, false))), ErrorCode::Conflict, "a yes is final");
}

/// MOE-1588: the plan is the issue in draft. The yes to it is the yes to its parts, what was read is what runs, and the last part closes it.
#[test]
fn the_yes_to_a_draft_frees_its_parts_and_a_text_that_changed_is_read_again() {
    let mut r = rig("moe-1588-draft");
    let (whole, a, b) = (add_card("Loja nova", "inbox"), add_card("a", "inbox"), add_card("b", "inbox"));
    for (id, of) in [(whole, None), (a, Some(whole)), (b, Some(whole))] {
        let card = moe_host::store::with("test: draft", move |db| db.draft_card(id, of)).unwrap();
        let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
        moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).unwrap();
    }
    let write = |text: &'static str| {
        let card = moe_host::store::with("test: write", move |db| db.rewrite_draft(whole, None, text)).unwrap();
        let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
        moe_host::store::with("test: report", move |db| db.set_consequences(whole, "spec", &rev, &json)).unwrap();
    };
    write("Duas partes.");
    let told = publish(&r, serde_json::json!({"plan": true, "card": whole})).unwrap();
    assert!(told.contains("Loja nova v1") && told.contains("end your turn now"), "{told}");
    let answer = |index, go| Command::AnswerPlan { session_id: "chat-634".into(), index, go, message: "Pode começar.".into(), picks: vec!["Azul".into()] };
    // It was written again and not shown yet: a yes to the text before is a yes to nothing.
    write("Duas partes, e a cor.");
    assert_eq!(code(r.ask(answer(0, true))), ErrorCode::Conflict);
    publish(&r, serde_json::json!({"id": "a1", "plan": true, "card": whole})).unwrap();
    let is = |id: i64| moe_host::store::with("test: card", move |db| db.card(id)).unwrap();
    assert!(matches!(r.ask(answer(1, false)), Ok(Reply::Ack)));
    assert!(is(whole).draft && is(a).draft && is(whole).answer.is_some_and(|a| a.contains("\"go\":false")));
    assert!(matches!(r.ask(answer(1, true)), Ok(Reply::Ack)));
    assert_eq!([whole, a, b].map(|id| is(id).draft), [false; 3]);
    let kept: moe_core::artifact::PlanAnswer = serde_json::from_str(&is(whole).answer.unwrap()).unwrap();
    assert_eq!((kept.go, kept.picks), (true, vec!["Azul".to_string()]));
    for (part, whole_is) in [(a, "inbox"), (b, "done")] {
        assert!(r.ask(Command::MoveCard { card: part, lane: Lane::Done, note: None, depends_on: None, project: None }).is_ok());
        moe_host::store::flush();
        assert_eq!(lane_in_db(whole), whole_is);
    }
    // What was approved and is over is not written again.
    assert!(publish(&r, serde_json::json!({"plan": true, "card": whole})).unwrap_err().contains("is no draft"));
}

/// A draft of the project the rig's conversation works in, with one part, both with their reports.
fn draft_here(r: &Rig, text: &'static str) -> (i64, i64) {
    let project = moe_host::orchestra::project_key(&r.fake.dir);
    let add = |title: &'static str, of: Option<i64>| {
        let project = project.clone();
        let id = moe_host::store::with("test: add", move |db| db.add_card(&moe_db::NewCard { project, title: title.into(), spec: text.into(), ..Default::default() })).unwrap();
        let card = moe_host::store::with("test: draft", move |db| db.draft_card(id, of)).unwrap();
        let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
        moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).unwrap();
        cache(r, id);
        id
    };
    let whole = add("Loja nova", None);
    (whole, add("Vitrine", Some(whole)))
}

fn card_in_db(id: i64) -> moe_db::Card {
    moe_host::store::flush();
    moe_host::store::with("test: card", move |db| db.card(id)).unwrap()
}

fn on_page(card: i64, read: &str, go: Option<bool>, message: &str) -> Command {
    let picks = if go == Some(true) { vec!["Azul".into()] } else { vec![] };
    Command::AnswerDraft { card, project: None, read: read.into(), go, message: message.into(), picks }
}

/// A second conversation of the project, in the rig's folder.
fn another(r: &Rig, id: u64, key: &'static str, role: &'static str) {
    let mut s = r.fake.session(id, key);
    s.role = role.into();
    r.h().test_call("another", move |host| host.sessions.push(s)).unwrap();
}

fn answered(r: &Rig, sid: u64) -> Vec<Option<bool>> {
    r.h()
        .test_read("plans", move |host| {
            let items = host.session(sid).map(|s| s.t.items.iter()).into_iter().flatten();
            items.filter_map(|i| match i { Item::Artifact { plan: Some(p), .. } => Some(p.answer.as_ref().map(|a| a.go)), _ => None }).collect()
        })
        .unwrap()
}

/// MOE-1589: the issue is answered on its own page, and the conversations that show it are answered with it.
#[test]
fn an_answer_on_the_page_of_the_issue_is_the_answer_of_its_plan_in_the_conversation() {
    let mut r = rig("moe-1589-page");
    let (whole, part) = draft_here(&r, "Uma parte.");
    publish(&r, serde_json::json!({"plan": true, "card": whole})).unwrap();
    another(&r, 2, "chat-other", "chat");
    r.h().test_call("publish", move |host| host.publish_artifact(Some(2), &serde_json::json!({"plan": true, "card": whole}))).unwrap().unwrap();

    assert_eq!(code(r.ask(on_page(whole, "Outro texto.", Some(true), "Pode começar."))), ErrorCode::Conflict, "they read another text");
    assert!(card_in_db(whole).draft && answered(&r, 1) == [None] && !r.fake.lines().contains("Pode começar."));

    assert!(matches!(r.ask(on_page(whole, "Uma parte.", Some(false), "Agora não.")), Ok(Reply::Ack)));
    assert!(card_in_db(whole).draft);
    assert_eq!([answered(&r, 1), answered(&r, 2)], [[Some(false)], [Some(false)]]);

    assert!(matches!(r.ask(on_page(whole, "Uma parte.", Some(true), "Pode começar.")), Ok(Reply::Ack)));
    assert!(!card_in_db(whole).draft && !card_in_db(part).draft);
    assert_eq!([answered(&r, 1), answered(&r, 2)], [[Some(true)], [Some(true)]]);
    r.until("the agent of the conversation to read it", || r.fake.lines().contains("Pode começar."));
    assert_eq!(code(r.ask(on_page(whole, "Uma parte.", Some(true), "Pode começar."))), ErrorCode::Conflict, "a yes is final");
    let again = Command::AnswerPlan { session_id: "chat-634".into(), index: 0, go: true, message: "x".into(), picks: vec![] };
    assert_eq!(code(r.ask(again)), ErrorCode::Conflict);
    r.fake.release();
}

/// MOE-1589: the other way, and a conversation that has the same plan open is not left waiting.
#[test]
fn an_answer_in_a_conversation_is_the_answer_of_the_issue_and_of_the_other_conversations() {
    let mut r = rig("moe-1589-talk");
    let (whole, part) = draft_here(&r, "Uma parte.");
    another(&r, 2, "chat-other", "chat");
    for sid in [1, 2] {
        r.h().test_call("publish", move |host| host.publish_artifact(Some(sid), &serde_json::json!({"plan": true, "card": whole}))).unwrap().unwrap();
    }
    assert!(matches!(r.ask(Command::AnswerPlan { session_id: "chat-other".into(), index: 0, go: true, message: "Pode começar.".into(), picks: vec![] }), Ok(Reply::Ack)));
    assert!(!card_in_db(whole).draft && !card_in_db(part).draft);
    assert!(card_in_db(whole).answer.is_some_and(|a| a.contains("\"go\":true")));
    assert_eq!([answered(&r, 1), answered(&r, 2)], [[Some(true)], [Some(true)]]);
    r.fake.release();
}

/// MOE-1589: with no conversation that shows it, the orchestrator of the project is told. Asking for a change answers nothing.
#[test]
fn an_issue_no_conversation_shows_is_answered_to_the_orchestrator() {
    let mut r = rig("moe-1589-alone");
    let (whole, part) = draft_here(&r, "Uma parte.");
    let coordinator = r.fake.dir.to_path_buf();
    another(&r, 2, "the-orchestrator", "coordinator");
    assert_eq!(r.h().test_read("who", move |host| host.coordinator(&coordinator)).unwrap(), Some(2));

    assert!(matches!(r.ask(on_page(whole, "", None, "Sobre a issue: troque a cor.")), Ok(Reply::Ack)));
    r.until("the orchestrator to read it", || r.fake.lines().contains("troque a cor"));
    let is = card_in_db(whole);
    assert!(is.draft && is.answer.is_none());
    r.fake.release();

    assert!(matches!(r.ask(on_page(whole, "Uma parte.", Some(true), "Pode começar.")), Ok(Reply::Ack)));
    assert!(!card_in_db(whole).draft && !card_in_db(part).draft);
    let kept: moe_core::artifact::PlanAnswer = serde_json::from_str(&card_in_db(whole).answer.unwrap()).unwrap();
    assert_eq!((kept.go, kept.picks), (true, vec!["Azul".to_string()]));
    r.until("the orchestrator to read the yes", || r.fake.lines().contains("Pode começar."));
}

/// MOE-1611: the person takes a step out of a draft. The yes is to what is left, and nothing of an approved one changes.
#[test]
fn a_step_taken_out_of_a_draft_is_not_approved_with_it() {
    let mut r = rig("moe-1611-steps");
    let (whole, part) = draft_here(&r, "Uma parte.");
    assert!(matches!(r.ask(Command::EditParts { card: whole, parts: vec![] }), Ok(Reply::Ack)));
    let out = card_in_db(part);
    let kept: moe_core::artifact::PlanAnswer = serde_json::from_str(&out.answer.unwrap()).unwrap();
    assert_eq!((out.draft, out.part_of, kept.go), (true, None, false), "a draft of its own, for later");
    let seen = r.h().test_read("cache", move |host| host.cached_card(part).map(|c| c.part_of)).unwrap();
    assert_eq!(seen, Some(None), "the board says it at once");

    // It comes back, and goes out again: what Undo does.
    assert!(matches!(r.ask(Command::EditParts { card: whole, parts: vec![part] }), Ok(Reply::Ack)));
    assert_eq!((card_in_db(part).part_of, card_in_db(part).answer), (Some(whole), None));
    r.ask(Command::EditParts { card: whole, parts: vec![] }).unwrap();

    another(&r, 2, "the-orchestrator", "coordinator");
    assert!(matches!(r.ask(on_page(whole, "Uma parte.", Some(true), "Pode começar.")), Ok(Reply::Ack)));
    assert!(!card_in_db(whole).draft && card_in_db(part).draft);
    assert!(r.ask(Command::EditParts { card: whole, parts: vec![part] }).is_err(), "approved as it is");
    r.fake.release();
}

/// An agent says what the person answered only when the person wrote something, and those words stay with the answer.
#[test]
fn an_agent_cannot_answer_its_own_plan() {
    let r = rig("moe-1575-words");
    let card = held_card(&r, "moves the orders");
    assert!(publish(&r, serde_json::json!({"approved": true})).is_err(), "there is no plan");
    for path in [None, Some("../plan.md"), Some("docs/plans/nobody.md"), Some("agent.sh")] {
        let e = publish(&r, serde_json::json!({"plan": true, "path": path})).unwrap_err();
        assert!(e.contains("a plan is an issue in draft"), "{path:?}: {e}");
    }
    let path = write_plan(&r, "v1");
    publish(&r, serde_json::json!({"plan": true, "path": path, "cards": [card]})).unwrap();
    let refused = publish(&r, serde_json::json!({"approved": true})).unwrap_err();
    assert!(refused.contains("only they can answer it"), "{refused}");
    assert!(answer_at(&r, 0).is_none());
    r.h().test_call("say", |host| host.sessions[0].t.push_user("pois pode ir".into(), vec![])).unwrap();
    publish(&r, serde_json::json!({"approved": true})).unwrap();
    assert_eq!(answer_at(&r, 0).and_then(|a| a.said).as_deref(), Some("pois pode ir"));
    moe_host::store::flush();
    assert_eq!(lane_in_db(card), "inbox");
}

#[test]
fn a_council_decision_is_overturned_once_and_sends_its_card_back_to_needs_you() {
    let mut r = rig("moe-634-overturn");
    let a = add_card("held", "building");
    cache(&r, a);
    let d = moe_host::store::with("test: decision", move |db| db.add_council_decision(a, "/tmp/p634", "which way?", "A", "record")).unwrap();
    let Ok(Reply::Overturned(o)) = r.ask(Command::CouncilOverturn { decision: d }) else { panic!("overturn") };
    assert_eq!((o.decision, o.overturned), (d, true));
    assert_eq!(lane_in_db(a), "needs_you");
    assert_eq!(code(r.ask(Command::CouncilOverturn { decision: d })), ErrorCode::Conflict);
    assert_eq!(code(r.ask(Command::CouncilOverturn { decision: 9_999_999 })), ErrorCode::NotFound);
}
