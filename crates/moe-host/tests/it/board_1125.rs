//! Card #1125: every stage 5 command of the Rune app (the board, the queue, the integration) through a real client of the hub, once done and
//! once refused with its reason, on the Host inside the app and on the daemon's. Named by the rows of `docs/research/moe-actions-map.md`.
//! Who may send which command is the daemon's policy (`moe-daemon/tests/it/board_1125.rs`).

use std::path::Path;

use moe_db::{Card, NewCard};
use moe_host::store;
use moe_proto::{AdrInfo, Adrs, BoardSettings, CardLog, CardNote, CardStart, CardView, Command, CouncilDecisions, CouncilPick, DesignRef, Engines, ErrorCode, Lane, MachineWorkers, MachineWorkersList, Markdown, MigrateScope, ProjectRules, Reason, Reply, StartState, TeamPick, Watchers};

use super::stage2_1124::{Rig, rig, s};

pub(super) fn add(project: &str, title: &str) -> i64 {
    let new = NewCard { project: project.into(), title: title.into(), spec: format!("spec of {title}"), ..Default::default() };
    store::with("test: add card", move |db| db.add_card(&new)).unwrap()
}

pub(super) fn db_card(id: i64) -> Card {
    store::flush();
    store::with("test: card", |db| db.card(id)).unwrap()
}

