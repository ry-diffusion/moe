//! Card #535 (ADR 0055): `watch_pr` and the delivery of the check results are decided on the Host actor, on the live registry and sessions.
//! The store is the in-memory one (`test_db.rs`); the actor is waited on with `barrier`, never a sleep.

use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::actor::HostActor;
use moe_host::host::Host;
use moe_host::session::Session;
use serde_json::json;

fn host_with_session(key: &str) -> Host {
    let mut h = Host::new();
    let mut s = Session::new(1, AgentKind::Claude, ".".into(), Level::Off);
    s.key = key.into();
    h.sessions.push(s);
    h
}

#[test]
fn watch_pr_starts_lists_and_stops_through_the_actor() {
    let actor = HostActor::start(host_with_session("k-535"));
    let h = actor.handle();
    let ask = |args: serde_json::Value| futures::executor::block_on(h.call_async("test: watch_pr", move |host| host.watch_pr(1, &args))).expect("the actor answers");

    let started = ask(json!({"action": "start", "repo": "o/r", "pr": 7, "on_finish": "x"})).expect("registered");
    assert!(started.contains("watches o/r#7"), "{started}");
    let again = ask(json!({"repo": "o/r", "pr": 7})).expect("existing");
    assert!(again.contains("already watches"), "{again}");
    let list = ask(json!({"action": "list"})).expect("list");
    let id = serde_json::from_str::<serde_json::Value>(&list).unwrap()[0]["id"].as_str().unwrap().to_string();
    assert_eq!(ask(json!({"action": "stop", "id": id})).unwrap(), format!("Stopped watcher {id}"));
    assert_eq!(ask(json!({"action": "stop", "id": id})).unwrap_err(), "no such watcher for this owner");
    assert_eq!(ask(json!({"action": "nope"})).unwrap_err(), "action must be start, list, stop, pause, resume or renew (got nope)");
    let gone = futures::executor::block_on(h.call_async("test: gone", |host| host.watch_pr(99, &json!({})))).unwrap();
    assert_eq!(gone.unwrap_err(), "calling session is gone");
}

#[test]
fn a_finished_watch_is_delivered_once_and_an_orphan_is_dropped() {
    let actor = HostActor::start(host_with_session("k-535b"));
    let h = actor.handle();
    let res = futures::executor::block_on(h.call_async("test: plan", |host| {
        host.watch_pr(1, &json!({"repo": "o/r", "pr": 1})).unwrap();
        let waiting = host.check_results(vec![], 100).unwrap();
        // An orphan: its session key is nowhere.
        let target = moe_host::watchers::Target::github_pr("o/r", 2).unwrap();
        host.watchers.push(moe_host::watchers::Watcher::new(moe_host::watchers::Owner::Session { key: "nobody".into() }, "p", target, vec![], "", true, 100).unwrap());
        let id = host.watchers[0].id.clone();
        let snap = moe_host::watchers::Snapshot { state: moe_host::watchers::PrState::Open, head: "a".repeat(40), url: String::new(), checks: moe_host::watchers::Checks::Passed(2), reviews: "0/0".into() };
        let done = host.check_results(vec![(id, Ok(snap))], 130).unwrap();
        (waiting, done, host.watchers.len())
    }))
    .unwrap();
    assert_eq!(res.0.notes.len(), 0, "a pending watch changes nothing");
    assert_eq!(res.1.notes.len(), 1);
    assert!(res.1.notes[0].message.contains("checks passed"));
    assert_eq!(res.2, 1, "the orphan is dropped; the delivered once-watcher stays as ended until pruned");
    assert!(h.test_read("barrier", |_| ()).is_some());
}

#[test]
fn a_pending_watch_leaves_its_session_and_itself_alone() {
    use moe_host::check_watches::keeps_waiting;
    assert!(keeps_waiting(true, false), "pending: no unarchive, not removed");
    assert!(!keeps_waiting(true, true), "result in: deliver (unarchiving if it was automatic)");
    assert!(!keeps_waiting(false, false), "no session: the watch is dropped");
    assert!(!keeps_waiting(false, true));
}
