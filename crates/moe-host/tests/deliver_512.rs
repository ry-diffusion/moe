//! Card #512 (ADR 0052, 0055): a message to an agent is delivered whole on the Host actor, with no shell: the prompt is built, handed to
//! the agent and the end of the turn comes back by `Done`. The agent is a fake one (a shell script that speaks ACP over stdio), the store is
//! the in-memory one (`test_db.rs`), the folders are temporary. A test waits with `barrier` or on `Change::Done`, never with a sleep.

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

/// A session of `role` already connected to the fake agent, as a connect leaves it.
fn connected(id: u64, key: &str, role: &str, cwd: &std::path::Path, fake: &Fake) -> Session {
    let mut s = Session::new(id, AgentKind::Claude, cwd.to_path_buf(), Level::Off);
    s.key = key.into();
    s.role = role.into();
    s.client = Some(fake.client.clone());
    s.acp_id = Some(fake.acp.clone());
    s
}

fn barrier(h: &HostHandle) {
    h.test_read("barrier", |_| ()).expect("the actor answers");
}

/// Waits until session `sid` has ended its turn: the Host closes it on the actor (card #534) and says so with `Change::Sessions`. A turn that
/// never ends fails the test after a timeout instead of hanging it.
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

/// A system message reaches the agent and its turn ends, with nobody but the Host in the process: the autopilot's brief, a migration's
/// handoff and a coordinator's notice all take this path (#487, the daemon).
#[test]
fn a_system_message_reaches_the_agent_and_ends_its_turn_with_no_shell() {
    let fake = Fake::start("moe-512-system");
    let actor = HostActor::start({
        let mut h = Host::new();
        h.sessions
            .push(connected(1, "w-512", "worker", &fake.dir, &fake));
        h
    });
    let h = actor.handle();
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    h.post(|host| host.send_system(1, "[moe] the brief of card 512".into(), "brief"));
    wait_turn_end(&h, &mut changes, 1);
    assert!(
        fake.prompts().contains("the brief of card 512"),
        "{}",
        fake.prompts()
    );
    let running = h
        .test_read("running", |host| host.session(1).map(|s| s.running))
        .unwrap();
    assert_eq!(
        running,
        Some(false),
        "the Host ended the turn itself (card #534): nobody else is listening"
    );
}

/// A notice for the orchestrator is queued, flushed to the idle coordinator and delivered by the Host: it reaches the agent as one `[moe]`
/// message, urgent first, and the queue is empty after the hand-over.
#[test]
fn a_notice_reaches_the_idle_coordinator_urgent_first_and_the_queue_empties() {
    let fake = Fake::start("moe-512-notice");
    let project = fake.dir.to_path_buf();
    let actor = HostActor::start({
        let mut h = Host::new();
        h.sessions
            .push(connected(2, "coord-512", "coordinator", &project, &fake));
        h
    });
    let h = actor.handle();
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    let p = project.clone();
    h.post(move |host| {
        // A coordinator mid-turn keeps its notices; the idle one gets them at once.
        host.session_mut(2).unwrap().running = true;
        host.notify_coordinator(&p, "a worker ended a turn".into(), false);
        host.notify_coordinator(&p, "the disk is full".into(), true);
    });
    barrier(&h);
    let held = h
        .test_read("queue", |host| {
            host.coord_queue.get(&2).cloned().unwrap_or_default()
        })
        .unwrap();
    assert_eq!(
        held,
        ["URGENT: the disk is full", "a worker ended a turn"],
        "urgent first, nothing sent while it works"
    );
    h.post(|host| {
        host.session_mut(2).unwrap().running = false;
        host.flush_coordinator(2);
    });
    wait_turn_end(&h, &mut changes, 2);
    let sent = fake.prompts();
    assert!(
        sent.contains("[moe] URGENT: the disk is full")
            && sent.contains("[moe] a worker ended a turn"),
        "{sent}"
    );
    assert!(sent.find("URGENT").unwrap() < sent.find("a worker ended").unwrap());
    assert!(
        h.test_read("queue", |host| host
            .coord_queue
            .get(&2)
            .is_none_or(Vec::is_empty))
            .unwrap(),
        "handed over, so cleared"
    );
}

/// A message for a session that is still connecting waits in the session and is never lost: nothing goes to the agent, the Host does not
/// start a second connect.
#[test]
fn a_message_for_a_connecting_session_waits_and_starts_no_second_connect() {
    let actor = HostActor::start({
        let mut h = Host::new();
        let mut s = Session::new(1, AgentKind::Claude, ".".into(), Level::Off);
        s.key = "c-512".into();
        s.connecting = true;
        h.sessions.push(s);
        h
    });
    let h = actor.handle();
    h.post(|host| host.send_system(1, "[moe] wait for the agent".into(), "note"));
    barrier(&h);
    let (buffered, connecting) = h
        .test_read("state", |host| {
            host.session(1)
                .map(|s| (!s.queue.is_empty(), s.connecting))
                .unwrap()
        })
        .unwrap();
    assert!(buffered, "kept for the connect that is in flight");
    assert!(connecting);
}

/// A message for a session the Host does not have is refused quietly.
#[test]
fn a_message_for_an_unknown_session_is_refused_quietly() {
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    h.post(|host| {
        host.send_system(99, "x".into(), "note");
        host.send_blocks(99, vec![]);
        host.cancel_turn(99);
    });
    barrier(&h);
}