pub(super) fn to_lane(id: i64, lane: &'static str) {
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
pub(super) fn load(r: &Rig, p: &str) {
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
    reported(a);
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

// ---- the queue and the team ----

fn git(dir: &str, args: &[&str]) -> String {
    let out = std::process::Command::new("git").arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// `p` as a git repository on `main`, its base branch.
fn repo(p: &str) {
    git(p, &["init", "-q", "-b", "main"]);
    // The Host commits here itself, on machines with no identity of their own.
    for (k, v) in [("user.name", "t"), ("user.email", "t@example.com"), ("commit.gpgsign", "false")] {
        git(p, &["config", k, v]);
    }
    std::fs::write(format!("{p}/a"), "a").unwrap();
    git(p, &["add", "."]);
    git(p, &["commit", "-qm", "a"]);
    moe_host::orchestra::set_base_branch(Path::new(p), "main");
}

/// The card's report is on file, so the consequences gate has nothing to compute.
fn reported(id: i64) -> i64 {
    let c = db_card(id);
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&c), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).unwrap();
    id
}

fn settings(r: &mut Rig, p: &str) -> BoardSettings {
    match r.ask(Command::GetBoardSettings { project: s(p) }) {
        Ok(Reply::BoardSettings(b)) => b,
        other => panic!("{other:?}"),
    }
}

fn start(r: &mut Rig, cmd: Command) -> CardStart {
    match r.ask(cmd) {
        Ok(Reply::CardStart(c)) => c,
        other => panic!("{other:?}"),
    }
}

/// F1 and F3: a card starts from its button, says why it cannot, and stopping it gives it back.
#[test]
fn f1_f3_a_card_starts_and_is_stopped_and_given_back() {
    both("start", |r, p| {
        let a = reported(add(p, "a"));
        load(r, p);
        let go = |card| Command::StartCard { card };
        r.refused(go(a), ErrorCode::Conflict, Reason::NoBaseBranch);
        repo(p);
        let on = start(r, go(a));
        assert_eq!((on.card, on.state, on.position), (a, StartState::Started, None), "{on:?}");
        assert!(on.session_id.is_some());
        r.refused(go(a), ErrorCode::Conflict, Reason::CardHasWorker);

        // The slots are full and the project has no queue: the limit is the reason.
        r.ok(Command::SetWorkerLimit { project: s(p), limit: 1 });
        let b = reported(add(p, "b"));
        r.refused(go(b), ErrorCode::Conflict, Reason::LimitReached);
        r.refused(go(GONE), ErrorCode::NotFound, Reason::CardNotFound);
        r.ok(Command::SetWorkerLimit { project: s(p), limit: 3 });
        let waits = reported(add(p, "waits"));
        store::with("test: deps", move |db| db.set_card_deps(waits, &[b])).unwrap();
        r.refused(go(waits), ErrorCode::Conflict, Reason::CardBlocked);
        let done = add(p, "done");
        to_lane(done, "done");
        r.refused(go(done), ErrorCode::Conflict, Reason::CardWrongLane);

        let stop = |card| Command::StopCard { card, reason: Some(s("not now")) };
        let Ok(Reply::Moved(m)) = r.ask(stop(a)) else { panic!("not stopped") };
        assert_eq!((m.card, m.lane), (a, Lane::Inbox));
        let c = db_card(a);
        assert_eq!((c.lane.as_str(), c.session_key), ("inbox", None));
        assert!(store::with("test: stopped", |db| db.stopped_cards(&[a])).unwrap().contains(&a), "Autopilot leaves it alone");
        r.refused(stop(a), ErrorCode::Conflict, Reason::CardNoWorker);
        r.refused(stop(done), ErrorCode::Conflict, Reason::CardWrongLane);
        r.refused(stop(GONE), ErrorCode::NotFound, Reason::CardNotFound);
    });
}

#[test]
fn f2_f4_the_queue_is_switched_on_and_cards_take_places() {
    both("queue", |r, p| {
        let (a, b, c) = (add(p, "a"), add(p, "b"), add(p, "c"));
        load(r, p);
        let put = |card, position| Command::QueueCard { card, position };
        r.refused(put(c, Some(1)), ErrorCode::Conflict, Reason::QueueOff);
        r.ok(Command::SetStartQueue { project: s(p), on: true });
        assert!(settings(r, p).queue);
        r.refused(Command::SetStartQueue { project: s("/nonexistent/1125"), on: true }, ErrorCode::NotFound, Reason::ProjectNotFound);

        let first = start(r, put(c, Some(1)));
        assert_eq!((first.state, first.position), (StartState::Queued, Some(1)));
        assert_eq!(start(r, put(c, None)).position, Some(3), "the end of the line");
        start(r, put(b, Some(1)));
        let key = s(p);
        assert_eq!(r.host(move |h| h.queue_ready(Path::new(&key))), [b, a, c]);
        store::flush();
        assert_eq!(moe_host::orchestra::autopilot::last_brief(c).as_deref(), Some("c\n\nspec of c"), "Autopilot can start it");

        to_lane(a, "building");
        load(r, p);
        r.refused(put(a, None), ErrorCode::Conflict, Reason::CardWrongLane);
        r.refused(put(GONE, None), ErrorCode::NotFound, Reason::CardNotFound);
    });
}

/// Card MOE-1175: each machine has its worker limit, and the old command sets the same one on all of them.
#[test]
fn the_worker_limit_of_each_machine_is_read_and_set() {
    let data = moe_host::settings::data_dir();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("task-hosts.toml"), "box-1175 = \"user@example.com\"\n").unwrap();
    both("machines", |r, p| {
        let list = |r: &mut Rig| match r.ask(Command::ListMachineWorkers) {
            Ok(Reply::MachineWorkers(MachineWorkersList { machines })) => machines.into_iter().map(|MachineWorkers { machine, limit, running, .. }| (machine, limit, running)).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        let set = |machine: &str, limit| Command::SetMachineWorkerLimit { machine: s(machine), limit };
        moe_host::orchestra::set_environment(Path::new(p), Some("box-1175"));
        let id = add(p, "a");
        store::with("test: lease", move |db| db.lease(id, "w", None, None, std::time::Duration::from_secs(600))).unwrap();
        load(r, p);
        r.ok(Command::SetGlobalWorkerLimit { limit: 8 });
        assert_eq!(list(r), [(s("local"), 8, 0), (s("box-1175"), 8, 1)], "an older client's one number goes to every machine");
        r.ok(set("box-1175", 6));
        r.ok(set("local", 0));
        assert_eq!(list(r), [(s("local"), 0, 0), (s("box-1175"), 6, 1)]);
        assert_eq!(settings(r, p).global_worker_limit, 6, "the limit of the project's machine");
        r.refused(set("box-1175", 65), ErrorCode::BadRequest, Reason::LimitInvalid);
        r.refused(set("nowhere", 2), ErrorCode::NotFound, Reason::MachineNotFound);
    });
}

/// Card MOE-1106: the tasks of each machine, the one that runs before the one that waits, and none of another machine.
#[test]
fn the_tasks_of_each_machine_are_told_with_their_card() {
    use moe_core::tasks::record::State;
    use moe_host::run_task;
    let data = moe_host::settings::data_dir();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("task-hosts.toml"), "box-1106 = \"user@example.com\"\nroom-1106 = \"user@example.com\"\n").unwrap();
    both("tasks", |r, p| {
        let card = add(p, "a");
        load(r, p);
        // A task goes to another machine by git.
        assert!(std::process::Command::new("git").args(["init", "-q", p]).status().unwrap().success());
        std::fs::create_dir_all(Path::new(p).join(".moe")).unwrap();
        std::fs::write(Path::new(p).join(".moe/tasks.toml"), "[[task]]\nname = \"greet\"\ncmd = \"echo hi\"\nqueue = \"test\"\n").unwrap();
        for (state, card) in [(State::Queued, None), (State::Running, Some(card))] {
            let ask = run_task::Ask { name: s("greet"), args: s("--secret"), cwd: p.into(), session: None, card, perm_mode: s("default"), on: Some(s("box-1106")) };
            let mut run = run_task::prepare(&ask, &[]).unwrap();
            run.state = state;
            run_task::write_record(&run).unwrap();
        }
        run_task::adopt_from_disk(moe_db::now());
        run_task::status::refresh(moe_db::now(), false);
        let Ok(Reply::MachineWorkers(MachineWorkersList { machines })) = r.ask(Command::ListMachineWorkers) else { panic!("no machines") };
        let of = |name: &str| machines.iter().find(|m| m.machine == name).unwrap().tasks.iter().map(|t| (t.name.clone(), t.waits)).collect::<Vec<_>>();
        let told = of("box-1106");
        assert!(told.contains(&(format!("greet {}", store::code_of(card)), false)), "{told:?}");
        assert!(told.contains(&(s("greet"), true)) && told.is_sorted_by_key(|t| t.1), "{told:?}");
        assert!(of("local").is_empty() && of("room-1106").is_empty());
    });
}

