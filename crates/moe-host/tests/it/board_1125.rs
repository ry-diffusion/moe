//! Card #1125: every stage 5 command of the Rune app (the board, the queue, the integration) through a real client of the hub, once done and
//! once refused with its reason, on the Host inside the app and on the daemon's. Named by the rows of `docs/research/moe-actions-map.md`.
//! Who may send which command is the daemon's policy (`moe-daemon/tests/it/board_1125.rs`).

use moe_db::{Card, NewCard};
use moe_host::store;
use moe_proto::{CardLog, CardNote, CardView, Command, DesignRef, ErrorCode, Lane, Reason, Reply, Watchers};

use super::stage2_1124::{Rig, rig, s};

fn add(project: &str, title: &str) -> i64 {
    let new = NewCard { project: project.into(), title: title.into(), spec: format!("spec of {title}"), ..Default::default() };
    store::with("test: add card", move |db| db.add_card(&new)).unwrap()
}

fn db_card(id: i64) -> Card {
    store::flush();
    store::with("test: card", |db| db.card(id)).unwrap()
}

fn to_lane(id: i64, lane: &'static str) {
    store::with("test: lane", move |db| db.move_card(id, lane, None, None)).unwrap();
}

fn log(r: &mut Rig, card: i64) -> CardLog {
    store::flush();
    match r.ask(Command::GetCardLog { card }) {
        Ok(Reply::CardLog(l)) => l,
        other => panic!("{other:?}"),
    }
}

fn note(r: &mut Rig, cmd: Command) -> CardNote {
    match r.ask(cmd) {
        Ok(Reply::CardNote(n)) => n,
        other => panic!("{other:?}"),
    }
}

fn edit(card: i64) -> Command {
    Command::EditCard { card, title: None, spec: None, urgent: None, depends_on: None, model: None, agent: None }
}

/// Loads the project's cards into the Host's cache, as the board refresh does.
fn load(r: &Rig, p: &str) {
    store::flush();
    let key = s(p);
    let cards: Vec<Card> = store::with("test: cards", move |db| db.cards(Some(&key))).unwrap();
    r.host(move |h| {
        h.cards_by_id = std::sync::Arc::new(cards.iter().map(|c| (c.id, c.clone())).collect());
        h.cards_sorted = std::sync::Arc::new(cards);
    });
}

/// Runs `f` on the window's Host and on the daemon's, each with the listed project `proj-a`.
fn both(name: &str, f: impl Fn(&mut Rig, &str)) {
    for (window, end) in [(true, "w"), (false, "d")] {
        let mut r = rig(&format!("1125-{name}-{end}"), window);
        let p = r.path("proj-a");
        f(&mut r, &p);
    }
}

const GONE: i64 = 9_999_999;

#[test]
fn q2_a_card_is_read_whole_with_its_log() {
    both("log", |r, p| {
        let id = add(p, "a");
        store::log_card("test: decision", id, "decision", "use a flag");
        let l = log(r, id);
        assert_eq!((l.card, l.entries[0].kind.as_str()), (id, "move"));
        assert_eq!(l.entries.last().map(|e| (e.kind.as_str(), e.text.as_str())), Some(("decision", "use a flag")));
        r.refused(Command::GetCardLog { card: GONE }, ErrorCode::NotFound, Reason::CardNotFound);
    });
}

/// Q3 and Q15: asking for work is a message to the project's orchestrator (ADR 0007): opening it and writing to it, no command of its own.
#[test]
fn q3_asking_for_work_writes_to_the_orchestrator() {
    let mut r = rig("1125-ask-d", false);
    let project = r.path("proj-a");
    let Ok(Reply::SessionStarted(o)) = r.ask(Command::StartOrchestrator { project }) else { panic!("no orchestrator") };
    let send = |to: &str| Command::Send { session_id: s(to), message: s("please add a dark theme"), priority: None, images: vec![], files: vec![], uploads: vec![] };
    assert!(matches!(r.ask(send(&o.session_id)), Ok(Reply::Delivered(_))));
    assert_eq!(r.ask(send("nobody")).unwrap_err().code, ErrorCode::NotFound);
    r.refused(Command::StartOrchestrator { project: s("/nonexistent/1125") }, ErrorCode::NotFound, Reason::ProjectNotFound);
}

