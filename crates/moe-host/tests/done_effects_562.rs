//! Card #562 (ADR 0062 item 6, ADR 0067): the effects of `Done` that only a window applied now run on the Host, so the app and the
//! daemon, given the same event, end in the same state. Each test drives the scenario twice on a fresh Host with a fake agent (a shell script
//! speaking ACP) as the coordinator, once as the app's Host and once as the daemon's (`headless`), and compares the database and what the
//! agent was told. The store is the in-memory one (`test_db.rs`); the actor is awaited by its mailbox or its `Change::Done`, never by a sleep.
//! This binary owns the store: its tests run one at a time.

use std::sync::Mutex;
use std::time::Duration;

use futures::StreamExt as _;
use moe_acp::{AgentKind, Client};
use moe_core::Level;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{Change, Host};
use moe_host::session::Session;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct Fake {
    dir: moe_tmp::TempPath,
    client: std::sync::Arc<Client>,
    acp: String,
    _events: futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>,
}

impl Fake {
    /// An agent that writes every prompt line to `prompts.txt` and ends the turn.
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
        std::fs::read_to_string(self.dir.join("prompts.txt")).unwrap_or_default().replace(&self.dir.display().to_string(), "<dir>")
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.client.terminate();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn connected(id: u64, key: &str, role: &str, card: Option<i64>, fake: &Fake) -> Session {
    let mut s = Session::new(id, AgentKind::Claude, fake.dir.to_path_buf(), Level::Off);
    s.key = key.into();
    s.role = role.into();
    s.card_id = card;
    s.client = Some(fake.client.clone());
    s.acp_id = Some(fake.acp.clone());
    s
}

fn barrier(h: &HostHandle) {
    h.test_read("barrier", |_| ()).expect("the actor answers");
}

/// Waits until the session `sid` has no turn (the Host ends it itself), on the Host's own change channel.
fn wait_idle(h: &HostHandle, changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>, sid: u64) {
    loop {
        if h.test_read("idle", move |host| host.session(sid).is_some_and(|s| !s.running && s.turn_started.is_none())).unwrap() {
            return;
        }
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "the turn of session {sid} never ended");
    }
}

#[derive(Clone, Copy, Debug)]
enum Door {
    App,
    Daemon,
}

impl Door {
    fn host(self) -> Host {
        let mut h = Host::new();
        h.headless = matches!(self, Door::Daemon);
        h
    }
}

/// What a run leaves: the card as the database holds it (without the ids and times that differ per run), and what the coordinator heard.
#[derive(Debug, PartialEq)]
struct Outcome {
    lane: String,
    holder: Option<String>,
    epochs_moved: i64,
    coordinator_prompts: String,
    worker_halted: bool,
}

fn expiry_scenario(door: Door, landings: usize) -> Outcome {
    let (worker, coordinator) = (Fake::start("moe-562-lease-w"), Fake::start("moe-562-lease-c"));
    let project = coordinator.dir.display().to_string();
    let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project, title: "expiring".into(), ..Default::default() })).expect("card added");
    let epoch = moe_host::store::with("test: lease", |db| db.lease(id, "w-562", Some("moe/card-562-x"), None, Duration::from_secs(600))).unwrap();
    let mut host = door.host();
    host.put_card_in_cache(&moe_host::store::with("test: card", |db| db.card(id)).unwrap());
    host.sessions.extend([connected(1, "w-562", "worker", Some(id), &worker), connected(2, "c-562", "coordinator", None, &coordinator)]);
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    let expired = smol::block_on(moe_host::store::call("test: expire", |db| db.expire_leases(moe_db::now() + 10_000))).unwrap();
    assert!(expired.contains(&id));
    for _ in 0..landings {
        let ids = expired.clone();
        h.post_named("lease_landed", move |host| {
            assert!(host.lease_tick_begin());
            host.lease_landed(ids);
        });
        barrier(&h);
    }
    wait_idle(&h, &mut changes, 2);
    barrier(&h);
    let card = moe_host::store::with("test: reload", |db| db.card(id)).unwrap();
    let worker_halted = h.test_read("halted", |host| host.session(1).is_some_and(|s| s.client.is_none())).unwrap();
    let out = Outcome { lane: card.lane, holder: card.session_key, epochs_moved: card.lease_epoch - epoch, coordinator_prompts: coordinator.prompts().replace(&format!("#{id} "), "#N "), worker_halted };
    drop(actor);
    out
}

#[test]
fn the_app_and_the_daemon_apply_an_expired_lease_to_the_same_state() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let app = expiry_scenario(Door::App, 1);
    let daemon = expiry_scenario(Door::Daemon, 1);
    assert_eq!((app.lane.as_str(), app.holder.as_deref(), app.epochs_moved), ("inbox", None, 1));
    assert!(app.worker_halted, "the worker that lost its card is fenced");
    assert!(app.coordinator_prompts.contains("lost the lease"), "the coordinator hears it: {}", app.coordinator_prompts);
    assert_eq!(app, daemon, "the daemon reaches the app's state");
}

#[test]
fn an_expired_lease_applied_twice_tells_the_coordinator_once() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for door in [Door::App, Door::Daemon] {
        let once = expiry_scenario(door, 1);
        let twice = expiry_scenario(door, 2);
        assert_eq!(once, twice, "{door:?}: the second application changes nothing");
        assert_eq!(twice.coordinator_prompts.lines().count(), 1, "{door:?}: one notice: {}", twice.coordinator_prompts);
    }
}

/// The rollout switch: with `daemon-done-effects` at 0 the daemon keeps fencing and freeing but does not tell the coordinator or the
/// plugins; a window's Host ignores the setting.
#[test]
fn the_rollout_setting_turns_off_the_daemons_new_expiry_effects_only() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    moe_host::store::set_setting("test: flag", "daemon-done-effects", "0");
    let daemon = expiry_scenario(Door::Daemon, 1);
    let app = expiry_scenario(Door::App, 1);
    moe_host::store::set_setting("test: flag reset", "daemon-done-effects", "");
    assert_eq!(daemon.coordinator_prompts, "", "the daemon with the switch off tells nobody");
    assert!(daemon.worker_halted && daemon.lane == "inbox", "it still fences the worker");
    assert!(app.coordinator_prompts.contains("lost the lease"), "the app ignores the switch");
}