/// Card MOE-1219: the engines and their models are read with no session, and no account is told to who only reads.
#[test]
fn the_engines_and_their_models_are_read_with_no_session() {
    both("engines", |r, _| {
        let Ok(Reply::Engines(Engines { engines })) = r.ask(Command::ListEngines) else { panic!("no engines") };
        assert_eq!(engines.iter().map(|e| e.agent.as_str()).collect::<Vec<_>>(), moe_acp::AgentKind::ALL.map(|a| a.code()));
        assert!(engines.iter().all(|e| !e.name.is_empty() && e.accounts.is_empty()), "{engines:?}");
    });
}

#[test]
fn f5_f6_f10_the_limits_and_the_team_are_set_and_checked() {
    both("team", |r, p| {
        let limit = |limit| Command::SetWorkerLimit { project: s(p), limit };
        r.ok(limit(5));
        r.ok(Command::SetGlobalWorkerLimit { limit: 7 });
        let b = settings(r, p);
        assert_eq!((b.worker_limit, b.global_worker_limit, b.base), (5, 7, None));
        r.ok(Command::SetGlobalWorkerLimit { limit: 0 });
        assert_eq!(settings(r, p).global_worker_limit, 0, "no limit");
        for bad in [0, 11] {
            r.refused(limit(bad), ErrorCode::BadRequest, Reason::LimitInvalid);
        }
        r.refused(Command::SetGlobalWorkerLimit { limit: 65 }, ErrorCode::BadRequest, Reason::LimitInvalid);
        r.refused(Command::SetWorkerLimit { project: s("/nonexistent/1125"), limit: 3 }, ErrorCode::NotFound, Reason::ProjectNotFound);

        let pick = |role: &str, agent: Option<&str>, model: Option<&str>| Command::SetTeamPick { project: s(p), role: s(role), agent: agent.map(s), model: model.map(s), grade: None };
        for (role, key) in [("orchestrator", "orch"), ("worker", "worker"), ("reviewer", "reviewer")] {
            r.ok(pick(role, Some("codex"), Some("some-model")));
            assert_eq!(settings(r, p).team[role], TeamPick { agent: Some(s("codex")), model: Some(s("some-model")) });
            assert_eq!(moe_host::orchestra::project_pick(Path::new(p), &format!("{key}_agent")).as_deref(), Some("codex"), "the key the app writes");
            r.ok(pick(role, None, None));
            // The executors' saved model is read by nothing and is never taken away (MOE-1587).
            let left = (role == "worker").then(|| s("some-model"));
            assert_eq!(settings(r, p).team[role], TeamPick { agent: None, model: left });
        }
        r.refused(pick("boss", None, None), ErrorCode::BadRequest, Reason::RoleUnknown);
        r.refused(pick("worker", Some("nope"), None), ErrorCode::BadRequest, Reason::EngineUnknown);
        r.refused(pick("worker", None, Some("some-model")), ErrorCode::BadRequest, Reason::ModelNeedsEngine);
        r.refused(Command::GetBoardSettings { project: s("/nonexistent/1125") }, ErrorCode::NotFound, Reason::ProjectNotFound);
    });
}

