//! MOE-1180: while an integrate tests its merge, the base branch is still the last commit a gate confirmed. Whoever starts from it or merges
//! it meanwhile (a new worktree, a spawn that moves a branch without commits, a worker's own `git merge`) gets that commit; the branch moves
//! only when the gate passes. The gate is held on a channel, so each check provably runs in the middle of the integrate.
// The fake agent is a /bin/sh script: unix only.
#![cfg(unix)]

use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{AgentCommand, Host};
use moe_host::orchestra::spawn::SpawnRequest;
use moe_host::orchestra::state::DiffRevision;
use moe_host::orchestra::{AdrCaller, ensure_worktree, hold, project_key, record_adr};

fn git(d: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git").current_dir(d).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(d: &Path, file: &str) {
    std::fs::write(d.join(file), file).unwrap();
    git(d, &["add", "."]);
    git(d, &["commit", "-qm", file]);
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn add_card(d: &Path, title: &str, branch: Option<&str>, stage: &'static str) -> moe_db::Card {
    let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: project_key(d), title: title.into(), spec: "do it".into(), ..Default::default() })).unwrap();
    let mut card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    card.branch = branch.map(String::from);
    let rev = branch.map_or_else(|| moe_host::orchestra::consequences::spec_key(&card), |b| DiffRevision::for_branches(d, "trunk", b).unwrap().key());
    let json = serde_json::to_string(&moe_core::consequences::Report { sensitive: Some(false), ..Default::default() }).unwrap();
    moe_host::store::with("test: report", move |db| db.set_consequences(id, stage, &rev, &json)).unwrap();
    card
}

/// An integrate of `feat` (it adds `provisional`) into `trunk`, stopped in its gate.
struct MidGate {
    d: moe_tmp::TempPath,
    /// Where `trunk` was when the integrate started.
    base: String,
    actor: HostActor,
    verdict: Sender<bool>,
}