/// Q4, Q7, Q9: the commands that existed say which rule refused (the window's own path shares `board_failure` and `decide_card`).
#[test]
fn q4_q7_q9_the_board_writes_that_existed_give_a_reason() {
    let mut r = rig("1125-old-d", false);
    let p = r.path("proj-a");
    let (a, b) = (add(&p, "a"), add(&p, "b"));
    let mv = |card, deps: Option<Vec<i64>>| Command::MoveCard { card, lane: Lane::Paused, note: None, depends_on: deps, project: None };
    assert!(matches!(r.ask(mv(a, None)), Ok(Reply::Moved(m)) if m.lane == Lane::Paused));
    r.refused(mv(GONE, None), ErrorCode::NotFound, Reason::CardNotFound);
    r.refused(mv(b, Some(vec![b])), ErrorCode::BadRequest, Reason::DependencyInvalid);
    r.refused(Command::DecideCard { card: GONE, text: s("x"), project: None }, ErrorCode::NotFound, Reason::CardNotFound);
    r.refused(Command::DecideCard { card: a, text: s("leu o diff #1: ok"), project: None }, ErrorCode::Forbidden, Reason::OrchestratorOnly);
    let ack = |card| Command::AcknowledgeConsequences { card, project: None };
    r.refused(ack(a), ErrorCode::NotFound, Reason::ReportPending);
    let c = db_card(a);
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&c), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    store::with("test: report", move |db| db.set_consequences(a, "spec", &rev, &json)).unwrap();
    note(&mut r, ack(a));
}

#[test]
fn q5_q6_a_waiting_card_is_edited_and_a_started_one_keeps_its_request() {
    both("edit", |r, p| {
        let (a, dep) = (add(p, "a"), add(p, "dep"));
        load(r, p);
        store::log_card("test: brief", a, "brief", "the old brief");
        let all = Command::EditCard { card: a, title: Some(s(" new title ")), spec: Some(s("new spec")), urgent: Some(true), depends_on: Some(vec![dep]), model: Some(s("some-model")), agent: Some(s("claude")) };
        assert_eq!(note(r, all).card, a);
        let c = db_card(a);
        assert_eq!((c.title.as_str(), c.spec.as_str(), c.urgent, c.model.as_deref(), c.agent.as_deref()), ("new title", "new spec", true, Some("some-model"), Some("claude")));
        let Ok(Reply::Card(v)) = r.ask(Command::GetCard { card: a, project: None }) else { panic!("no card") };
        assert_eq!((v.title.as_str(), &v.depends_on), ("new title", &vec![dep]));
        // A start reads the last brief: it is the new text, not the old one.
        assert_eq!(moe_host::orchestra::autopilot::last_brief(a).as_deref(), Some("new title\n\nnew spec"));
        note(r, Command::EditCard { card: a, title: None, spec: None, urgent: None, depends_on: None, model: Some(s("")), agent: Some(s("")) });
        assert_eq!((db_card(a).model, db_card(a).title.as_str()), (None, "new title"), "only what is given changes");

        let with = |f: fn(&mut Command)| { let mut c = edit(a); f(&mut c); c };
        let before = db_card(a);
        r.refused(edit(a), ErrorCode::BadRequest, Reason::NothingToChange);
        r.refused(with(|c| if let Command::EditCard { title, .. } = c { *title = Some("  ".into()) }), ErrorCode::BadRequest, Reason::EmptyName);
        r.refused(with(|c| if let Command::EditCard { agent, .. } = c { *agent = Some("nope".into()) }), ErrorCode::BadRequest, Reason::EngineUnknown);
        r.refused(with(|c| if let Command::EditCard { depends_on, .. } = c { *depends_on = Some(vec![GONE]) }), ErrorCode::BadRequest, Reason::DependencyInvalid);
        r.refused(with(|c| if let Command::EditCard { card, urgent, .. } = c { (*card, *urgent) = (GONE, Some(true)) }), ErrorCode::NotFound, Reason::CardNotFound);
        assert_eq!(db_card(a), before, "a refusal changes nothing");

        let b = add(p, "b");
        to_lane(b, "building");
        let spec = Command::EditCard { card: b, title: None, spec: Some(s("x")), urgent: None, depends_on: None, model: None, agent: None };
        r.refused(spec, ErrorCode::Conflict, Reason::CardWrongLane);
        assert_eq!(db_card(b).spec, "spec of b");
        note(r, Command::EditCard { card: b, title: None, spec: None, urgent: Some(true), depends_on: None, model: None, agent: None });
        assert!(db_card(b).urgent, "a tag may change while it is built");
    });
}

#[test]
fn q10_a_bundle_is_made_changed_and_its_members_edited() {
    both("bundle", |r, p| {
        let (a, b, c) = (add(p, "a"), add(p, "b"), add(p, "c"));
        let make = |project: &str, cards: Vec<i64>| Command::CreateBundle { project: s(project), title: s("pack"), spec: s("together"), cards };
        let pack = note(r, make(p, vec![a, b])).card;
        assert!(db_card(pack).bundle && db_card(a).pack_id == Some(pack));
        let change = |bundle, add: Vec<i64>, remove: Vec<i64>| Command::EditBundle { bundle, add, remove, note: None };
        note(r, change(pack, vec![c], vec![b]));
        assert_eq!((db_card(c).pack_id, db_card(b).pack_id), (Some(pack), None));
        // The bundle's spec follows an edited member, and its own text keeps the members' list.
        let spec = |card, text: &str| Command::EditCard { card, title: None, spec: Some(s(text)), urgent: None, depends_on: None, model: None, agent: None };
        note(r, spec(a, "a says more"));
        assert!(db_card(pack).spec.contains("a says more"));
        note(r, spec(pack, "own text"));
        let whole = db_card(pack).spec;
        assert!(whole.starts_with("own text") && whole.contains("a says more"), "{whole}");

        r.refused(make("/nonexistent/1125", vec![b]), ErrorCode::NotFound, Reason::ProjectNotFound);
        r.refused(make(p, vec![]), ErrorCode::BadRequest, Reason::NothingToChange);
        r.refused(make(p, vec![GONE]), ErrorCode::NotFound, Reason::CardNotFound);
        r.refused(make(p, vec![c]), ErrorCode::Conflict, Reason::BundleRefused);
        r.refused(change(b, vec![c], vec![]), ErrorCode::Conflict, Reason::BundleRefused);
        r.refused(change(pack, vec![], vec![]), ErrorCode::BadRequest, Reason::NothingToChange);
    });
}