/// A ready card on branch `feat` with its report on file.
fn ready(r: &Rig, p: &str, report: &moe_core::consequences::Report) -> i64 {
    use moe_host::orchestra::state::DiffRevision;
    let id = add(p, "ready");
    to_lane(id, "ready");
    let rev = DiffRevision::for_branches(Path::new(p), "main", "feat").unwrap();
    let (key, json) = (rev.key(), serde_json::to_string(report).unwrap());
    store::with("test: diff report", move |db| db.set_consequences(id, "diff", &key, &json)).unwrap();
    let card = Card { branch: Some(s("feat")), ..db_card(id) };
    r.host(move |h| {
        h.put_card_in_cache(&card);
        h.consequences.resolved.insert(id, rev);
    });
    id
}

/// I1: the button is behind every check Autopilot makes, and merges with the gates.
#[test]
fn i1_a_ready_card_is_integrated_behind_the_locks_of_autopilot() {
    both("integrate", |r, p| {
        let go = |card| Command::IntegrateCard { card };
        repo(p);
        std::fs::create_dir_all(format!("{p}/.moe")).unwrap();
        std::fs::write(format!("{p}/.moe/worktree.toml"), "gates = \"true\"\nmin_free_gb = 0\n").unwrap();
        git(p, &["add", "."]);
        git(p, &["commit", "-qm", "rules"]);
        git(p, &["checkout", "-qb", "feat"]);
        std::fs::write(format!("{p}/b"), "b").unwrap();
        git(p, &["add", "."]);
        git(p, &["commit", "-qm", "b"]);
        git(p, &["checkout", "-q", "main"]);

        r.refused(go(GONE), ErrorCode::NotFound, Reason::CardNotFound);
        let inbox = add(p, "inbox");
        load(r, p);
        r.refused(go(inbox), ErrorCode::Conflict, Reason::CardWrongLane);
        // A report with no flag counts as sensitive.
        let sensitive = ready(r, p, &moe_core::consequences::Report::default());
        r.refused(go(sensitive), ErrorCode::Conflict, Reason::NeedsRead);

        let id = ready(r, p, &moe_core::consequences::Report { sensitive: Some(false), ..Default::default() });
        r.host(|h| h.integrating = Some(GONE));
        r.refused(go(id), ErrorCode::Conflict, Reason::IntegrateBusy);
        r.host(|h| h.integrating = None);
        std::fs::write(format!("{p}/a"), "someone is working here").unwrap();
        r.refused(go(id), ErrorCode::Conflict, Reason::CheckoutNotReady);
        assert_eq!(r.host(move |h| h.cached_card(id).map(|c| c.lane)).as_deref(), Some("ready"), "a refusal does not send the card back");
        git(p, &["checkout", "-q", "--", "a"]);

        assert_eq!(note(r, go(id)).card, id);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while r.host(|h| h.integrating.is_some()) {
            assert!(std::time::Instant::now() < end, "the integrate did not end");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(Path::new(p).join("b").is_file(), "the branch is on the base");
    });
}

/// I2, I3, I4, I5: what the Autopilot dialog writes, on both hosts.
#[test]
fn i2_to_i5_the_switches_and_the_council_are_set_on_the_daemon_too() {
    // The window's Host leaves these to the window (`settings_write.rs` tests them there), which ends in the same `write_setting`.
    let mut r = rig("1125-switches-d", false);
    let p = r.path("proj-a");
    let mut set = |cmd| match r.ask(cmd) {
        Ok(Reply::Settings(v)) => v,
        other => panic!("{other:?}"),
    };
    assert_eq!(set(Command::SetAutopilot { project: p.clone(), on: true }).autopilot, Some(true));
    assert_eq!(set(Command::SetFsd { project: p.clone(), on: true }).fsd, Some(true));
    assert_eq!(set(Command::SetGate { on: false }).gate, Some(false));
    assert_eq!(set(Command::SetGate { on: true }).gate, Some(true));
    let pick = |role: &str, agent: Option<&str>, model: Option<&str>| Command::SetCouncilPick { project: p.clone(), role: s(role), agent: agent.map(s), model: model.map(s), grade: None };
    assert_eq!(set(pick("risk", Some("codex"), None)).council["risk"], CouncilPick { agent: Some(s("codex")), model: None });
    let b = settings(&mut r, &p);
    assert!(b.fsd);
    r.refused(pick("boss", None, None), ErrorCode::BadRequest, Reason::RoleUnknown);
    r.refused(pick("risk", Some("nope"), None), ErrorCode::BadRequest, Reason::EngineUnknown);
    r.refused(pick("risk", None, Some("some-model")), ErrorCode::BadRequest, Reason::ModelNeedsEngine);
    r.refused(Command::SetAutopilot { project: s(""), on: true }, ErrorCode::BadRequest, Reason::ProjectNotFound);
}

/// I6: the decisions are read, and one is overturned once.
#[test]
fn i6_the_council_is_read_and_overturned() {
    both("council", |r, p| {
        let (card, key) = (add(p, "a"), s(p));
        let id = store::with("test: decision", move |db| db.add_council_decision(card, &key, "Which?", "A flag", "risk: A flag")).unwrap();
        let list = |r: &mut Rig| match r.ask(Command::ListCouncilDecisions { project: s(p) }) {
            Ok(Reply::CouncilDecisions(CouncilDecisions { decisions })) => decisions,
            other => panic!("{other:?}"),
        };
        let d = list(r);
        assert_eq!((d.len(), d[0].id, d[0].card, d[0].choice.as_str(), d[0].overturned), (1, id, Some(card), "A flag", false));
        r.refused(Command::ListCouncilDecisions { project: s("/nonexistent/1125") }, ErrorCode::NotFound, Reason::ProjectNotFound);
        store::with("test: overturn", move |db| db.overturn_council_decision(id)).unwrap();
        assert!(list(r)[0].overturned);
    });
    // Overturning is the window's own path there; the daemon answers it itself.
    let mut r = rig("1125-overturn-d", false);
    let p = r.path("proj-a");
    let card = add(&p, "a");
    let id = store::with("test: decision", move |db| db.add_council_decision(card, &p, "Which?", "A flag", "risk: A flag")).unwrap();
    assert!(matches!(r.ask(Command::CouncilOverturn { decision: id }), Ok(Reply::Overturned(o)) if o.overturned));
    r.refused(Command::CouncilOverturn { decision: id }, ErrorCode::Conflict, Reason::AlreadyOverturned);
    r.refused(Command::CouncilOverturn { decision: GONE }, ErrorCode::NotFound, Reason::DecisionNotFound);
}

/// I8: the rules are checked before they are written, and committed so they do not hold the next integrate.
#[test]
fn i8_the_rules_are_read_checked_and_committed() {
    both("rules", |r, p| {
        let set = |text: &str| Command::SetProjectRules { project: s(p), text: s(text) };
        let get = |r: &mut Rig| match r.ask(Command::GetProjectRules { project: s(p) }) {
            Ok(Reply::ProjectRules(ProjectRules { text })) => text,
            other => panic!("{other:?}"),
        };
        repo(p);
        assert_eq!(get(r), "", "no file");
        r.ok(set("gates = \"true\"\n"));
        r.ok(set("gates = \"true\"\n"));
        assert_eq!(get(r), "gates = \"true\"\n");
        assert!(!moe_host::orchestra::checkout_dirty(Path::new(p)));
        let commits = std::process::Command::new("git").args(["-C", p, "rev-list", "--count", "HEAD"]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&commits.stdout).trim(), "2", "one commit, and none for the same text");

        r.refused(set("gates = ["), ErrorCode::BadRequest, Reason::RulesInvalid);
        r.refused(set("gate_steps = [[\"no colon\"]]"), ErrorCode::BadRequest, Reason::RulesInvalid);
        r.host(|h| h.integrating = Some(GONE));
        r.refused(set("gates = \"false\""), ErrorCode::Conflict, Reason::IntegrateBusy);
        r.host(|h| h.integrating = None);
        std::fs::write(format!("{p}/a"), "someone is working here").unwrap();
        r.refused(set("gates = \"false\""), ErrorCode::Conflict, Reason::CheckoutNotReady);
        git(p, &["checkout", "-q", "--", "a"]);
        git(p, &["checkout", "-qb", "other"]);
        r.refused(set("gates = \"false\""), ErrorCode::Conflict, Reason::CheckoutNotReady);
        assert_eq!(get(r), "gates = \"true\"\n", "a refusal writes nothing");
        r.refused(Command::GetProjectRules { project: s("/nonexistent/1125") }, ErrorCode::NotFound, Reason::ProjectNotFound);
    });
}

