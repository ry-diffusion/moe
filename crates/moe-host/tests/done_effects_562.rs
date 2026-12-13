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

// ---- effect 2: the ADR commits that waited behind an integrate ----

fn git_in(d: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git").args(args).current_dir(d).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_SYSTEM", "/dev/null").output().expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repo with one commit and an ADR file written but not committed (it waited behind the integrate).
fn repo_with_waiting_adr(name: &str) -> (moe_tmp::TempPath, moe_host::orchestra::AdrCommit) {
    let d = moe_tmp::TempPath::new(name, "");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("docs/adr")).unwrap();
    git_in(&d, &["init", "-q", "-b", "main"]);
    for kv in [["user.name", "t"], ["user.email", "t@t"], ["commit.gpgsign", "false"]] {
        git_in(&d, &["config", kv[0], kv[1]]);
    }
    std::fs::write(d.join("a"), "a").unwrap();
    git_in(&d, &["add", "a"]);
    git_in(&d, &["commit", "-qm", "init"]);
    let file = d.join("docs/adr/0001-x.md");
    std::fs::write(&file, "# x\n").unwrap();
    // Something else is dirty: only the ADR may be committed, never someone else's work.
    std::fs::write(d.join("other"), "wip").unwrap();
    (d, moe_host::orchestra::AdrCommit { touched: vec![file], msg: "docs(adr): 0001 x".into() })
}

/// What an ADR commit leaves: the log of the repo and what stays uncommitted.
fn adr_outcome(door: Door, ends: usize, tag: &str) -> (String, String) {
    let (d, commit) = repo_with_waiting_adr(tag);
    let mut host = door.host();
    host.adr_deferred.push((d.to_path_buf(), None, commit));
    for _ in 0..ends {
        for t in host.run_deferred_adr_commits() {
            t.join().unwrap();
        }
    }
    let out = (git_in(&d, &["log", "--format=%s"]), git_in(&d, &["status", "--porcelain"]));
    let _ = std::fs::remove_dir_all(&d);
    out
}

#[test]
fn the_app_and_the_daemon_commit_the_same_adr_and_only_the_adr() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let app = adr_outcome(Door::App, 1, "moe-562-adr-app");
    let daemon = adr_outcome(Door::Daemon, 1, "moe-562-adr-daemon");
    assert_eq!(app.0, "docs(adr): 0001 x\ninit");
    assert_eq!(app.1, "?? other", "someone else's work is not committed");
    assert_eq!(app, daemon, "the daemon reaches the app's state");
}

#[test]
fn a_second_end_commits_no_adr_twice() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for (door, tag) in [(Door::App, "moe-562-adr-twice-app"), (Door::Daemon, "moe-562-adr-twice-daemon")] {
        assert_eq!(adr_outcome(door, 2, tag), adr_outcome(door, 1, tag), "{door:?}: the list was drained by the first end");
    }
}

#[test]
fn the_rollout_setting_leaves_a_daemons_adr_commits_deferred() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    moe_host::store::set_setting("test: flag", "daemon-done-effects", "0");
    let (d, commit) = repo_with_waiting_adr("moe-562-adr-flag");
    let (mut daemon, mut app) = (Door::Daemon.host(), Door::App.host());
    daemon.adr_deferred.push((d.to_path_buf(), None, commit));
    assert!(daemon.run_deferred_adr_commits().is_empty());
    assert_eq!(daemon.adr_deferred.len(), 1, "kept for later");
    assert_eq!(git_in(&d, &["log", "--format=%s"]), "init");
    // A window's Host ignores the switch.
    app.adr_deferred = std::mem::take(&mut daemon.adr_deferred);
    for t in app.run_deferred_adr_commits() {
        t.join().unwrap();
    }
    moe_host::store::set_setting("test: flag reset", "daemon-done-effects", "");
    assert_eq!(git_in(&d, &["log", "--format=%s"]), "docs(adr): 0001 x\ninit");
    let _ = std::fs::remove_dir_all(&d);
}

