//! Card #533 (ADR 0052, 0055): the Autopilot tick runs whole on the Host actor, with no shell. The tick reads the board, probes the project,
//! decides, and spawns the worker from the stored brief; a card the consequences gate holds stays held. The store is the in-memory one
//! (`test_db.rs`), the repo and the data dir are temporary, nothing is bundled or restarted. The test waits on the Host's own changes, never on
//! a sleep.

use futures::StreamExt as _;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{Change, Host};
use moe_host::orchestra::project_key;
use std::path::{Path, PathBuf};

/// The in-memory store and the Autopilot settings are shared by the tests of this binary, and a tick decides for every project that has
/// Autopilot on: one test at a time, so a Host never spawns for a card another test made.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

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

/// A repo on `main` that Moe knows (base branch `main`), with Autopilot on and a disk minimum any machine meets.
fn project(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moe-533-tick-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join(".moe")).unwrap();
    std::fs::write(d.join(".moe/worktree.toml"), "min_free_gb = 0\n").unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("a"), "a").unwrap();
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "a"]);
    moe_host::orchestra::set_base_branch(&d, "main");
    moe_host::store::set_setting(
        "test: autopilot",
        &format!("autopilot:{}", project_key(&d)),
        "1",
    );
    moe_host::store::flush();
    d
}

/// An inbox card with a stored brief and a consequences report on file (the gate never waits for the claude CLI).
fn card_with_brief(project: &Path, title: &str, report: &moe_core::consequences::Report) -> i64 {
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
        serde_json::to_string(report).unwrap(),
    );
    moe_host::store::with("test: report", move |db| {
        db.set_consequences(id, "spec", &rev, &json)
    })
    .expect("report stored");
    moe_host::store::log_card(
        "test: brief",
        id,
        "brief",
        "the stored brief, word for word",
    );
    moe_host::store::flush();
    id
}

fn start() -> (
    HostActor,
    HostHandle,
    futures::channel::mpsc::UnboundedReceiver<Change>,
) {
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    let changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    (actor, h, changes)
}

#[test]
fn the_tick_spawns_the_worker_from_the_stored_brief_with_no_shell() {
    let _one = one_at_a_time();
    let p = project("spawn");
    let id = card_with_brief(
        &p,
        "from the brief",
        &moe_core::consequences::Report::default(),
    );
    let (_actor, h, mut changes) = start();
    h.post(Host::autopilot_tick);
    // The worker's session appears in the Host's list on its own, and carries the stored brief once its worktree is made.
    let brief_seen = |h: &HostHandle| {
        h.test_read("rows", move |host| {
            host.sessions
                .iter()
                .find(|s| s.card_id == Some(id))
                .map(|s| format!("{:?}", s.t.items))
        })
        .unwrap()
    };
    loop {
        if brief_seen(&h).is_some_and(|rows| rows.contains("the stored brief, word for word")) {
            break;
        }
        let Some(_) = futures::executor::block_on(changes.next()) else {
            panic!("the Host stopped before the worker got its brief")
        };
    }
    let (role, key) = h
        .test_read("worker", move |host| {
            host.sessions
                .iter()
                .find(|s| s.card_id == Some(id))
                .map(|s| (s.role.clone(), s.key.clone()))
        })
        .unwrap()
        .unwrap();
    assert_eq!(role, "worker");
    moe_host::store::flush();
    let leased = moe_host::store::with("test: card", move |db| db.card(id)).unwrap();
    assert_eq!(
        (leased.lane.as_str(), leased.session_key.as_deref()),
        ("building", Some(key.as_str())),
        "the card is leased to that session"
    );
    assert!(
        h.snapshot().sessions.iter().any(|s| s.card_id == Some(id)),
        "the sidebar's snapshot has it"
    );
}

#[test]
fn a_high_card_the_gate_holds_is_held_and_no_worker_starts() {
    let _one = one_at_a_time();
    let p = project("held");
    let mut report = moe_core::consequences::Report {
        irreversible: true,
        ..Default::default()
    };
    report.axes[0].score = 4;
    let id = card_with_brief(&p, "risky", &report);
    let (_actor, h, mut changes) = start();
    h.post(Host::autopilot_tick);
    // The gate holds it: the card goes to needs_you (parked for the shell) and no session is made.
    loop {
        let Some(Change::Done) = futures::executor::block_on(changes.next()) else {
            continue;
        };
        let done = h.test_read("take", Host::take_done).unwrap();
        if let Some(m) = done.card_moves.iter().find(|m| m.card.id == id) {
            assert_eq!(m.card.lane, "needs_you");
            break;
        }
    }
    assert!(
        h.test_read("sessions", move |host| host
            .sessions
            .iter()
            .all(|s| s.card_id != Some(id)))
            .unwrap(),
        "no worker was started for a held card"
    );
}