/// I9: the project's decisions are listed and read.
#[test]
fn i9_the_adrs_are_listed_and_read() {
    both("adrs", |r, p| {
        std::fs::create_dir_all(format!("{p}/docs/adr")).unwrap();
        let text = "# 7. Use a flag\n\nStatus: accepted\n";
        std::fs::write(format!("{p}/docs/adr/0007-use-a-flag.md"), text).unwrap();
        let Ok(Reply::Adrs(Adrs { adrs })) = r.ask(Command::ListAdrs { project: s(p) }) else { panic!("no list") };
        assert!(matches!(adrs.as_slice(), [AdrInfo { number: 7, .. }]), "{adrs:?}");
        assert_eq!(r.ask(Command::GetAdr { project: s(p), number: 7 }), Ok(Reply::Markdown(Markdown { markdown: s(text) })));
        r.refused(Command::GetAdr { project: s(p), number: 8 }, ErrorCode::NotFound, Reason::AdrNotFound);
        r.refused(Command::ListAdrs { project: s("/nonexistent/1125") }, ErrorCode::NotFound, Reason::ProjectNotFound);
    });
}

/// S26: the base is a branch git lists in the project.
#[test]
fn s26_the_base_branch_is_chosen() {
    both("base", |r, p| {
        repo(p);
        git(p, &["branch", "develop"]);
        let base = |project: &str, branch: &str| Command::SetBaseBranch { project: s(project), branch: s(branch) };
        r.ok(base(p, "develop"));
        assert_eq!(settings(r, p).base.as_deref(), Some("develop"));
        r.refused(base(p, "nope"), ErrorCode::NotFound, Reason::BranchNotFound);
        r.refused(base("/nonexistent/1125", "main"), ErrorCode::NotFound, Reason::ProjectNotFound);
        assert_eq!(settings(r, p).base.as_deref(), Some("develop"), "a refusal changes nothing");
    });
}

