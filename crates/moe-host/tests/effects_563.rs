//! Card #563 (ADR 0062 item 6, ADR 0067): the effects of `Done` that only a window applied (the automatic continue and its notice, the
//! sleep effects, the idle compactions, the limits poll) run on the Host, so the app and the daemon end in the same state. Each test drives
//! the scenario twice on a fresh Host with fake agents (shell scripts speaking ACP), once the way the app posts it and once the way the
//! daemon's minute thread does, and compares what the agents received and what the database holds. The store is the in-memory one
//! (`test_db.rs`). Time is injected (`now` is an argument), the network probe is answered by hand, and the actor is awaited with its mailbox
//! or its `Change::Done`: no sleep, no real clock, no network. This binary owns the store: its tests run one at a time.

use std::sync::Mutex;
use std::time::SystemTime;

use futures::StreamExt as _;
use moe_acp::{AgentKind, Client};
use moe_core::Level;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{Change, Host};
use moe_host::retry::TurnFailure;
use moe_host::session::Session;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

const NOW: i64 = 1_800_000_000;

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

    /// What the agent was sent, with the temporary folder taken out so two runs compare.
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
            smol::Timer::after(std::time::Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "the turn of session {sid} never ended");
    }
}

/// The two ways a Host is driven: the app posts one tick; the daemon's minute thread posts the whole minute pass.
#[derive(Clone, Copy, Debug)]
enum Door {
    App,
    Daemon,
}

/// One minute tick at `now` (the retry clock) and `at` (the wall clock of the minute pass), `idle_on` being the idle-compaction flag.
fn tick(h: &HostHandle, door: Door, now: i64, at: SystemTime, idle_on: bool) {
    match door {
        // The app's leases tick: the minute pass and the retry tick are two posts.
        Door::App => {
            h.post_named("door_minute_pass", move |host| {
                let auto_archive = host.auto_archive;
                host.minute_pass(idle_on, auto_archive, at);
            });
            h.post_named("door_retry_tick", move |host| host.retry_tick(now));
        }
        // The daemon's minute thread: one post with the whole pass.
        Door::Daemon => h.post_named("daemon_minute", move |host| {
            let auto_archive = host.auto_archive;
            host.minute_pass(idle_on, auto_archive, at);
            host.retry_tick(now);
            host.autopilot_tick();
        }),
    }
}

/// What a run leaves: what each agent was sent, and the pending queues the database holds.
#[derive(Debug, PartialEq)]
struct Outcome {
    worker_prompts: String,
    coordinator_prompts: String,
    pending: Option<String>,
}

fn pending_queues() -> Option<String> {
    moe_host::store::flush();
    moe_host::store::setting("pending_queues")
}

