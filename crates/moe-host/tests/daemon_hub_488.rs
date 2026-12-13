//! Card #488 (ADR 0063): the daemon serves the hub with no shell. A client of the hub (the same one a WebSocket connection is) sends `Send`, the
//! Host delivers it to a fake agent and the followers get `ItemAppended`; a command the daemon cannot serve yet answers `not_available`.
//! The agent is a shell script that speaks ACP over stdio, the store is the in-memory one (`test_db.rs`), the folders are temporary. A test
//! waits with `barrier` or on `Change::Sessions`, never with a sleep.

use futures::StreamExt as _;
use moe_acp::{AgentKind, Client};
use moe_core::Level;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{Change, Host};
use moe_host::session::Session;

struct Fake {
    dir: moe_tmp::TempPath,
    client: std::sync::Arc<Client>,
    acp: String,
    _events: futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>,
}

impl Fake {
    /// An agent that opens a session and answers each prompt it gets by writing the line to `prompts.txt` and ending the turn.
    fn start(name: &str) -> Self {
        let dir = moe_tmp::TempPath::new(name, "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read l; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
n=3
while read l; do
  echo "$l" >> prompts.txt
  echo '{"jsonrpc":"2.0","id":'$n',"result":{"stopReason":"end_turn"}}'
  n=$((n+1))
done"#;
        let file = dir.join("agent.sh");
        std::fs::write(&file, script).unwrap();
        let (tx, events) = futures::channel::mpsc::unbounded();
        let client =
            Client::spawn_command_with_env("/bin/sh", &[file.display().to_string()], &dir, tx, &[])
                .unwrap();
        let (acp, _) =
            futures::executor::block_on(client.open_session(&dir, vec![], serde_json::json!({})))
                .unwrap();
        Self {
            dir,
            client,
            acp,
            _events: events,
        }
    }

    fn prompts(&self) -> String {
        std::fs::read_to_string(self.dir.join("prompts.txt")).unwrap_or_default()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.client.terminate();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

use moe_host::hub::{Client as _, Hub, Transport};
use moe_host::hub_serve::Shell;
use moe_proto::{Command, ErrorCode, Event, ProtoError, Reply, RequestId};

fn session(id: u64, key: &str, cwd: &std::path::Path, fake: &Fake) -> Session {
    let mut s = Session::new(id, AgentKind::Claude, cwd.to_path_buf(), Level::Off);
    s.key = key.into();
    s.role = "chat".into();
    s.client = Some(fake.client.clone());
    s.acp_id = Some(fake.acp.clone());
    s
}

fn barrier(h: &HostHandle) {
    h.test_read("barrier", |_| ()).expect("the actor answers");
}

fn wait_turn_end(
    h: &HostHandle,
    changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>,
    sid: u64,
) {
    loop {
        if h.test_read("idle", move |host| {
            host.session(sid)
                .is_some_and(|s| !s.running && s.turn_started.is_none())
        })
        .unwrap()
        {
            return;
        }
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(std::time::Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "the turn of session {sid} never ended");
    }
}

/// A Host with one connected session and the daemon's hub service on its thread.
fn daemon_host(fake: &Fake) -> (HostActor, Hub) {
    let actor = HostActor::start({
        let mut h = Host::new();
        h.sessions.push(session(1, "chat-488", &fake.dir, fake));
        h
    });
    let hub = Hub::default();
    let shell: std::sync::Arc<Shell> = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let handle = actor.handle();
    {
        let (hub, shell) = (hub.clone(), shell.clone());
        handle.set_hook(move |host| host.serve_hub_headless(&hub, &shell));
    }
    let waker = handle.clone();
    hub.set_waker(move || waker.wake());
    (actor, hub)
}

fn answer_of(envs: &[moe_proto::Envelope], id: RequestId) -> Result<Reply, ProtoError> {
    envs.iter()
        .find_map(|e| match &e.event {
            Event::Reply { id: i, reply } if *i == id => Some(Ok(reply.clone())),
            Event::Error { id: Some(i), error } if *i == id => Some(Err(error.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no answer for {id}: {envs:?}"))
}

#[test]
fn a_send_over_the_hub_reaches_the_agent_and_the_followers_see_the_item() {
    let fake = Fake::start("moe-488-send");
    let (actor, hub) = daemon_host(&fake);
    let h = actor.handle();
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    let Transport::InProcess(mut client) = hub.connect();
    let (_, resumed) = client.attach(None, 0);
    assert_eq!(resumed, moe_host::hub::Resumed::Fresh);
    barrier(&h);
    // The first diff only introduces the session.
    let first = client.poll();
    assert!(first.iter().any(|e| matches!(&e.event, Event::SessionUpserted { session } if session.session_id == "chat-488")), "{first:?}");

    let id = client.send(Command::Send {
        session_id: "chat-488".into(),
        message: "hello from the network".into(),
        priority: None,
        images: vec![],
        files: vec![],
    });
    wait_turn_end(&h, &mut changes, 1);
    barrier(&h);
    let got = client.poll();
    let Ok(Reply::Delivered(d)) = answer_of(&got, id) else {
        panic!("expected a delivered reply: {got:?}")
    };
    assert_eq!(d.delivery, "sent");
    assert!(
        got.iter().any(|e| matches!(&e.event, Event::ItemAppended { session_id, item: moe_proto::Item::User { text, .. }, .. } if session_id == "chat-488" && text.contains("hello from the network"))),
        "the followers get ItemAppended for the user's message: {got:?}"
    );
    assert!(
        fake.prompts().contains("hello from the network"),
        "{}",
        fake.prompts()
    );
    let seqs: Vec<u64> = got.iter().map(|e| e.seq).collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "seq grows: {seqs:?}");
}

#[test]
fn a_command_the_daemon_does_not_serve_yet_answers_not_available_and_never_goes_quiet() {
    let fake = Fake::start("moe-488-unavailable");
    let (actor, hub) = daemon_host(&fake);
    let h = actor.handle();
    let Transport::InProcess(mut client) = hub.connect();
    let asks = [
        client.send(Command::TermOpen {
            cwd: None,
            title: None,
        }),
        client.send(Command::Cancel {
            session_id: "chat-488".into(),
        }),
        client.send(Command::SetGate { on: true }),
        client.send(Command::Steer {
            session_id: "chat-488".into(),
            message: "x".into(),
        }),
        client.send(Command::ListDevices),
    ];
    barrier(&h);
    let got = client.poll();
    for id in asks {
        let Err(e) = answer_of(&got, id) else {
            panic!("{id} was answered as if served: {got:?}")
        };
        assert_eq!(e.code, ErrorCode::NotAvailable, "{e}");
        assert!(e.message.contains("not available in the daemon yet"), "{e}");
    }
    // A Send to no session is a typed not_found, and with images it says what is missing.
    let missing = client.send(Command::Send {
        session_id: "nobody".into(),
        message: "x".into(),
        priority: None,
        images: vec![],
        files: vec![],
    });
    barrier(&h);
    assert_eq!(
        answer_of(&client.poll(), missing).unwrap_err().code,
        ErrorCode::NotFound
    );
}
