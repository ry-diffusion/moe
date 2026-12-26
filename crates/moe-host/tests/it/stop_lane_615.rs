//! Card #615 (ADR 0082, amends 0051 and 0073): `stop_session` with `end` takes a lane for the worker's card, applied in the step that drops
//! the lease, and Autopilot never restarts a card whose worker the orchestrator ended until a later move or spawn. The store is the in-memory
//! one (`test_db.rs`); a tick is waited for by the Host's own `ticking` flag, never by a sleep.

use futures::StreamExt as _;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::mcp::McpPrepared;
use moe_host::mcp_rules::Caller;
use moe_host::mcp_serve::serve_prepared;
use moe_host::orchestra::project_key;
use serde_json::json;
use std::path::{Path, PathBuf};

static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn git(d: &Path, args: &[&str]) {
    let out = std::process::Command::new("git").current_dir(d).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn project(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moe-615-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join(".moe")).unwrap();
    std::fs::write(d.join(".moe/worktree.toml"), "min_free_gb = 0\n").unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("a"), "a").unwrap();
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "a"]);
    moe_host::orchestra::set_base_branch(&d, "main");
    moe_host::store::set_setting("test: autopilot", &format!("autopilot:{}", project_key(&d)), "1");
    moe_host::store::set_setting("test: queue", &format!("queue:{}", project_key(&d)), "1");
    moe_host::store::flush();
    d
}

/// An inbox card Autopilot would start: a brief and a consequences report on file.
fn startable(project: &Path, title: &str) -> i64 {
    let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: project_key(project), title: title.into(), spec: "do it".into(), ..Default::default() })).expect("card added");
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).expect("report stored");
    moe_host::store::log_card("test: brief", id, "brief", "the brief");
    moe_host::store::flush();
    id
}

/// A worker session holding `card` (leased, in building).
fn worker_for(h: &HostHandle, card: i64) -> u64 {
    h.test_call("worker", move |host| {
        let sid = host.create_background_session(moe_acp::AgentKind::Claude, PathBuf::from("/tmp"), None, None);
        host.edit(sid, moe_host::edit::SessionEdit::Assign(moe_host::edit::Assign { role: Some("worker"), card_id: Some(card), ..Default::default() }));
        let key = host.session(sid).unwrap().key.clone();
        moe_host::store::with("test: lease", move |db| db.lease(card, &key, None, None, std::time::Duration::from_secs(600))).expect("leased");
        sid
    })
    .unwrap()
}

fn stop(h: &HostHandle, sid: u64, args: serde_json::Value) -> Result<String, String> {
    let target = h.test_read("stop target", move |host| host.stop_target(None, sid)).unwrap();
    let prep = McpPrepared { auth: Caller { session: None, role: "coordinator".into() }, refused: Ok(()), target: Some(Ok(sid)), text: None, delivery: None, stop: Some(target) };
    futures::executor::block_on(serve_prepared(h.clone(), "stop_session".into(), args, prep)).unwrap().text
}

fn tick_and_wait(h: &HostHandle) {
    h.test_call("tick", Host::autopilot_tick).unwrap();
    while h.test_read("ticking", |host| host.autopilot.ticking).unwrap() {
        std::thread::yield_now();
    }
}

fn card(id: i64) -> moe_db::Card {
    moe_host::store::flush();
    moe_host::store::with("test: card", move |db| db.card(id)).unwrap()
}

/// The spec's test: an ended worker's card parked in `needs_you` stays there, with no worker, across several Autopilot ticks, while Autopilot is
/// alive (it starts a newer startable card in the same project). A card ended with the default lane (the inbox) is held back as well.
#[test]
fn an_ended_workers_card_stays_put_across_autopilot_ticks() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let p = project("ticks");
    let parked = startable(&p, "parked");
    let sent_back = startable(&p, "sent back");
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    let (a, b) = (worker_for(&h, parked), worker_for(&h, sent_back));
    assert_eq!(card(parked).lane, "building");
    let before = card(parked).lease_epoch;
    let text = stop(&h, a, json!({"session_id": "x", "end": true, "reason": "free the slot", "lane": "needs_you"})).unwrap();
    assert!(text.contains(&format!("card {parked_code} in needs_you", parked_code = moe_host::store::code_of(parked))), "{text}");
    stop(&h, b, json!({"session_id": "x", "end": true, "reason": "free the slot"})).unwrap();
    let c = card(parked);
    assert_eq!((c.lane.as_str(), c.session_key, c.lease_until, c.lease_epoch), ("needs_you", None, None, before + 1));
    assert_eq!(card(sent_back).lane, "inbox");
    // The control: a card made after both is the only one Autopilot may start.
    let control = startable(&p, "control");
    h.post(Host::autopilot_tick);
    loop {
        // Whichever card Autopilot starts first ends the wait; the asserts below say whether it was the right one.
        if h.test_read("started", move |host| host.sessions.iter().any(|s| matches!(s.card_id, Some(c) if c == control || c == sent_back) && !s.archived)).unwrap() {
            break;
        }
        let Some(_) = futures::executor::block_on(changes.next()) else { panic!("the Host stopped before Autopilot started the control card") };
    }
    for _ in 0..4 {
        tick_and_wait(&h);
    }
    for id in [parked, sent_back] {
        let c = card(id);
        assert!(matches!((id == parked, c.lane.as_str()), (true, "needs_you") | (false, "inbox")), "card {id} is in {}", c.lane);
        assert_eq!(c.session_key, None, "card {id} got a worker back");
        let live = h.test_read("sessions", move |host| host.sessions.iter().filter(|s| s.card_id == Some(id) && !s.archived).count()).unwrap();
        assert_eq!(live, 0, "no live worker for card {id}");
    }
    // A later move clears the hold: the card in the inbox is started on the next tick.
    moe_host::store::with("test: move", move |db| db.move_card(sent_back, "inbox", None, Some("go again"))).unwrap();
    moe_host::store::flush();
    h.post(Host::autopilot_tick);
    loop {
        if h.test_read("again", move |host| host.sessions.iter().any(|s| s.card_id == Some(sent_back) && !s.archived)).unwrap() {
            break;
        }
        let Some(_) = futures::executor::block_on(changes.next()) else { panic!("the Host stopped before the moved card was started") };
    }
}

/// Unknown and unsuitable lanes are refused before anything is stopped.
#[test]
fn a_bad_lane_is_refused_and_nothing_is_stopped() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let p = project("refuse");
    let id = startable(&p, "x");
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    let sid = worker_for(&h, id);
    for (args, want) in [
        (json!({"end": true, "lane": "nowhere"}), "unknown lane"),
        (json!({"end": true, "lane": "done"}), "not a place for an ended worker"),
        (json!({"lane": "needs_you"}), "only applies with end"),
    ] {
        let e = stop(&h, sid, args).unwrap_err();
        assert!(e.contains(want), "{e}");
    }
    assert!(h.test_read("alive", move |host| host.session(sid).is_some_and(|s| !s.archived)).unwrap());
    let c = card(id);
    assert_eq!(c.lane, "building");
    assert!(c.session_key.is_some());
}