// ---- effect 3: plugin ticks ----

/// What a plugin tick leaves: what the agent was sent, and what the Host parked for a window.
#[derive(Debug, PartialEq)]
struct TickOutcome {
    prompts: String,
    parked_commands: Vec<moe_plugins::Command>,
}

fn plugin_tick_scenario(door: Door, ticks: usize) -> TickOutcome {
    let fake = Fake::start("moe-562-plugin");
    let mut host = door.host();
    host.sessions.push(connected(1, "chat-562", "chat", None, &fake));
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    // A plugin asks for a send to the session, a send to one that does not exist, and a clipboard copy.
    h.test_call("plugins ask", |host| {
        let mut shared = host.plugins.shared.lock().unwrap();
        shared.outbox.push(moe_plugins::Command::Send { session: 1, text: "from the plugin".into() });
        shared.outbox.push(moe_plugins::Command::Send { session: 99, text: "to nobody".into() });
        shared.outbox.push(moe_plugins::Command::Copy("copied".into()));
    })
    .unwrap();
    for _ in 0..ticks {
        h.post_named("plugin_tick", Host::plugin_tick_effects);
        barrier(&h);
    }
    wait_idle(&h, &mut changes, 1);
    let parked = h.test_call("take", |host| host.take_done().plugin_ticks).unwrap();
    let out = TickOutcome { prompts: fake.prompts(), parked_commands: parked.into_iter().flat_map(|t| t.commands).collect() };
    drop(actor);
    out
}

#[test]
fn the_app_and_the_daemon_send_the_same_plugin_message_and_park_the_same_window_commands() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let app = plugin_tick_scenario(Door::App, 1);
    let daemon = plugin_tick_scenario(Door::Daemon, 1);
    assert_eq!(app.prompts.lines().count(), 1, "one send, to the session that exists: {}", app.prompts);
    assert!(app.prompts.contains("from the plugin") && !app.prompts.contains("to nobody"), "{}", app.prompts);
    assert_eq!(app.parked_commands, [moe_plugins::Command::Copy("copied".into())], "only what a window runs is parked");
    assert_eq!(app, daemon, "the daemon reaches the app's state");
}

#[test]
fn a_plugin_tick_applied_twice_sends_once() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for door in [Door::App, Door::Daemon] {
        assert_eq!(plugin_tick_scenario(door, 2), plugin_tick_scenario(door, 1), "{door:?}");
    }
}

#[test]
fn the_rollout_setting_parks_a_daemons_plugin_sends_for_a_window() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    moe_host::store::set_setting("test: flag", "daemon-done-effects", "0");
    let daemon = plugin_tick_scenario(Door::Daemon, 1);
    let app = plugin_tick_scenario(Door::App, 1);
    moe_host::store::set_setting("test: flag reset", "daemon-done-effects", "");
    assert_eq!(daemon.prompts, "", "nothing sent by the daemon with the switch off");
    assert!(daemon.parked_commands.iter().any(|c| matches!(c, moe_plugins::Command::Send { session: 1, .. })), "{:?}", daemon.parked_commands);
    assert_eq!(app.prompts.lines().count(), 1);
}

// ---- effect 4: the GitHub checks (ADR 0022) ----

/// A `gh` that prints `pr.json` next to it.
fn fake_gh(name: &str, state: &str) -> (moe_tmp::TempPath, std::path::PathBuf) {
    let dir = moe_tmp::TempPath::dir(name);
    let gh = dir.path().join("gh");
    std::fs::write(&gh, "#!/bin/sh\ncat \"$(dirname \"$0\")/pr.json\"\n").unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let body = serde_json::json!({"state": state, "headRefOid": "1234567890123456789012345678901234567890", "url": "https://github.com/o/r/pull/7",
        "statusCheckRollup": [{"name": "build", "status": "COMPLETED", "conclusion": "FAILURE"}], "reviews": [], "comments": []});
    std::fs::write(dir.path().join("pr.json"), body.to_string()).unwrap();
    (dir, gh)
}

