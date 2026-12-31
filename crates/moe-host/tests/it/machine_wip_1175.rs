//! Card MOE-1175: the worker limit is of each machine. A card takes a slot on the machine of its project's environment, so projects on two
//! machines never compete and projects on one do, for `spawn_worker`, the start queue and Autopilot; the project's own limit still holds, and
//! 0 turns a machine's limit off. Every test uses machines of its own, because the settings are shared by the tests of this binary.

use std::path::{Path, PathBuf};

use futures::StreamExt as _;
use moe_db::Card;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::orchestra::queue::set_queue_enabled;
use moe_host::orchestra::spawn::SpawnRequest;
use moe_host::orchestra::{machine_waiting, project_key, set_environment, set_machine_limit, set_wip_limit};
use moe_host::store;

/// A folder that is a project on `machine`, with room for 3 workers of its own.
fn project(tag: &str, machine: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moe-1175-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    set_environment(&d, Some(machine));
    set_wip_limit(&d, 3);
    d
}

fn add(p: &Path, title: &str) -> i64 {
    let new = moe_db::NewCard { project: project_key(p), title: title.into(), spec: "do it".into(), ..Default::default() };
    store::with("test: add card", move |db| db.add_card(&new)).unwrap()
}

/// A card in `building` held by a worker.
fn building(p: &Path) -> i64 {
    let id = add(p, "running");
    store::with("test: lease", move |db| db.lease(id, &format!("w{id}"), Some("b"), Some("/nowhere"), std::time::Duration::from_secs(600))).unwrap();
    id
}

fn card(id: i64) -> Card {
    store::with("test: card", move |db| db.card(id)).unwrap()
}

/// A Host that has read the whole board.
fn host() -> Host {
    store::flush();
    let cards = store::with("test: cards", |db| db.cards(None)).unwrap();
    let mut h = Host::new();
    h.cards_by_id = std::sync::Arc::new(cards.iter().map(|c| (c.id, c.clone())).collect());
    h.cards_sorted = std::sync::Arc::new(cards);
    h
}

/// What `spawn_worker` would be refused with for `id`; None when it may start.
fn refused(p: &Path, id: i64) -> Option<String> {
    host().spawn_refusal(p, &card(id), None).err().map(|e| e.text)
}

#[test]
fn projects_on_two_machines_do_not_compete_and_on_one_they_do() {
    set_machine_limit("two-a", 1);
    set_machine_limit("two-b", 1);
    let (a, same, other) = (project("a", "two-a"), project("same", "two-a"), project("other", "two-b"));
    let (next, away) = (add(&same, "next"), add(&other, "away"));
    assert_eq!((refused(&same, next), refused(&other, away)), (None, None));
    let running = building(&a);
    assert_eq!(refused(&other, away), None, "the other machine has its slot");
    let said = refused(&same, next).expect("the machine is full");
    assert!(said.starts_with("WIP limit reached (two-a 1/1 workers"), "{said}");
    // The project moves to the machine with room, and its card may start.
    set_environment(&same, Some("two-b"));
    assert_eq!(refused(&same, next), None);
    set_environment(&same, Some("two-a"));
    store::with("test: done", move |db| db.move_card(running, "validating", None, None)).unwrap();
    assert_eq!(refused(&same, next), None, "a gate frees the slot");
}

#[test]
fn a_card_needs_a_slot_of_the_project_and_of_the_machine_and_zero_turns_the_machines_off() {
    let p = project("own", "own-box");
    set_machine_limit("own-box", 0);
    let next = add(&p, "next");
    building(&p);
    building(&p);
    assert_eq!(refused(&p, next), None, "no limit on the machine, 2 of 3 in the project");
    building(&p);
    let said = refused(&p, next).expect("the project is full");
    assert!(said.starts_with("WIP limit reached (workers 3/3 "), "the project's own limit holds with the machine's off: {said}");
    set_wip_limit(&p, 5);
    set_machine_limit("own-box", 3);
    let said = refused(&p, next).expect("the machine is full");
    assert!(said.contains("own-box 3/3"), "{said}");
}

#[test]
fn with_the_start_queue_on_a_full_machine_gives_a_place_in_line_and_says_which_machine() {
    let (a, p) = (project("queue-a", "queue-box"), project("queue-p", "queue-box"));
    set_machine_limit("queue-box", 1);
    set_queue_enabled(&p, true);
    building(&a);
    let next = add(&p, "next");
    let mut h = host();
    let rx = h.spawn_worker(SpawnRequest { project: p, card: next, brief: "go".into(), acknowledged: false, agent: None, model: None, from: None, free: None, queue: None, contract: None });
    let r: serde_json::Value = serde_json::from_str(&futures::executor::block_on(rx).unwrap().expect("never an error")).unwrap();
    assert_eq!((r["queued"].clone(), r["position"].clone()), (true.into(), 1.into()));
    assert!(r["message"].as_str().unwrap().contains("(queue-box 1/1)"), "{r}");
}