/// A worker is cut by a transient error, the clock moves to its booking, the (hand-answered) probe says "online": the continue reaches the
/// worker once. A chat session is cut by the same error: the coordinator hears of it.
fn retry_scenario(door: Door) -> Outcome {
    let (worker, coordinator) = (Fake::start("moe-563-retry-w"), Fake::start("moe-563-retry-c"));
    let mut host = Host::new();
    host.auto_continue = true;
    // A worker of a card in building: the minute pass keeps it (a card that is not there reads as finished work).
    let project = worker.dir.display().to_string();
    let card = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project, title: "card".into(), ..Default::default() })).expect("card added");
    moe_host::store::with("test: lane", |db| db.move_card(card, "building", None, None)).expect("card placed");
    let cached = moe_host::store::with("test: card", |db| db.card(card)).unwrap();
    host.put_card_in_cache(&cached);
    let mut w = connected(1, "w-563", "worker", Some(card), &worker);
    w.t.push_user("brief".into(), vec![]);
    let mut c = connected(2, "c-563", "coordinator", None, &coordinator);
    c.cwd = worker.dir.to_path_buf();
    let mut chat = Session::new(3, AgentKind::Claude, worker.dir.to_path_buf(), Level::Off);
    chat.key = "chat-563".into();
    chat.role = "chat".into();
    chat.title = "Chat 563".into();
    chat.t.push_user("hello".into(), vec![]);
    host.sessions.extend([w, c, chat]);
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();

    let failure = TurnFailure::text("API Error: Your computer went to sleep mid-response. The response above may be incomplete.");
    let (f1, f2) = (failure.clone(), failure);
    h.post_named("worker_ended", move |host| host.retry_turn_ended(1, Some(&f1), false, NOW));
    h.post_named("chat_ended", move |host| host.retry_turn_ended(3, Some(&f2), false, NOW));
    // Nothing is due yet: the tick starts no probe. Thirty seconds later it is due; the probe is answered here, online.
    tick(&h, door, NOW, SystemTime::now(), false);
    barrier(&h);
    assert!(h.test_read("booked", |host| host.retries[&1].due == Some(NOW + 30)).unwrap(), "{door:?}: the continue is booked 30 s ahead");
    h.post_named("probed", |host| host.retry_probed(NOW + 30, true));
    wait_idle(&h, &mut changes, 1);
    wait_idle(&h, &mut changes, 2);
    // A second pass sends nothing more.
    h.post_named("probed_again", |host| host.retry_probed(NOW + 31, true));
    barrier(&h);
    let out = Outcome { worker_prompts: worker.prompts(), coordinator_prompts: coordinator.prompts(), pending: pending_queues() };
    drop(actor);
    out
}

#[test]
fn the_app_and_the_daemon_send_the_same_continue_and_notice_and_save_the_same_queues() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let app = retry_scenario(Door::App);
    let daemon = retry_scenario(Door::Daemon);
    assert_eq!(app.worker_prompts.lines().count(), 1, "one continue, once: {}", app.worker_prompts);
    assert!(app.worker_prompts.contains("went to sleep") || app.worker_prompts.contains("continue"), "{}", app.worker_prompts);
    assert!(app.coordinator_prompts.contains("[moe]") && app.coordinator_prompts.contains("Chat 563"), "{}", app.coordinator_prompts);
    assert_eq!(app, daemon, "the daemon reaches the app's state");
}

/// A Claude session idle past 90% of its 1h prompt cache, with a big context: the minute pass sends it one silent `/compact`, once. The
/// wall clock of the pass is injected (`at`), so the test never waits for 54 minutes.
fn idle_compaction_scenario(door: Door) -> (String, usize, bool) {
    let fake = Fake::start("moe-563-idle");
    let base = SystemTime::now();
    let mut host = Host::new();
    let mut s = connected(1, "idle-563", "chat", None, &fake);
    s.t.usage.ctx_used = 250_000;
    s.t.cache_ttl_secs = Some(3600);
    s.last_activity = base;
    host.sessions.push(s);
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    // Not yet 54 minutes: nothing is sent.
    tick(&h, door, NOW, base + std::time::Duration::from_mins(50), true);
    barrier(&h);
    assert_eq!(fake.prompts(), "", "{door:?}: too early");
    // Past the 54th minute: one `/compact`. A disabled flag sends nothing (checked after, on the settled session).
    tick(&h, door, NOW, base + std::time::Duration::from_mins(55), true);
    wait_idle(&h, &mut changes, 1);
    let sent = fake.prompts();
    let compacts = h.test_read("items", |host| host.session(1).unwrap().t.items.iter().filter(|i| matches!(i, moe_core::Item::Compact { idle: true, .. })).count()).unwrap();
    // The session already compacted for this activity: another pass sends nothing.
    tick(&h, door, NOW, base + std::time::Duration::from_mins(56), true);
    barrier(&h);
    let again = fake.prompts() != sent;
    drop(actor);
    (sent, compacts, again)
}