#[derive(Debug, PartialEq)]
struct ChecksOutcome {
    prompts: String,
    watcher: String,
    outbox: usize,
}

fn checks_scenario(door: Door, landings: usize) -> ChecksOutcome {
    let fake = Fake::start("moe-562-checks");
    let (_gh_dir, gh) = fake_gh("moe-562-gh", "OPEN");
    let mut host = door.host();
    host.sessions.push(connected(1, "k-562", "chat", None, &fake));
    host.watch_pr(1, &serde_json::json!({"repo": "o/r", "pr": 7, "once": false, "triggers": ["checks_finished", "checks_failed"]})).unwrap();
    // What the probe of the poll found, answered by the fake gh: the same results land `landings` times.
    let results: Vec<(String, Result<moe_host::watchers::Snapshot, String>)> = host.watchers_due(0).into_iter().map(|(id, t)| (id, moe_host::checks::probe_with(&gh, &t))).collect();
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    for _ in 0..landings {
        let results = results.clone();
        h.post_named("checks_landed", move |host| host.checks_landed(results, 0));
        barrier(&h);
    }
    wait_idle(&h, &mut changes, 1);
    let out = h
        .test_read("state", |host| ChecksOutcome { prompts: String::new(), watcher: format!("{:?}", host.watchers[0].state), outbox: host.watchers[0].outbox.len() })
        .unwrap();
    // The watcher's id is made per run: masked so two runs compare.
    let id = h.test_read("id", |host| host.watchers[0].id.clone()).unwrap();
    let out = ChecksOutcome { prompts: fake.prompts().replace(&id, "<id>"), ..out };
    assert!(h.test_call("take", |host| host.take_done().checks_ran).unwrap(), "the window is told a round ended");
    drop(actor);
    out
}

#[test]
fn the_app_and_the_daemon_deliver_the_same_check_note_and_save_the_same_watcher() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let app = checks_scenario(Door::App, 1);
    let daemon = checks_scenario(Door::Daemon, 1);
    assert_eq!(app.prompts.lines().count(), 1, "one note: {}", app.prompts);
    assert!(app.prompts.contains("Checks failed"), "{}", app.prompts);
    assert_eq!(app.outbox, 0);
    assert_eq!(app, daemon, "the daemon reaches the app's state");
}

#[test]
fn the_same_check_results_applied_twice_send_one_note() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for door in [Door::App, Door::Daemon] {
        assert_eq!(checks_scenario(door, 2), checks_scenario(door, 1), "{door:?}");
    }
}

/// The rollout switch: a daemon with `daemon-done-effects` at 0 starts no probe on its tick (it never did), a window's Host still does.
#[test]
fn the_rollout_setting_stops_a_daemons_check_probes() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    moe_host::store::set_setting("test: flag", "daemon-done-effects", "0");
    let mut host = Door::Daemon.host();
    host.sessions.push(Session::new(1, AgentKind::Claude, ".".into(), Level::Off));
    host.sessions[0].key = "k-562-flag".into();
    host.watch_pr(1, &serde_json::json!({"repo": "o/r", "pr": 7})).unwrap();
    let actor = HostActor::start(host);
    let h = actor.handle();
    h.post_named("check_tick", Host::check_tick);
    barrier(&h);
    let landed = h.test_call("take", |host| host.take_done().checks_ran).unwrap();
    moe_host::store::set_setting("test: flag reset", "daemon-done-effects", "");
    assert!(!landed, "no probe was started, so no round ended");
}

// ---- effect 5: the launch resume (#253, #558) ----

/// A project whose gate is a script that appends to `ran.txt` and passes. Not a git repo: a card that passes has no worktree to review and
/// goes straight to `ready`, and a worker's worktree cannot be made, so a resumed brief ends in a deterministic "worker could not start".
struct Project {
    dir: moe_tmp::TempPath,
}

