//! Card #534 (ADR 0051, 0052, 0055): the end of a turn runs whole on the Host actor, so a Host with no shell takes a card from the inbox to a
//! worker that has done a turn. The connect is the real one; only the agent is fake (`Host::agent_command`, behind `test-support`), a shell script
//! that speaks ACP over stdio. The store is the in-memory one (`test_db.rs`); the repo, the worktree and the agent's files are temporary. A test
//! waits on the actor (`barrier`, the Host's own changes) and on the agent's pipes, with a timeout, never with a sleep.
// The fake agent (or gh) is a /bin/sh script: unix only.
#![cfg(unix)]

use futures::StreamExt as _;
use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{AgentCommand, Change, Host};
use moe_host::orchestra::project_key;
use moe_host::orchestra::spawn::SpawnRequest;
use moe_host::session::{PendingMessage, Session};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn git(d: &Path, args: &[&str]) {
    let out = std::process::Command::new("git").current_dir(d).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A repo on `main` with one commit, that Moe knows as a project with `main` as its base branch.
fn project(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moe-534-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("a"), "a").unwrap();
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "a"]);
    moe_host::orchestra::set_base_branch(&d, "main");
    moe_host::store::flush();
    d
}

/// An inbox card with its consequences report on file (so the gate does not depend on the claude CLI being installed).
fn inbox_card(project: &Path, title: &str) -> moe_db::Card {
    let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: project_key(project), title: title.into(), spec: "do it".into(), ..Default::default() })).expect("card added");
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).expect("report stored");
    card
}

fn barrier(h: &HostHandle) {
    h.test_read("barrier", |_| ()).expect("the actor answers");
}

/// Runs `f` on its own thread and gives up on it after `secs`: a pipe nobody opens fails the test instead of hanging it.
fn within<T: Send + 'static>(secs: u64, what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("moe-test-pipe".into()).spawn(move || drop(tx.send(f()))).unwrap();
    rx.recv_timeout(Duration::from_secs(secs)).unwrap_or_else(|_| panic!("timed out: {what}"))
}

/// Waits for the next change of the Host, or fails after a timeout.
fn next_change(changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>, what: &str) {
    let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
        smol::Timer::after(Duration::from_secs(30)).await;
        None
    }));
    assert!(next.is_some(), "timed out: {what}");
}

/// A fake agent that opens a session, writes
/// the prompt it gets to `prompt.txt`, tells the test it saw it (`seen.fifo`), holds the turn until the test says go (`go.fifo`), then ends it.
struct GatedAgent {
    dir: moe_tmp::TempPath,
}

impl GatedAgent {
    fn new(name: &str) -> Self {
        let dir = moe_tmp::TempPath::new(name, "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for fifo in ["seen.fifo", "go.fifo"] {
            assert!(std::process::Command::new("mkfifo").arg(dir.join(fifo)).status().unwrap().success());
        }
        let d = dir.display();
        let script = format!(
            r#"read l; echo '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1}}}}'
read l; echo '{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"s1"}}}}'
read l
echo "$l" > "{d}/prompt.txt"
echo seen > "{d}/seen.fifo"
read x < "{d}/go.fifo"
echo '{{"jsonrpc":"2.0","id":3,"result":{{"stopReason":"end_turn"}}}}'
while read l; do :; done"#
        );
        std::fs::write(dir.join("agent.sh"), script).unwrap();
        Self { dir }
    }

    fn command(&self) -> AgentCommand {
        AgentCommand { bin: "/bin/sh".into(), args: vec![self.dir.join("agent.sh").display().to_string()] }
    }

    /// Blocks until the agent has the prompt (what it got is in `prompt.txt`).
    fn wait_seen(&self) -> String {
        let (seen, prompt) = (self.dir.join("seen.fifo"), self.dir.join("prompt.txt"));
        within(30, "the agent never got the brief", move || {
            std::fs::read_to_string(seen).unwrap();
            std::fs::read_to_string(prompt).unwrap()
        })
    }

    /// Lets the agent end its turn.
    fn go(&self) {
        let go = self.dir.join("go.fifo");
        within(30, "the agent is not waiting for go", move || std::fs::write(go, "go\n").unwrap());
    }
}