/// S27: the project's sessions move, and new workers follow.
#[test]
fn s27_the_sessions_of_a_project_migrate() {
    both("migrate", |r, p| {
        let go = |scope, agent: &str| Command::MigrateSessions { project: s(p), scope, agent: s(agent), model: Some(s("some-model")) };
        r.refused(go(MigrateScope::Orchestrator, "codex"), ErrorCode::Conflict, Reason::NothingToChange);
        let dir = std::path::PathBuf::from(p);
        let all = r.host(move |h| {
            h.insert_session(moe_acp::AgentKind::Claude, dir.clone(), None, None, moe_core::Level::Off, "default");
            // The rig has sessions of its own, in this project and in another.
            h.sessions.iter().filter(|s| s.cwd == dir).map(|s| s.key.clone()).collect::<Vec<_>>()
        });
        let moved = |r: &mut Rig, cmd| match r.ask(cmd) {
            Ok(Reply::Migrating(m)) => m.sessions,
            other => panic!("{other:?}"),
        };
        assert_eq!(moved(r, go(MigrateScope::Workers, "codex")), Vec::<String>::new(), "it is no worker");
        assert_eq!(settings(r, p).team["worker"], TeamPick { agent: Some(s("codex")), model: None }, "new workers follow the engine: each issue says its effort");
        assert_eq!(moved(r, go(MigrateScope::All, "claude")), all);
        r.refused(go(MigrateScope::All, "nope"), ErrorCode::BadRequest, Reason::EngineUnknown);
        r.refused(Command::MigrateSessions { project: s("/nonexistent/1125"), scope: MigrateScope::All, agent: s("codex"), model: None }, ErrorCode::NotFound, Reason::ProjectNotFound);
    });
}