#[test]
fn q11_a_design_is_linked_and_marked_as_handled() {
    both("design", |r, p| {
        let a = add(p, "a");
        let link = |card, doc: &str| Command::LinkDesign { card, design: vec![DesignRef { doc: s(doc), frame: 12 }] };
        r.refused(Command::MarkDesignSeen { card: a }, ErrorCode::NotFound, Reason::NoDesign);
        r.ok(link(a, "doc-1125"));
        assert_eq!(store::with("test: frames", |db| db.card_frames(a)).unwrap().iter().map(|f| (f.doc.as_str(), f.frame)).collect::<Vec<_>>(), [("doc-1125", 12)]);
        r.ok(Command::MarkDesignSeen { card: a });
        r.refused(link(a, " "), ErrorCode::BadRequest, Reason::NothingToChange);
        r.refused(link(GONE, "doc-1125"), ErrorCode::NotFound, Reason::CardNotFound);
        r.refused(Command::ListDesignFrames { project: s("/nonexistent/1125") }, ErrorCode::NotFound, Reason::ProjectNotFound);
        // The pick list needs the design tool; where the tests run there is none, or one with some documents.
        match r.ask(Command::ListDesignFrames { project: s(p) }) {
            Ok(Reply::DesignFrames(_)) => {}
            Err(e) => assert_eq!((e.code, e.reason), (ErrorCode::NotAvailable, Some(Reason::DesignUnavailable))),
            other => panic!("{other:?}"),
        }
    });
}

#[test]
fn q13_a_pull_request_is_watched_paused_and_dropped() {
    both("watch", |r, p| {
        let watch = |project: &str, url: &str, t: &str| Command::WatchPr { project: s(project), url: s(url), triggers: vec![s(t)] };
        let list = |r: &mut Rig| match r.ask(Command::ListWatchers { project: s(p) }) {
            Ok(Reply::Watchers(Watchers { watchers })) => watchers,
            other => panic!("{other:?}"),
        };
        r.ok(watch(p, "owner/repo#7", "review"));
        r.ok(watch(p, "https://github.com/owner/repo/pull/7", "review"));
        let rows = list(r);
        assert_eq!(rows.iter().map(|w| (w.target.as_str(), w.state.as_str(), w.owner.as_str(), w.triggers.clone())).collect::<Vec<_>>(), [("owner/repo#7", "watching", "board", vec![s("review")])], "the same one is not watched twice");
        let id = rows[0].id.clone();
        r.ok(Command::PauseWatcher { id: id.clone(), paused: true });
        assert_eq!(list(r)[0].state, "paused");
        r.ok(Command::RemoveWatcher { id: id.clone() });
        assert!(list(r).is_empty());
        r.refused(Command::PauseWatcher { id: id.clone(), paused: false }, ErrorCode::NotFound, Reason::WatcherNotFound);
        r.refused(Command::RemoveWatcher { id }, ErrorCode::NotFound, Reason::WatcherNotFound);
        r.refused(watch(p, "not a pr", "review"), ErrorCode::BadRequest, Reason::PullRequestInvalid);
        r.refused(watch(p, "owner/repo#7", "sometimes"), ErrorCode::BadRequest, Reason::TriggerUnknown);
        r.refused(watch("/nonexistent/1125", "owner/repo#7", "review"), ErrorCode::NotFound, Reason::ProjectNotFound);
        r.refused(Command::ListWatchers { project: s("/nonexistent/1125") }, ErrorCode::NotFound, Reason::ProjectNotFound);
    });
}

/// Q1, Q8: the board and a card's consequences were already read; the card says it has none yet.
#[test]
fn q1_q8_the_board_and_a_card_without_a_report() {
    both("read", |r, p| {
        let a = add(p, "a");
        load(r, p);
        let Ok(Reply::BoardSnapshot(b)) = r.ask(Command::BoardSnapshot { project: Some(s(p)), card: None, lanes: vec![], all: None }) else { panic!("no board") };
        assert_eq!(b.cards.iter().map(|c: &CardView| (c.id, c.consequences.is_none())).collect::<Vec<_>>(), [(a, true)]);
        assert_eq!(r.ask(Command::GetCard { card: GONE, project: None }).unwrap_err().code, ErrorCode::NotFound);
    });
}
