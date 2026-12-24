//! Card #559 (ADR 0051, 0052, 0062, and ADR 0067): the executor of a card move runs on the Host, so the desktop's doors and the daemon's reach
//! the same state. Integration tests over the in-memory store (see `test_db.rs`), never the user's moe.db. A test waits for the actor with
//! `barrier` or for the `Change::Done` the Host raises, never with a sleep, and never retries: the gate is a fake script in a temporary project.

use std::path::{Path, PathBuf};

use futures::StreamExt as _;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{Change, Host};
use moe_host::mcp::McpPrepared;
use moe_host::mcp_rules::Caller;
use moe_host::mcp_serve::{Served, UiEffect, serve_prepared};
use moe_host::orchestra::cards::{MoveArgs, move_write};
use serde_json::json;

/// A project whose gate is a script that appends to `ran.txt` and passes. No worktree: a card that passes goes straight to `ready`.
struct Project {
    dir: moe_tmp::TempPath,
}

impl Project {
    fn new(tag: &str) -> Self {
        let dir = moe_tmp::TempPath::new(&format!("moe-559-{tag}"), "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".moe")).unwrap();
        std::fs::write(dir.join(".moe/worktree.toml"), "gates = 'sh gate.sh'\n").unwrap();
        std::fs::write(dir.join("gate.sh"), "echo ran >> ran.txt\n").unwrap();
        Self { dir }
    }

    fn card(&self, title: &str, lane: &str) -> i64 {
        let key = self.dir.display().to_string();
        let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: key, title: title.into(), ..Default::default() })).expect("card added");
        moe_host::store::with("test: lane", |db| db.move_card(id, lane, None, None)).expect("card placed");
        id
    }

    fn gate_runs(&self) -> usize {
        std::fs::read_to_string(self.dir.join("ran.txt")).map_or(0, |t| t.lines().count())
    }
}

fn start() -> (HostActor, HostHandle) {
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    // The actor holds the card in its cache like the app's launch does.
    h.test_read("barrier", |_| ()).expect("the actor answers");
    (actor, h)
}

fn cache(h: &HostHandle, id: i64) {
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    h.test_call("cache", move |host| host.put_card_in_cache(&card)).unwrap();
}

fn coordinator() -> McpPrepared {
    McpPrepared { auth: Caller { session: None, role: "coordinator".into() }, refused: Ok(()), target: None, text: None, delivery: None, stop: None }
}

/// Waits for the Host to park the move of `id` into `lane` (the gates' verdict lands as one): a `Change::Done`, never a sleep.
fn wait_parked(h: &HostHandle, changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>, id: i64, lane: &str) {
    loop {
        let done = h.test_read("take", Host::take_done).unwrap();
        if done.card_moves.iter().any(|m| m.card.id == id && m.card.lane == lane) {
            return;
        }
        let Some(_) = futures::executor::block_on(changes.next()) else { panic!("the Host stopped before card #{id} reached {lane}") };
    }
}

/// The card and its log as the database has them, with the card's own id and folder taken out so two cards compare.
fn state(id: i64, project: &Project) -> (String, Option<String>, Vec<(String, String)>) {
    moe_host::store::flush();
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let dir = project.dir.display().to_string();
    // Card #824: a gate's note ends with the path of its log, which names the project folder and a fresh run id: not compared.
    let no_log = |t: String| t.split_once("\nlog: ").map_or_else(|| t.clone(), |(head, _)| format!("{head}\nlog: <log>"));
    let events = moe_host::store::with("test: events", |db| db.events(id)).unwrap().into_iter().map(|e| (e.kind, no_log(e.text.replace(&format!("{id_code}", id_code = moe_host::store::code_of(id)), "#N").replace(&dir, "<dir>")))).collect();
    (card.lane, card.note, events)
}