impl Project {
    fn new(tag: &str) -> Self {
        let dir = moe_tmp::TempPath::new(&format!("moe-562-project-{tag}"), "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".moe")).unwrap();
        std::fs::write(dir.join(".moe/worktree.toml"), "gates = 'sh gate.sh'\n").unwrap();
        std::fs::write(dir.join("gate.sh"), "echo ran >> ran.txt\n").unwrap();
        Self { dir }
    }

    fn card(&self, lane: &str) -> i64 {
        let key = self.dir.display().to_string();
        let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: key, title: "resume".into(), ..Default::default() })).expect("card added");
        moe_host::store::with("test: lane", |db| db.move_card(id, lane, None, None)).expect("card placed");
        id
    }

    fn gate_runs(&self) -> usize {
        std::fs::read_to_string(self.dir.join("ran.txt")).map_or(0, |t| t.lines().count())
    }

    /// The card's lane and log, with its id and folder taken out so two cards compare.
    fn state(&self, id: i64) -> (String, Vec<(String, String)>) {
        moe_host::store::flush();
        let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
        let dir = self.dir.display().to_string();
        let events = moe_host::store::with("test: events", |db| db.events(id)).unwrap().into_iter().map(|e| (e.kind, e.text.replace(&format!("#{id}"), "#N").replace(&dir, "<dir>"))).collect();
        (card.lane, events)
    }
}

fn wait_card_moved(h: &HostHandle, changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>, id: i64, lane: &str) {
    loop {
        let done = h.test_read("take", Host::take_done).unwrap();
        if done.card_moves.iter().any(|m| m.card.id == id && m.card.lane == lane) {
            return;
        }
        // A broken effect must fail, not hang: 30 s without a change is a failure.
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "card #{id} never reached {lane}");
    }
}

/// A card left in validating by the last run runs its gates again at launch, once, whoever resumes it: both reach the same card and log.
fn validating_scenario(door: Door, launches: usize) -> ((String, Vec<(String, String)>), usize) {
    let p = Project::new("validating");
    let id = p.card("validating");
    let actor = HostActor::start(door.host());
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.test_call("cache", move |host| host.put_card_in_cache(&moe_host::store::with("test: card", |db| db.card(id)).unwrap())).unwrap();
    for _ in 0..launches {
        h.post_named("resume", Host::resume_on_launch);
        barrier(&h);
    }
    wait_card_moved(&h, &mut changes, id, "ready");
    barrier(&h);
    let out = (p.state(id), p.gate_runs());
    drop(actor);
    out
}

#[test]
fn the_app_and_the_daemon_regate_a_card_left_in_validating_the_same_way() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let app = validating_scenario(Door::App, 1);
    let daemon = validating_scenario(Door::Daemon, 1);
    assert_eq!(app.1, 1, "the gate ran once");
    assert_eq!(app.0.0, "ready");
    assert!(app.0.1.iter().any(|(k, t)| k == "gate" && t.contains("running the gates again")), "{:?}", app.0.1);
    assert_eq!(app, daemon, "the daemon reaches the app's state");
}

#[test]
fn a_second_launch_resume_does_nothing() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for door in [Door::App, Door::Daemon] {
        assert_eq!(validating_scenario(door, 2), validating_scenario(door, 1), "{door:?}: one gate run, one resume marker");
    }
}

/// What a worker's resume leaves: the session still there with its brief, or gone with the card back in the inbox (the worktree could not be made).
#[derive(Debug, PartialEq)]
struct WorkerOutcome {
    /// The workers the launch resume sent a brief again.
    resumed: Vec<u64>,
    session_kept: bool,
    lane: String,
    note: Option<String>,
    prompts: String,
}

/// What the worker's own session says about its brief (card #558).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Brief {
    /// Loaded, only the brief Moe wrote, no turn, no resume token: it truly never went out.
    NeverSent,
    /// Loaded and empty of agent text (a compaction or a restore cut it) but the turns and the resume token prove the brief went out.
    SentAndTranscriptCut,
    /// The transcript is still the launch's placeholder (not read yet): it says nothing, so the worker is not resumed.
    TranscriptNotLoaded,
}