impl Drop for GatedAgent {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The daemon's rehearsal (#487): a Host with no shell takes a card from the inbox to a worker whose agent got the brief, ended its turn and
/// renewed the card's lease. The connect is the real one, the agent is fake.
#[test]
fn a_host_with_no_shell_takes_a_card_from_the_inbox_to_a_worker_that_ended_a_turn() {
    let p = project("inbox");
    let agent = GatedAgent::new("moe-534-agent");
    let card = inbox_card(&p, "the card");
    let id = card.id;
    let mut host = Host::new();
    host.agent_command = Some(agent.command());
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(move |host| host.put_card_in_cache(&card));
    let req = SpawnRequest { project: p.clone(), card: id, brief: "make it so".into(), acknowledged: false, agent: None, model: None, from: None, free: None, queue: None, contract: None };
    let rx = h.test_call("spawn", move |host| host.spawn_worker(req)).unwrap();
    let reply = futures::executor::block_on(rx).expect("the Host answers").expect("the spawn went through");
    let epoch = serde_json::from_str::<serde_json::Value>(&reply).unwrap()["epoch"].as_i64().unwrap();

    // The brief reaches the agent through the real connect: the session connected, and the Host itself sent what waited for it.
    let prompt = agent.wait_seen();
    assert!(prompt.contains("make it so"), "the brief is what the agent got: {prompt}");
    assert!(h.test_read("running", move |host| host.sessions.iter().any(|s| s.card_id == Some(id) && s.running)).unwrap(), "the turn is open while the agent holds it");

    // The lease is short now; the end of the turn must renew it to the full lease, and only the Host is there to do it.
    moe_host::store::flush();
    let short = moe_host::store::with("test: short lease", move |db| db.heartbeat(id, epoch, Duration::from_secs(60))).unwrap();
    assert!(short, "the card is leased at the epoch the spawn answered");
    let before = moe_host::store::with("test: card", move |db| db.card(id)).unwrap().lease_until.expect("leased");
    agent.go();
    loop {
        if h.test_read("take", |host| host.take_done().board_dirty).unwrap() && h.test_read("idle", move |host| host.sessions.iter().any(|s| s.card_id == Some(id) && !s.running && s.turn_started.is_none())).unwrap() {
            // `board_dirty` is parked by the spawn too: the lease only counts once it moved.
            moe_host::store::flush();
            let now = moe_host::store::with("test: card", move |db| db.card(id)).unwrap();
            if now.lease_until.is_some_and(|u| u > before + 20 * 60) {
                assert_eq!(now.lane, "building", "the card stays in building");
                break;
            }
        }
        next_change(&mut changes, "the turn end of the worker never renewed the lease");
    }
    // Nothing stays queued, nothing is held back.
    let (queued, buffered) = h.test_read("queues", move |host| host.sessions.iter().find(|s| s.card_id == Some(id)).map(|s| (s.queued.len(), s.queue.len())).unwrap()).unwrap();
    assert_eq!((queued, buffered), (0, 0));
}

/// A session already connected to a fake agent that answers every prompt at once (an `end_turn`), and keeps what it was sent in `prompts.txt`.
struct Echo {
    dir: moe_tmp::TempPath,
    client: std::sync::Arc<moe_acp::Client>,
    acp: String,
    _events: futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>,
}

impl Echo {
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
        let client = moe_acp::Client::spawn_command_with_env("/bin/sh", &[file.display().to_string()], &dir, tx, &[]).unwrap();
        let (acp, _) = futures::executor::block_on(client.open_session(&dir, vec![], serde_json::json!({}))).unwrap();
        Self { dir, client, acp, _events: events }
    }

    fn prompts(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("prompts.txt")).unwrap_or_default().lines().map(str::to_string).collect()
    }
}

