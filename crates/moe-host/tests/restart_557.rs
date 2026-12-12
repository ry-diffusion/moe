//! Card #557 (ADR 0066): a notice held for the orchestrator is never lost. It survives a restart (the digest is stored, restored once and
//! delivered once), and a coordinator that is not ready yet (still reattaching to its held agent) keeps it queued until the link lands.
//! Fake agent, in-memory store and temp folders (`test_db.rs`): never the user's Moe or moe.db. No sleeps, no retries.

use futures::StreamExt as _;
use moe_acp::{AgentKind, Client};
use moe_core::Level;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{Change, Host};
use moe_host::session::Session;

/// The tests share one in-memory store (`pending_queues`), so they run one at a time.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
        let client = Client::spawn_command_with_env("/bin/sh", &[file.display().to_string()], &dir, tx, &[]).unwrap();
        let (acp, _) = futures::executor::block_on(client.open_session(&dir, vec![], serde_json::json!({}))).unwrap();
        Self { dir, client, acp, _events: events }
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

/// Waits until session `sid` has ended its turn: the Host closes it on the actor (card #534) and says so with `Change::Sessions`. A turn that
/// never ends fails the test after a timeout instead of hanging it.
fn wait_turn_end(h: &HostHandle, changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>, sid: u64) {
    loop {
        if h.read("idle", move |host| host.session(sid).is_some_and(|s| !s.running && s.turn_started.is_none())).unwrap() {
            return;
        }
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(std::time::Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "the turn of session {sid} never ended");
    }
}


fn coordinator(id: u64, key: &str, fake: &Fake) -> Session {
    let mut s = Session::new(id, AgentKind::Claude, fake.dir.to_path_buf(), Level::Off);
    s.key = key.into();
    s.role = "coordinator".into();
    s.client = Some(fake.client.clone());
    s.acp_id = Some(fake.acp.clone());
    s
}

fn count(text: &str, needle: &str) -> usize {
    text.matches(needle).count()
}

/// A routine event held for the digest when Moe stops: the new run restores it, delivers it once, and a second flush sends nothing.
#[test]
fn a_pending_digest_item_survives_a_restart_and_is_delivered_exactly_once() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let fake = Fake::start("moe-557-restart");
    // The first run: the item is held, then saved. Its host is dropped: the process ended.
    {
        let mut a = Host::new();
        a.sessions.push(coordinator(2, "coord-557", &fake));
        assert!(a.hold_routine(2, "552".into(), "#552 → done".into()));
        a.hold_routine(2, "554".into(), "#554 → needs_you".into());
        a.persist_pending();
        moe_host::store::flush();
    }
    // The second run: new ids, same keys.
    let actor = HostActor::start({
        let mut b = Host::new();
        b.sessions.push(coordinator(9, "coord-557", &fake));
        b.restore_pending();
        b
    });
    let h = actor.handle();
    let mut changes = h.call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(Host::flush_restored_coordinators);
    wait_turn_end(&h, &mut changes, 9);
    h.post(|host| {
        host.flush_restored_coordinators();
        host.flush_coordinator(9);
    });
    h.read("barrier", |_| ()).unwrap();
    let sent = fake.prompts();
    assert_eq!(count(&sent, "#552 → done"), 1, "delivered once: {sent}");
    assert_eq!(count(&sent, "#554 → needs_you"), 1, "delivered once: {sent}");
    moe_host::store::flush();
    assert!(moe_host::store::load_pending().is_empty(), "nothing is left stored once handed over");
}

/// A notice queued for a coordinator that is idle but not linked yet (reattaching after a restart) is not handed to an agent that is not there:
/// it stays queued and stored, and the idle coordinator wakes with it the moment the link lands.
#[test]
fn an_idle_coordinator_wakes_when_a_notice_is_queued_for_it() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let fake = Fake::start("moe-557-wake");
    let project = fake.dir.to_path_buf();
    let actor = HostActor::start({
        let mut h = Host::new();
        let mut s = coordinator(2, "coord-557-wake", &fake);
        s.reattaching = true;
        h.sessions.push(s);
        h
    });
    let h = actor.handle();
    let mut changes = h.call("subscribe", |host| host.changes.subscribe()).unwrap();
    let p = project.clone();
    h.post(move |host| host.notify_coordinator(&p, "card #554 needs you".into(), true));
    h.read("barrier", |_| ()).unwrap();
    let state = h.read("state", |host| (host.coord_queue.get(&2).cloned().unwrap_or_default(), host.session(2).unwrap().queue.len())).unwrap();
    assert_eq!(state, (vec!["URGENT: card #554 needs you".to_string()], 0), "kept queued, not buffered for a client that is not there");
    assert_eq!(fake.prompts(), "");
    // The reattach lands: the session is idle and linked, and `send_queued` (what every landing calls) wakes it.
    h.post(|host| {
        host.session_mut(2).unwrap().reattaching = false;
        host.send_queued(2);
    });
    wait_turn_end(&h, &mut changes, 2);
    assert_eq!(count(&fake.prompts(), "card #554 needs you"), 1, "{}", fake.prompts());
    assert!(h.read("queue", |host| host.coord_queue.get(&2).is_none_or(Vec::is_empty)).unwrap());
}