fn worker_scenario(door: Door, brief: Brief, launches: usize) -> WorkerOutcome {
    let fake = Fake::start("moe-562-worker");
    let p = Project::new("worker");
    moe_host::orchestra::set_base_branch(&p.dir, "main");
    let id = p.card("needs_you");
    let key = format!("w-562-{brief:?}");
    moe_host::store::with("test: lease", |db| db.lease(id, &key, None, None, Duration::from_secs(600))).unwrap();
    moe_host::store::with("test: needs_you", |db| db.move_card(id, "needs_you", None, None)).unwrap();
    moe_host::store::log_card("test: brief", id, "brief", "the brief");
    let mut host = door.host();
    host.put_card_in_cache(&moe_host::store::with("test: card", |db| db.card(id)).unwrap());
    let mut w = Session::new(1, AgentKind::Claude, p.dir.to_path_buf(), Level::Off);
    w.key = key;
    w.role = "worker".into();
    w.card_id = Some(id);
    w.t.push_user("the brief".into(), vec![]);
    match brief {
        Brief::NeverSent => {}
        Brief::SentAndTranscriptCut => {
            w.t.usage.turns = 3;
            w.t.resume = Some("resume-token".into());
        }
        Brief::TranscriptNotLoaded => {
            w.t = moe_core::Transcript::default();
            w.transcript_loaded = false;
        }
    }
    host.sessions.push(w);
    // A connected agent that must never hear of a worker resume (it belongs to another session).
    host.sessions.push(connected(2, "bystander-562", "chat", None, &fake));
    let actor = HostActor::start(host);
    let h = actor.handle();
    for _ in 0..launches {
        h.post_named("resume", Host::resume_on_launch);
        barrier(&h);
    }
    if brief == Brief::NeverSent {
        // The resume sets the worktree up off the actor; the project is no git repo, so it fails and the Host undoes the spawn.
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while h.test_read("kept", |host| host.session(1).is_some()).unwrap() {
            assert!(std::time::Instant::now() < deadline, "the worker was never resumed");
            h.test_read("barrier", |_| ()).unwrap();
        }
    }
    barrier(&h);
    // The card's move is a queued write on moe-io: flushed before the card is read.
    moe_host::store::flush();
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let resumed = h.test_read("resumed", |host| host.launch_resumed_workers.clone()).unwrap();
    let out = WorkerOutcome { resumed, session_kept: h.test_read("kept", |host| host.session(1).is_some()).unwrap(), lane: card.lane, note: card.note.map(|n| n.replace(&p.dir.display().to_string(), "<dir>").replace(&format!("card-{id}"), "card-N")), prompts: fake.prompts() };
    drop(actor);
    out
}

/// Card #558: a worker whose brief already went out is NEVER resumed, by the app or by the daemon, however many launches; a worker whose
/// brief truly never went out is resumed by both, once.
#[test]
fn a_worker_whose_brief_went_out_is_never_resumed_by_the_app_or_the_daemon() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for (door, brief) in [Door::App, Door::Daemon].into_iter().flat_map(|d| [Brief::SentAndTranscriptCut, Brief::TranscriptNotLoaded].map(move |b| (d, b))) {
        let out = worker_scenario(door, brief, 2);
        assert_eq!(out.resumed, Vec::<u64>::new(), "{door:?} {brief:?}: the worker was not resumed");
        assert!(out.session_kept, "{door:?} {brief:?}: the session was left alone");
        assert_eq!(out.lane, "needs_you", "{door:?} {brief:?}: the card was left alone");
        assert_eq!(out.note, None, "{door:?} {brief:?}");
        assert_eq!(out.prompts, "", "{door:?} {brief:?}: nobody was sent a brief");
    }
}

