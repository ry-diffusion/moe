//! Card #533 (ADR 0051, 0052, 0055): `spawn_worker` runs whole on the Host actor with no shell. The Host opens the worker's session (it shows
//! in the snapshot's session list), leases the card, builds the worktree and writes the brief in the session (buffered until its agent connects). The
//! store is the in-memory one (`test_db.rs`); the repo and the data dir are temporary. The test waits for the actor with `barrier` and on the
//! Host's own changes, never with a sleep.

use futures::StreamExt as _;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::orchestra::project_key;
use moe_host::orchestra::spawn::SpawnRequest;
use std::path::{Path, PathBuf};

fn git(d: &Path, args: &[&str]) {
    let out = std::process::Command::new("git").current_dir(d).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A repo on `main` with one commit, that Moe knows as a project with `main` as its base branch.
fn project(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moe-533-spawn-{tag}-{}", std::process::id()));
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

fn request(project: &Path, card: i64) -> SpawnRequest {
    SpawnRequest { project: project.to_path_buf(), card, brief: "make it so".into(), acknowledged: false, agent: None, model: None, from: None, free: None, queue: None, contract: None }
}

fn barrier(h: &HostHandle) {
    h.test_read("barrier", |_| ()).expect("the actor answers");
}

#[test]
fn the_host_spawns_a_worker_for_a_card_with_no_shell() {
    let p = project("go");
    let card = inbox_card(&p, "the card");
    let id = card.id;
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(move |host| host.put_card_in_cache(&card));
    let req = request(&p, id);
    let rx = h.test_call("spawn", move |host| host.spawn_worker(req)).unwrap();
    let reply = futures::executor::block_on(rx).expect("the Host answers").expect("the spawn went through");
    let json: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(json["card"], id);
    assert_eq!(json["branch"], format!("moe/{}", moe_host::store::code_of(id)), "a new card's branch has its code");
    assert_eq!(json["epoch"], 1, "the lease is the card's first");
    // The worker's session is in the Host's list (the sidebar reads it from the snapshot), a worker on its card, named after it.
    let key = json["session_id"].as_str().unwrap().to_string();
    let (role, card_id, title) = h.test_read("session", move |host| host.sessions.iter().find(|s| s.key == key).map(|s| (s.role.clone(), s.card_id, s.title.clone()))).unwrap().expect("the session exists");
    assert_eq!((role.as_str(), card_id, title.as_str()), ("worker", Some(id), &format!("{id_code} the card", id_code = moe_host::store::code_of(id)) as &str));
    assert!(h.snapshot().sessions.iter().any(|s| s.card_id == Some(id)), "published in the snapshot");
    // The card is leased to it, and its brief is in the session's transcript (no agent is connected, so the prompt is buffered) once the worktree is made.
    moe_host::store::flush();
    let leased = moe_host::store::with("test: card", move |db| db.card(id)).unwrap();
    assert_eq!((leased.lane.as_str(), leased.lease_epoch), ("building", 1));
    loop {
        let rows = h.test_read("rows", move |host| host.sessions.iter().find(|s| s.card_id == Some(id)).map(|s| s.t.items.len())).unwrap().unwrap_or(0);
        if rows > 0 {
            break;
        }
        let Some(_) = futures::executor::block_on(changes.next()) else { panic!("the Host stopped before the brief was held") };
    }
    assert!(moe_host::orchestra::worktree_dir(&p, id).join("a").exists(), "the worktree is checked out");
}

/// Card #1123: a card that already has a branch goes on in it, whatever its name, with the commits it holds.
#[test]
fn a_card_from_before_the_codes_keeps_its_branch() {
    let p = project("old");
    let id = inbox_card(&p, "half done").id;
    let old = format!("moe/card-{id}");
    git(&p, &["checkout", "-qb", &old]);
    std::fs::write(p.join("kept"), "work").unwrap();
    git(&p, &["add", "."]);
    git(&p, &["commit", "-qm", "work"]);
    git(&p, &["checkout", "-q", "main"]);
    let card = moe_host::store::with("test: an old lease", |db| {
        db.lease(id, "gone", Some(&old), None, std::time::Duration::from_secs(60))?;
        db.move_card(id, "inbox", None, None)
    })
    .unwrap();
    assert_eq!(moe_host::orchestra::worktree::card_branch(&card), old);
    let (dir, created) = moe_host::orchestra::worktree::ensure_worktree(&p, id, &old, "main").unwrap();
    assert!(created && dir.join("kept").exists(), "the checkout is the old branch's");
}

#[test]
fn a_second_spawn_for_the_same_card_never_doubles_the_worker() {
    let p = project("twice");
    let card = inbox_card(&p, "once only");
    let id = card.id;
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    h.post(move |host| host.put_card_in_cache(&card));
    let (a, b) = (request(&p, id), request(&p, id));
    // Both asked in the same breath, before the lease of the first has landed: the cache already shows the holder.
    let (first, second) = h.test_call("spawn twice", move |host| (host.spawn_worker(a), host.spawn_worker(b))).unwrap();
    let second = futures::executor::block_on(second).unwrap();
    assert!(second.is_err_and(|e| e.contains("already has a worker session") || e.contains("lane")), "refused");
    assert!(futures::executor::block_on(first).unwrap().is_ok());
    barrier(&h);
    assert_eq!(h.test_read("workers", move |host| host.sessions.iter().filter(|s| s.card_id == Some(id)).count()).unwrap(), 1, "one worker session for the card");
}

#[test]
fn a_worker_cannot_spawn_workers() {
    let p = project("depth");
    let card = inbox_card(&p, "no depth");
    let id = card.id;
    let mut host = Host::new();
    let worker = host.insert_session(moe_acp::AgentKind::Claude, p.clone(), None, None, moe_core::Level::Off, "default");
    host.session_mut(worker).unwrap().role = "worker".into();
    let actor = HostActor::start(host);
    let h = actor.handle();
    h.post(move |host| host.put_card_in_cache(&card));
    let req = SpawnRequest { from: Some(worker), ..request(&p, id) };
    let rx = h.test_call("spawn", move |host| host.spawn_worker(req)).unwrap();
    assert!(futures::executor::block_on(rx).unwrap().is_err_and(|e| e.contains("spawn depth is 1")));
}