impl Drop for Echo {
    fn drop(&mut self) {
        self.client.terminate();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// ADR 0038, across the turn-end handover: the messages queued behind a running turn leave the queue in order and each exactly once, however many
/// things ask for the queue at the same time (the turn end, a connect landing, a wake, a queue action), and the stored `pending_queues` follows.
#[test]
fn queued_messages_leave_in_order_and_exactly_once_across_the_turn_end() {
    let echo = Echo::start("moe-534-queue");
    let mut s = Session::new(1, AgentKind::Claude, echo.dir.to_path_buf(), Level::Off);
    s.key = "q-534".into();
    s.client = Some(echo.client.clone());
    s.acp_id = Some(echo.acp.clone());
    let actor = HostActor::start({
        let mut h = Host::new();
        h.sessions.push(s);
        h
    });
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    // Three held messages and a first one in flight: the idle session takes the oldest, each turn end takes the next.
    h.post(|host| {
        for text in ["one", "two", "three"] {
            host.edit(1, moe_host::edit::SessionEdit::Enqueue { message: PendingMessage::new(text.into(), vec![], None), place: moe_host::edit::Place::Back });
        }
        host.persist_pending();
        // Everyone who may ask for the queue asks at once; the first takes "one", the others find a turn in flight and take nothing.
        host.send_queued(1);
        host.send_queued(1);
        host.send_queued(1);
    });
    loop {
        let done = h.test_read("state", |host| host.session(1).is_some_and(|s| s.queued.is_empty() && !s.running && s.turn_started.is_none())).unwrap();
        if done && echo.prompts().len() == 3 {
            break;
        }
        next_change(&mut changes, "the queued messages never all went out");
    }
    barrier(&h);
    let sent = echo.prompts();
    assert_eq!(sent.len(), 3, "each message exactly once: {sent:?}");
    for (line, text) in sent.iter().zip(["one", "two", "three"]) {
        assert!(line.contains(&format!("\"text\":\"{text}\"")), "in order: {sent:?}");
    }
    // A queue that is empty stays empty: asking again sends nothing.
    h.post(|host| {
        host.send_queued(1);
        host.send_queued(1);
    });
    barrier(&h);
    assert_eq!(echo.prompts().len(), 3, "nothing is sent twice");
    // The stored queues are what the Host holds: nothing left to deliver after a restart.
    moe_host::store::flush();
    let stored = moe_host::store::setting("pending_queues");
    assert!(stored.as_deref().is_none_or(|t| !t.contains("one") && !t.contains("two") && !t.contains("three")), "pending_queues was cleared: {stored:?}");
}

/// The reviewer starts on the Host too (the daemon spawns reviewers with no window): a session for the card's worktree, in the role of a reviewer,
/// with its brief held for the agent.
#[test]
fn the_host_starts_a_reviewer_for_a_card_with_no_shell() {
    let p = project("review");
    let card = inbox_card(&p, "to review");
    let id = card.id;
    let dir = p.join("wt");
    std::fs::create_dir_all(&dir).unwrap();
    let mut card = card;
    card.worktree = Some(dir.display().to_string());
    card.lane = "validating".into();
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    h.post(move |host| {
        host.put_card_in_cache(&card);
        host.spawn_reviewer(&card);
    });
    barrier(&h);
    let (role, card_id, held) = h.test_read("reviewer", |host| host.sessions.iter().find(|s| s.role == "reviewer").map(|s| (s.role.clone(), s.card_id, !s.queue.is_empty() || s.connecting))).unwrap().expect("a reviewer session exists");
    assert_eq!((role.as_str(), card_id), ("reviewer", Some(id)));
    assert!(held, "its brief waits for the agent to connect");
    assert!(h.snapshot().sessions.iter().any(|s| s.card_id == Some(id)), "published in the snapshot");
    // A card with no worktree to read goes straight to ready.
    let bare = inbox_card(&p, "no worktree");
    let bid = bare.id;
    h.post(move |host| {
        host.put_card_in_cache(&bare);
        host.spawn_reviewer(&bare);
    });
    barrier(&h);
    let moved = h.test_read("moves", |host| host.take_done().card_moves.iter().any(|m| m.card.lane == "ready")).unwrap();
    assert!(moved, "{bid} went to ready");
}

/// Card #839 (ADR 0119): with `fast_lane = true` in the project's `.moe/worktree.toml`, a card whose branch adds a one-line change goes to
/// ready without a reviewer; a big change still gets one.
#[test]
fn a_small_diff_in_a_fast_lane_project_skips_the_reviewer() {
    let p = project("fast-lane");
    std::fs::create_dir_all(p.join(".moe")).unwrap();
    std::fs::write(p.join(".moe/worktree.toml"), "fast_lane = true\n").unwrap();
    let worktree = |name: &str, lines: usize| {
        let dir = p.join(name);
        git(&p, &["worktree", "add", "-q", "-b", name, dir.to_str().unwrap(), "main"]);
        std::fs::write(dir.join("a"), "a\n".repeat(lines)).unwrap();
        git(&dir, &["commit", "-qam", "change"]);
        dir
    };
    let mut small = inbox_card(&p, "small");
    small.worktree = Some(worktree("small", 1).display().to_string());
    small.lane = "validating".into();
    let mut big = inbox_card(&p, "big");
    big.worktree = Some(worktree("big", 200).display().to_string());
    big.lane = "validating".into();
    let (sid, bid) = (small.id, big.id);
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    h.post(move |host| {
        host.put_card_in_cache(&small);
        host.spawn_reviewer(&small);
        host.put_card_in_cache(&big);
        host.spawn_reviewer(&big);
    });
    barrier(&h);
    let moves = h.test_read("moves", |host| host.take_done().card_moves.iter().map(|m| (m.card.id, m.card.lane.clone())).collect::<Vec<_>>()).unwrap();
    assert!(moves.contains(&(sid, "ready".into())), "the small card went to ready: {moves:?}");
    let reviewed = h.test_read("reviewers", |host| host.sessions.iter().filter(|s| s.role == "reviewer").filter_map(|s| s.card_id).collect::<Vec<_>>()).unwrap();
    assert_eq!(reviewed, vec![bid], "only the big card gets a reviewer");
}