#[test]
fn the_app_and_the_daemon_resume_a_worker_whose_brief_never_went_out_the_same_way() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let app = worker_scenario(Door::App, Brief::NeverSent, 1);
    let daemon = worker_scenario(Door::Daemon, Brief::NeverSent, 1);
    assert_eq!(app.resumed, [1], "the worker was resumed once");
    assert!(!app.session_kept && app.lane == "inbox", "resumed: the worktree could not be made, the spawn was undone: {app:?}");
    assert!(app.note.as_deref().is_some_and(|n| n.contains("worker could not start")), "{app:?}");
    assert_eq!(app, daemon, "the daemon reaches the app's state");
    assert_eq!(worker_scenario(Door::Daemon, Brief::NeverSent, 2), daemon, "a second launch resume changes nothing");
}

/// An idle worker of a card in building, whose brief went out, hears that Moe restarted; once.
fn nudge_scenario(door: Door, launches: usize) -> String {
    let fake = Fake::start("moe-562-nudge");
    let p = Project::new("nudge");
    let id = p.card("building");
    let key = "w-562-nudge";
    moe_host::store::with("test: lease", |db| db.lease(id, key, None, None, Duration::from_secs(600))).unwrap();
    let mut host = door.host();
    host.put_card_in_cache(&moe_host::store::with("test: card", |db| db.card(id)).unwrap());
    let mut w = connected(1, key, "worker", Some(id), &fake);
    w.t.push_user("the brief".into(), vec![]);
    w.t.items.push(moe_core::Item::Agent { text: "on it".into(), images: vec![] });
    w.t.usage.turns = 2;
    host.sessions.push(w);
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    for _ in 0..launches {
        h.post_named("resume", Host::resume_on_launch);
        barrier(&h);
    }
    wait_idle(&h, &mut changes, 1);
    barrier(&h);
    let out = fake.prompts();
    drop(actor);
    out
}

#[test]
fn the_app_and_the_daemon_tell_an_idle_worker_that_moe_restarted_once() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (app, daemon) = (nudge_scenario(Door::App, 1), nudge_scenario(Door::Daemon, 1));
    assert_eq!(app.lines().count(), 1, "{app}");
    assert!(app.contains("Moe restarted"), "{app}");
    assert_eq!(app, daemon);
    assert_eq!(nudge_scenario(Door::App, 2), app, "a second launch resume tells nobody again");
}

/// A council that never ended is handed to the user, with one note.
#[test]
fn an_interrupted_council_is_noted_once_in_the_app_and_the_daemon() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut states = vec![];
    for (door, launches) in [(Door::App, 1), (Door::Daemon, 1), (Door::App, 2)] {
        let p = Project::new("council");
        let id = p.card("building");
        moe_host::store::log_card("test: council", id, "council", moe_host::orchestra::resume::COUNCIL_PENDING);
        let actor = HostActor::start(door.host());
        let h = actor.handle();
        for _ in 0..launches {
            h.post_named("resume", Host::resume_on_launch);
            barrier(&h);
        }
        states.push(p.state(id));
        drop(actor);
    }
    assert!(states[0].1.iter().any(|(k, t)| k == "note" && t.contains("council interrupted")), "{:?}", states[0]);
    assert_eq!(states[0], states[1], "the daemon reaches the app's state");
    assert_eq!(states[0], states[2], "a second launch resume adds nothing");
}

/// The rollout switch: a daemon with `daemon-done-effects` at 0 resumes nothing at launch (and keeps the chance for a later call).
#[test]
fn the_rollout_setting_stops_a_daemons_launch_resume() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    moe_host::store::set_setting("test: flag", "daemon-done-effects", "0");
    let p = Project::new("flag");
    let id = p.card("validating");
    let actor = HostActor::start(Door::Daemon.host());
    let h = actor.handle();
    h.test_call("cache", move |host| host.put_card_in_cache(&moe_host::store::with("test: card", |db| db.card(id)).unwrap())).unwrap();
    h.post_named("resume", Host::resume_on_launch);
    barrier(&h);
    moe_host::store::set_setting("test: flag reset", "daemon-done-effects", "");
    assert_eq!((p.gate_runs(), p.state(id).0.as_str()), (0, "validating"), "nothing was resumed");
}