fn git(d: &Path, args: &[&str]) {
    let out = std::process::Command::new("git").current_dir(d).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A project Autopilot runs, with one card ready to start.
fn on_autopilot(tag: &str, machine: &str) -> (PathBuf, i64) {
    let d = project(tag, machine);
    std::fs::create_dir_all(d.join(".moe")).unwrap();
    std::fs::write(d.join(".moe/worktree.toml"), "min_free_gb = 0\n").unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "a"]);
    moe_host::orchestra::set_base_branch(&d, "main");
    store::set_setting("test: autopilot", &format!("autopilot:{}", project_key(&d)), "1");
    store::set_setting("test: queue", &format!("queue:{}", project_key(&d)), "1");
    let id = add(&d, tag);
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card(id)), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).unwrap();
    store::log_card("test: brief", id, "brief", "the brief");
    (d, id)
}

#[test]
fn one_autopilot_tick_fills_each_machine_only_to_its_limit() {
    set_machine_limit("tick-a", 1);
    set_machine_limit("tick-b", 1);
    let ((a1, one), (a2, two), (b, far)) = (on_autopilot("tick-1", "tick-a"), on_autopilot("tick-2", "tick-a"), on_autopilot("tick-3", "tick-b"));
    store::flush();
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(Host::autopilot_tick);
    let working = |h: &HostHandle, ids: Vec<i64>| h.test_read("workers", move |host| host.sessions.iter().filter(|s| s.card_id.is_some_and(|c| ids.contains(&c))).count()).unwrap();
    while working(&h, vec![one, two]) == 0 || working(&h, vec![far]) == 0 {
        assert!(futures::executor::block_on(changes.next()).is_some(), "the Host stopped before the workers started");
    }
    assert_eq!(working(&h, vec![one, two]), 1, "the two projects share one slot");
    assert_eq!((machine_waiting("tick-a"), machine_waiting("tick-b")), (1, 0), "the tick says who waits, and where");
    // Later tests of this binary do not find these projects on Autopilot.
    for p in [a1, a2, b] {
        store::set_setting("test: autopilot", &format!("autopilot:{}", project_key(&p)), "0");
    }
}

/// Card MOE-1233: the page's numbers are the ones the refusal is made of, and the project that moves takes its workers along; none stops.
#[test]
fn the_page_says_what_the_refusal_says_before_and_after_a_project_moves() {
    use moe_core::machines::{Hold, Machine, ProjectLoad};
    set_machine_limit("page-a", 2);
    set_machine_limit("page-b", 9);
    let (full, other) = (project("page-full", "page-a"), project("page-other", "page-a"));
    set_wip_limit(&full, 2);
    let running = [building(&full), building(&full)];
    let (own, theirs) = (add(&full, "own"), add(&other, "theirs"));
    let on = |machine: &str| {
        let mut h = host();
        h.projects = vec![full.clone(), other.clone()];
        h.projects_by_machine().remove(machine).unwrap_or_default()
    };
    let load = |p: &Path, n, limit| ProjectLoad { project: project_key(p), running: n, taken: n, limit, waiting: 0 };
    let here = on("page-a");
    assert_eq!(here, [load(&full, 2, 2), load(&other, 0, 3)]);
    let m = Machine { running: 2, limit: 2, projects: Some(&here), cpu_full: false };
    assert!(matches!(m.hold(&project_key(&full)), Some(Hold::Project { .. })));
    assert!(refused(&full, own).unwrap().contains("(workers 2/2"), "its own limit, looked at first");
    assert!(matches!(m.hold(&project_key(&other)), Some(Hold::Machine { .. })));
    assert!(refused(&other, theirs).unwrap().contains("page-a 2/2"));

    set_environment(&full, Some("page-b"));
    assert_eq!((on("page-a"), on("page-b")), (vec![load(&other, 0, 3)], vec![load(&full, 2, 2)]));
    assert!(running.iter().all(|id| card(*id).in_wip()), "no worker stops");
    assert_eq!(refused(&other, theirs), None, "and the place it left is free");
}

/// Card MOE-1233: read off the calm machine of the tests.
#[test]
fn this_computer_says_how_busy_it_is() {
    let u = moe_host::task_queue::usage();
    assert!(u.cpu <= 100 && !u.cpu_full && u.memory_total > 0 && u.memory_free <= u.memory_total, "{u:?}");
}
