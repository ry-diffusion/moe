//! Card #551 (from #534's harness) (ADR 0051, 0052, 0055): the end of a turn runs whole on the Host actor, so a Host with no shell takes a card from the inbox to a
//! worker that has done a turn. The connect is the real one; only the agent is fake (`Host::agent_command`, behind `test-support`), a shell script
//! that speaks ACP over stdio. The store is the in-memory one (`test_db.rs`); the repo, the worktree and the agent's files are temporary. A test
//! waits on the actor (`barrier`, the Host's own changes) and on the agent's pipes, with a timeout, never with a sleep.

use futures::StreamExt as _;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{AgentCommand, Change, Host};
use moe_host::orchestra::project_key;
use moe_host::orchestra::spawn::SpawnRequest;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn git(d: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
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
}

/// A repo on `main` with one commit, that Moe knows as a project with `main` as its base branch.
fn project(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moe-551-{tag}-{}", std::process::id()));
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
    let id = moe_host::store::with("test: add card", |db| {
        db.add_card(&moe_db::NewCard {
            project: project_key(project),
            title: title.into(),
            spec: "do it".into(),
            ..Default::default()
        })
    })
    .expect("card added");
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let (rev, json) = (
        moe_host::orchestra::consequences::spec_key(&card),
        serde_json::to_string(&moe_core::consequences::Report::default()).unwrap(),
    );
    moe_host::store::with("test: report", move |db| {
        db.set_consequences(id, "spec", &rev, &json)
    })
    .expect("report stored");
    card
}

fn barrier(h: &HostHandle) {
    h.test_read("barrier", |_| ()).expect("the actor answers");
}

/// Runs `f` on its own thread and gives up on it after `secs`: a pipe nobody opens fails the test instead of hanging it.
fn within<T: Send + 'static>(secs: u64, what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("moe-test-pipe".into())
        .spawn(move || drop(tx.send(f())))
        .unwrap();
    rx.recv_timeout(Duration::from_secs(secs))
        .unwrap_or_else(|_| panic!("timed out: {what}"))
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
            assert!(
                std::process::Command::new("mkfifo")
                    .arg(dir.join(fifo))
                    .status()
                    .unwrap()
                    .success()
            );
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
        AgentCommand {
            bin: "/bin/sh".into(),
            args: vec![self.dir.join("agent.sh").display().to_string()],
        }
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
    #[allow(dead_code)]
    fn go(&self) {
        let go = self.dir.join("go.fifo");
        within(30, "the agent is not waiting for go", move || {
            std::fs::write(go, "go\n").unwrap()
        });
    }
}

impl Drop for GatedAgent {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn spawning_an_acknowledged_needs_you_card_opens_the_turn_and_moves_it_to_building() {
    let p = project("ack");
    let agent = GatedAgent::new("moe-551-agent");
    let card = inbox_card(&p, "held card");
    let id = card.id;
    let mut host = Host::new();
    host.agent_command = Some(agent.command());
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    let mut high = moe_core::consequences::Report::default();
    high.axes[0].score = 4;
    let (rev, json) = (
        moe_host::orchestra::consequences::spec_key(&card),
        serde_json::to_string(&high).unwrap(),
    );
    moe_host::store::with("test: report", move |db| {
        db.set_consequences(id, "spec", &rev, &json)
    })
    .expect("report stored");
    h.post(move |host| host.put_card_in_cache(&card));
    // First the plain spawn: the gate holds the card in needs_you.
    let first = SpawnRequest {
        project: p.clone(),
        card: id,
        brief: "make it so".into(),
        acknowledged: false,
        agent: None,
        from: None,
        free: None,
    };
    let held = h
        .test_call("spawn", move |host| host.spawn_worker(first))
        .unwrap();
    futures::executor::block_on(held)
        .expect("answers")
        .expect("held");
    moe_host::store::flush();
    assert_eq!(
        moe_host::store::with("test: card", move |db| db.card(id))
            .unwrap()
            .lane,
        "needs_you"
    );
    let req = SpawnRequest {
        project: p.clone(),
        card: id,
        brief: "make it so".into(),
        acknowledged: true,
        agent: None,
        from: None,
        free: None,
    };
    let rx = h
        .test_call("spawn", move |host| host.spawn_worker(req))
        .unwrap();
    futures::executor::block_on(rx)
        .expect("answers")
        .expect("went through");
    let prompt = agent.wait_seen();
    assert!(prompt.contains("make it so"), "{prompt}");
    loop {
        moe_host::store::flush();
        let lane = moe_host::store::with("test: card", move |db| db.card(id))
            .unwrap()
            .lane;
        if lane == "building" {
            break;
        }
        next_change(&mut changes, &format!("the card stayed in {lane}"));
    }
    barrier(&h);
}