impl MidGate {
    fn start(tag: &str, batch: bool, before: impl FnOnce(&Path)) -> Self {
        let d = moe_tmp::TempPath::new(&format!("moe-1180-{tag}"), "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // Not main nor develop: any base branch works the same.
        git(&d, &["init", "-q", "-b", "trunk"]);
        for (k, v) in [("user.name", "t"), ("user.email", "t@example.invalid"), ("commit.gpgsign", "false")] {
            git(&d, &["config", k, v]);
        }
        commit(&d, "first");
        moe_host::orchestra::set_base_branch(&d, "trunk");
        moe_host::store::flush();
        before(&d);
        commit(&d, "confirmed");
        git(&d, &["switch", "-qc", "feat"]);
        commit(&d, "provisional");
        git(&d, &["switch", "-q", "trunk"]);
        let base = git(&d, &["rev-parse", "trunk"]);
        let mut card = add_card(&d, "ready", Some("feat"), "diff");
        card.lane = "ready".into();

        let mut host = Host::new();
        // An agent that opens a session and takes prompts without ending the turn.
        let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read l; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
while read l; do :; done"#;
        host.agent_command = Some(AgentCommand { bin: "/bin/sh".into(), args: vec!["-c".into(), script.into()] });
        let actor = HostActor::start(host);
        let ((in_gate, entered), (verdict, wait)) = (channel::<()>(), channel::<bool>());
        let gate = {
            let wait: Mutex<Receiver<bool>> = Mutex::new(wait);
            move |_: &Path| {
                in_gate.send(()).unwrap();
                (wait.lock().unwrap().recv().unwrap(), "gate output".to_string())
            }
        };
        let (project, revision) = (d.to_path_buf(), DiffRevision::for_branches(&d, "trunk", "feat").unwrap());
        let started = actor.handle().test_call("integrate", move |host| {
            let id = card.id;
            host.put_card_in_cache(&card);
            host.consequences.resolved.insert(id, revision);
            if batch {
                host.integrate_batch_start(id, &[], &project, 4, Some(Arc::new(gate))).is_some()
            } else {
                host.integrate_start_with(id, &project, Box::new(move |job| Box::pin(job.run_with(gate)))).is_ok()
            }
        });
        assert!(started.unwrap(), "the integrate started");
        entered.recv_timeout(Duration::from_secs(60)).expect("the gate runs");
        assert!(d.join("provisional").exists(), "the gate tests the merge");
        Self { d, base, actor, verdict }
    }

    fn h(&self) -> HostHandle {
        self.actor.handle()
    }

    /// Lets the gate end and waits for the Host to apply it.
    fn end(&self, passed: bool) {
        self.verdict.send(passed).unwrap();
        until("the integrate ended", || self.h().snapshot().integrating.is_none());
    }

    fn trunk(&self) -> String {
        git(&self.d, &["rev-parse", "trunk"])
    }
}

/// One card and a batch, a gate that passes and one that fails.
#[test]
fn a_worktree_and_a_merge_during_an_integrate_get_the_confirmed_base() {
    for (batch, passes) in [(false, true), (false, false), (true, true), (true, false)] {
        let tag = format!("read-{batch}-{passes}");
        let mut worker = None;
        let m = MidGate::start(&tag, batch, |d| {
            let (wt, _) = ensure_worktree(d, 118_001, "moe/worker", "trunk").unwrap();
            commit(&wt, "work");
            worker = Some(wt);
        });
        let worker = worker.unwrap();
        assert_eq!(m.trunk(), m.base, "{tag}: the branch did not move");
        // A new card's worktree.
        let (fresh, created) = ensure_worktree(&m.d, 118_002, "moe/fresh", "trunk").unwrap();
        assert!(created);
        assert_eq!(git(&fresh, &["rev-parse", "HEAD"]), m.base, "{tag}");
        // The real case: a worker merges the base on its own.
        git(&worker, &["merge", "-q", "--no-edit", "trunk"]);
        assert!(worker.join("confirmed").exists() && !worker.join("provisional").exists(), "{tag}");
        // Who asks what is checked out hears the base branch, not a commit.
        assert_eq!((hold::attached(&m.d), hold::checked_out(&m.d).as_deref(), moe_host::session::git_branch(&m.d).as_deref()), (None, Some("trunk"), Some("trunk")), "{tag}");

        m.end(passes);
        assert_eq!(hold::attached(&m.d).as_deref(), Some("trunk"), "{tag}: the checkout is back on its branch");
        assert_eq!(git(&m.d, &["status", "--porcelain"]), "", "{tag}");
        assert_eq!(m.d.join("provisional").exists(), passes, "{tag}");
        if passes {
            assert_eq!(git(&m.d, &["rev-parse", "trunk^1", "trunk^2"]), format!("{}\n{}", m.base, git(&m.d, &["rev-parse", "feat"])), "{tag}: the branch moved to the merge");
        } else {
            assert_eq!(m.trunk(), m.base, "{tag}: the branch never moved");
        }
        git(&worker, &["merge", "-q", "--no-edit", "trunk"]);
        assert_eq!(worker.join("provisional").exists(), passes, "{tag}: the next merge gets what the gate confirmed");
        for wt in [&fresh, &worker] {
            git(&m.d, &["worktree", "remove", "--force", &wt.display().to_string()]);
        }
    }
}

/// What happened to MOE-1165: a card whose branch has no commits is spawned again during an integrate, and moves to the current base.
#[test]
fn a_spawn_without_commits_during_an_integrate_moves_to_the_confirmed_base() {
    let mut found = None;
    let m = MidGate::start("spawn", false, |d| {
        let card = add_card(d, "worker", None, "spec");
        let (wt, _) = ensure_worktree(d, card.id, &format!("moe/{}", card.code()), "trunk").unwrap();
        found = Some((card, wt));
    });
    let (card, wt) = found.unwrap();
    let id = card.id;
    assert_ne!(git(&wt, &["rev-parse", "HEAD"]), m.base, "it sits on an older base");
    let request = SpawnRequest { project: m.d.to_path_buf(), card: id, brief: "make it so".into(), acknowledged: false, agent: None, model: None, from: None, free: None, queue: None, contract: None };
    let reply = m.h().test_call("spawn", move |host| {
        host.put_card_in_cache(&card);
        host.spawn_worker(request)
    });
    futures::executor::block_on(reply.unwrap()).expect("answers").expect("spawned");
    until("the branch moved to the base", || {
        moe_host::store::flush();
        moe_host::store::with("test: events", move |db| db.events(id)).unwrap().iter().any(|e| e.text.contains("had no commits of its own: moved"))
    });
    assert_eq!(git(&wt, &["rev-parse", "HEAD"]), m.base);
    m.end(true);
    assert_ne!(m.trunk(), m.base);
    git(&m.d, &["worktree", "remove", "--force", &wt.display().to_string()]);
}

/// The orchestrator's ADR asked for during the gate is written, waits for the integrate and is committed on the base branch, however it ends.
#[test]
fn an_adr_asked_during_the_gate_waits_and_lands_on_the_base_branch() {
    for passes in [true, false] {
        let m = MidGate::start(&format!("adr-{passes}"), false, |_| {});
        let asked = serde_json::json!({"title": "Wait for the gate", "decision": "Wait."});
        let adr = record_adr(&m.d, Some("trunk"), &AdrCaller::Orchestrator, None, &asked).expect("not refused while the checkout is held");
        let (project, commit) = (m.d.to_path_buf(), adr.commit.expect("Moe commits it"));
        assert!(m.h().test_call("adr", move |host| host.adr_written(project, None, commit)).unwrap(), "it waits");
        assert_eq!(m.trunk(), m.base);
        m.end(passes);
        until("the ADR is committed", || git(&m.d, &["log", "-1", "--format=%s", "trunk"]).starts_with("docs(adr): "));
        assert_eq!(git(&m.d, &["ls-tree", "--name-only", "trunk", "provisional"]).is_empty(), !passes);
        until("the commit finished", || git(&m.d, &["status", "--porcelain"]).is_empty());
    }
}