/// The three doors of one move: the daemon's MCP handler, the app's fenced MCP/command door (`move_step`: the check-and-set, then the Host lands
/// it) and the app's click (`move_card_planned`). Each leaves the same state, including the trip to validating that runs the gate.
#[test]
fn the_daemon_and_the_app_reach_the_same_state_after_the_same_move() {
    let (_actor, h) = start();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    let note = "ready for the gates";

    // 1. The daemon: the shared handler.
    let daemon = Project::new("daemon");
    let a = daemon.card("same move", "building");
    cache(&h, a);
    let served: Served = futures::executor::block_on(serve_prepared(h.clone(), "board_move".into(), json!({"card": a, "lane": "validating", "note": note}), coordinator())).expect("board_move is served");
    assert_eq!(served.text.as_deref(), Ok(format!("card {a_code} is now in validating; Moe is running the gates", a_code = moe_host::store::code_of(a)).as_str()));
    assert!(served.effects.iter().any(|e| matches!(e, UiEffect::Moved(m) if m.card.id == a)), "the window is told to show the move");
    wait_parked(&h, &mut changes, a, "ready");

    // 2. The app, fenced: the same write, then the Host lands it.
    let fenced = Project::new("fenced");
    let b = fenced.card("same move", "building");
    cache(&h, b);
    let args = MoveArgs { id: b, lane: "validating".into(), epoch: None, note: Some(note.into()), deps: None };
    let (before, card) = moe_host::store::with("test: fenced write", |db| move_write(db, "coordinator", &args)).unwrap().unwrap();
    h.test_call("landed", move |host| host.card_landed(&before, &card, Some(note), "coordinator")).unwrap();
    wait_parked(&h, &mut changes, b, "ready");

    // 3. The app's click: the unfenced move.
    let click = Project::new("click");
    let c = click.card("same move", "building");
    cache(&h, c);
    h.test_call("click", move |host| host.move_card_planned(c, "validating", Some(note))).unwrap().unwrap();
    wait_parked(&h, &mut changes, c, "ready");

    assert_eq!((daemon.gate_runs(), fenced.gate_runs(), click.gate_runs()), (1, 1, 1), "every door ran the gate once");
    let (sa, sb, sc) = (state(a, &daemon), state(b, &fenced), state(c, &click));
    assert_eq!(sa.0, "ready");
    assert!(sa.2.iter().any(|(k, t)| k == "gate" && t.contains("clean-context review started")), "{:?}", sa.2);
    assert_eq!(sa, sb, "daemon and app (fenced) agree");
    assert_eq!(sa, sc, "daemon and app (click) agree");
}

/// A card that is already in validating and moved there again runs no second gate (one run per card).
#[test]
fn a_card_already_in_validating_runs_no_second_gate() {
    let (_actor, h) = start();
    let p = Project::new("twice");
    let id = p.card("twice", "validating");
    cache(&h, id);
    h.test_call("again", move |host| host.move_card_planned(id, "validating", None)).unwrap().unwrap();
    h.test_read("barrier", |_| ()).unwrap();
    assert_eq!(p.gate_runs(), 0, "no lane change, no gate");
}

/// `stop_session` with `end: true`: the session halts and archives, and its worker's card loses the lease and goes back to the inbox.
#[test]
fn stop_session_end_halts_the_worker_and_moves_its_card_on_the_host() {
    let (_actor, h) = start();
    let p = Project::new("stop");
    let id = p.card("worker's card", "building");
    cache(&h, id);
    let sid = h
        .test_call("worker", move |host| {
            let sid = host.create_background_session(moe_acp::AgentKind::Claude, PathBuf::from("/tmp"), None, None);
            host.edit(sid, moe_host::edit::SessionEdit::Assign(moe_host::edit::Assign { role: Some("worker"), card_id: Some(id), ..Default::default() }));
            sid
        })
        .unwrap();
    let stop = h.test_read("stop target", move |host| host.stop_target(None, sid)).unwrap();
    let prep = McpPrepared { target: Some(Ok(sid)), stop: Some(stop), ..coordinator() };
    let served = futures::executor::block_on(serve_prepared(h.clone(), "stop_session".into(), json!({"session_id": "x", "end": true, "reason": "done with it"}), prep)).unwrap();
    let text = served.text.unwrap();
    assert!(text.contains(&format!("card {id_code} back to the inbox", id_code = moe_host::store::code_of(id))), "{text}");
    assert!(served.effects.iter().any(|e| matches!(e, UiEffect::Moved(m) if m.card.lane == "inbox")));
    assert!(h.test_read("archived", move |host| host.session(sid).is_some_and(|s| s.archived)).unwrap(), "the session is archived");
    let (lane, note, _) = state(id, &p);
    assert_eq!((lane.as_str(), note.as_deref()), ("inbox", Some("worker ended: done with it")));
}