#[test]
fn the_app_and_the_daemon_start_the_same_idle_compaction_once() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let app = idle_compaction_scenario(Door::App);
    let daemon = idle_compaction_scenario(Door::Daemon);
    assert_eq!(app.0.lines().count(), 1, "{}", app.0);
    assert!(app.0.contains("/compact"), "{}", app.0);
    assert!(!app.2, "sent once");
    assert_eq!(app, daemon, "the daemon reaches the app's state");
}

/// What a sleep run leaves: what each agent was sent (the orchestrator, the cut worker, the idle session with a queued message).
#[derive(Debug, PartialEq)]
struct Slept {
    coordinator: String,
    cut: String,
    queued: String,
    asleep_in_between: bool,
    awake_after: bool,
}

/// A plan limit cuts a worker's turn: the first sleep tells the orchestrator, once. The wake sends "continue" to the cut worker and the
/// queue to the idle session. The wake comes by the app's "Wake now" or by the probe of the daemon's minute (answered by hand: no limits
/// found, so the agent wakes); the clock is the `now` of each call.
fn sleep_scenario(door: Door) -> Slept {
    let (coordinator, cut, queued) = (Fake::start("moe-563-sleep-c"), Fake::start("moe-563-sleep-w"), Fake::start("moe-563-sleep-q"));
    let project = coordinator.dir.to_path_buf();
    let mut host = Host::new();
    let mut c = connected(1, "c-563s", "coordinator", None, &coordinator);
    c.cwd = project.clone();
    // The cut session is a worker of a card of that project: that is how the sleep finds the orchestrator to tell.
    let card = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: project.display().to_string(), title: "card".into(), ..Default::default() })).expect("card added");
    let mut w = connected(2, "w-563s", "worker", Some(card), &cut);
    w.cwd = project.clone();
    w.running = true;
    let mut q = connected(3, "q-563s", "chat", None, &queued);
    q.cwd = project;
    q.queued.push(moe_host::session::PendingMessage::new("the queued message".into(), vec![], None));
    host.sessions.extend([c, w, q]);
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();

    h.post_named("limit", |host| host.turn_failed(2, "You've hit your usage limit", None, NOW));
    h.post_named("limit_again", |host| host.turn_failed(2, "You've hit your usage limit", None, NOW + 1));
    wait_idle(&h, &mut changes, 1);
    let until = h.test_read("until", |host| host.sleeps.until("claude")).unwrap().expect("the agent sleeps");
    assert!(until > NOW);
    let asleep_in_between = until > NOW;
    h.test_call("turn ended", |host| host.sessions[1].running = false).unwrap();
    match door {
        Door::App => h.post_named("wake_now", |host| host.wake_now(2)),
        Door::Daemon => h.post_named("sleep_probed", move |host| host.sleep_probed("claude".into(), until, None, until + 1)),
    }
    wait_idle(&h, &mut changes, 2);
    wait_idle(&h, &mut changes, 3);
    barrier(&h);
    let awake_after = h.test_read("until", |host| host.sleeps.until("claude")).unwrap().is_none();
    let out = Slept { coordinator: coordinator.prompts(), cut: cut.prompts(), queued: queued.prompts(), asleep_in_between, awake_after };
    drop(actor);
    out
}

#[test]
fn the_app_and_the_daemon_tell_the_orchestrator_once_and_wake_the_same_sessions() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let app = sleep_scenario(Door::App);
    let daemon = sleep_scenario(Door::Daemon);
    assert_eq!(app.coordinator.lines().count(), 1, "one note, on the first sleep only: {}", app.coordinator);
    assert!(app.coordinator.contains("is out of quota until"), "{}", app.coordinator);
    assert!(app.cut.contains("continue") && app.cut.lines().count() == 1, "{}", app.cut);
    assert!(app.queued.contains("the queued message") && app.queued.lines().count() == 1, "{}", app.queued);
    assert!(app.asleep_in_between && app.awake_after);
    assert_eq!(app, daemon, "the daemon reaches the app's state");
}