/// A card that is ready or done is not pulled back by ending its worker.
#[test]
fn ending_a_worker_leaves_a_ready_card_where_it_is() {
    let (_actor, h) = start();
    let p = Project::new("stop-ready");
    let id = p.card("ready card", "ready");
    cache(&h, id);
    let target = moe_host::write::StopTarget { running: false, card: Some(id) };
    let sid = h.test_call("s", move |host| host.create_background_session(moe_acp::AgentKind::Claude, PathBuf::from("/tmp"), None, None)).unwrap();
    let (text, moved) = h.test_call("stop", move |host| host.stop_planned(sid, &target, true, "x", None)).unwrap();
    assert!(moved.is_none(), "{text}");
    assert_eq!(state(id, &p).0, "ready");
}

/// Card #853: ending a stale worker of a card that another session now holds leaves the holder's card where it is.
#[test]
fn ending_a_worker_without_the_lease_leaves_the_holders_card_alone() {
    let (_actor, h) = start();
    let p = Project::new("stop-stale");
    let id = p.card("re-leased card", "building");
    moe_host::store::with("test: lease", |db| db.lease(id, "new-worker", None, None, std::time::Duration::from_secs(600))).expect("leased");
    cache(&h, id);
    let target = moe_host::write::StopTarget { running: false, card: Some(id) };
    let sid = h.test_call("s", move |host| host.create_background_session(moe_acp::AgentKind::Claude, PathBuf::from("/tmp"), None, None)).unwrap();
    let (text, moved) = h.test_call("stop", move |host| host.stop_planned(sid, &target, true, "x", None)).unwrap();
    assert!(moved.is_none(), "{text}");
    assert!(text.contains("stays with the worker that holds its lease"), "{text}");
    assert_eq!(state(id, &p).0, "building");
    let holder = moe_host::store::read("card", |db| db.card(id)).and_then(|c| c.session_key);
    assert_eq!(holder.as_deref(), Some("new-worker"));
}

/// Card #853: a `run_task` end note to an ended (archived) worker is dropped; it does not unarchive the session and start a turn.
#[test]
fn a_task_note_does_not_revive_an_ended_worker() {
    let (_actor, h) = start();
    let sid = h
        .test_call("ended worker", move |host| {
            let sid = host.create_background_session(moe_acp::AgentKind::Claude, PathBuf::from("/tmp"), None, None);
            host.edit(sid, moe_host::edit::SessionEdit::HaltAndArchive);
            host.task_note(sid, "[moe] run gate failed".into(), true);
            sid
        })
        .unwrap();
    let (archived, running) = h.test_read("after", move |host| host.session(sid).map(|s| (s.archived, s.running))).unwrap().unwrap();
    assert!(archived && !running, "archived {archived}, running {running}");
}

/// ADR 0062: the daemon leaves Autopilot off until a project turns it on by name (the explicit setting UX is card #564). The app's default,
/// "on when an orchestrator is open", does not apply to a headless Host.
#[test]
fn a_headless_host_runs_autopilot_only_where_it_was_turned_on() {
    let p = Project::new("autopilot");
    let (key, cwd) = (p.dir.display().to_string(), p.dir.to_path_buf());
    let (window, daemon) = (Host::new(), { let mut d = Host::new(); d.headless = true; d });
    for mut host in [window, daemon] {
        let cwd = cwd.clone();
        let sid = host.create_background_session(moe_acp::AgentKind::Claude, cwd, None, None);
        host.edit(sid, moe_host::edit::SessionEdit::Assign(moe_host::edit::Assign { role: Some("coordinator"), ..Default::default() }));
        let headless = host.headless;
        assert_eq!(host.autopilot_on(Path::new(&key)), !headless, "default with an open orchestrator (headless: {headless})");
        moe_host::orchestra::set_autopilot(Path::new(&key), true);
        assert!(host.autopilot_on(Path::new(&key)), "an explicit on counts everywhere");
        moe_host::orchestra::set_autopilot(Path::new(&key), false);
        assert!(!host.autopilot_on(Path::new(&key)));
        moe_host::store::set_setting("test: reset", &format!("autopilot:{key}"), "");
    }
}
