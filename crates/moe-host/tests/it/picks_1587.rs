//! MOE-1587: one rule for who does the work, a test for each of its lines, with the three engines. The settings are written through a real
//! client of the hub, and the made-up values of an older Moe straight into the store.

use moe_acp::AgentKind::{self, Agy, Claude, Codex};
use moe_host::limits::{LimitWindow, PlanLimits};
use moe_host::orchestra::picks::{Role, Runs};
use moe_host::orchestra::spawn::SpawnRequest;
use moe_host::orchestra::{project_key, set_global_pick, set_project_pick};
use moe_proto::{BoardSettings, Command, Preference, Preferences, Reply};
use std::path::{Path, PathBuf};

use crate::stage2_1124::{Rig, rig, s};

const ENGINES: [AgentKind; 3] = [Claude, Codex, Agy];

fn set(preference: Preference) -> Command {
    Command::SetPreference { preference }
}

fn prefs(r: &mut Rig) -> Preferences {
    match r.ask(Command::GetPreferences) {
        Ok(Reply::Preferences(p)) => p,
        other => panic!("{other:?}"),
    }
}

fn board(r: &mut Rig, p: &str) -> BoardSettings {
    match r.ask(Command::GetBoardSettings { project: s(p) }) {
        Ok(Reply::BoardSettings(b)) => b,
        other => panic!("{other:?}"),
    }
}

fn team(r: &mut Rig, p: &str, role: &str, agent: Option<AgentKind>, grade: Option<&str>) {
    r.ok(Command::SetTeamPick { project: s(p), role: s(role), agent: agent.map(|a| s(a.code())), model: None, grade: grade.map(s) });
}

/// A model of its own name for each grade of each engine but Claude, which has them.
fn table(r: &mut Rig) {
    for grade in ["lite", "normal", "hard", "extreme"] {
        for engine in [Codex, Agy] {
            r.ok(set(Preference::ProfileModel { grade: s(grade), engine: s(engine.code()), model: Some(format!("{}-{grade}", engine.code())) }));
        }
    }
}

fn model_of(engine: AgentKind, grade: &str) -> Option<String> {
    let claude = moe_core::grade::GRADES.iter().find(|g| g.0 == grade).unwrap().1;
    Some(if engine == Claude { claude.to_string() } else { format!("{}-{grade}", engine.code()) })
}

/// From 0 to 1 of the five hours of each.
fn used(r: &Rig, all: [(AgentKind, f32); 3]) {
    r.host(move |h| {
        for (agent, utilization) in all {
            let five_hour = Some(LimitWindow { utilization, resets_at: Some(moe_db::now() + 600), status: None });
            h.profile_limits.insert((agent, None), PlanLimits { five_hour, ..PlanLimits::default() });
        }
    });
}

fn next(r: &Rig, project: &str, role: Role) -> Runs {
    let project = PathBuf::from(project);
    r.host(move |h| h.role_runs(Some(&project), role, Claude))
}

/// Line 1: a chosen engine is for all the role does, however spent its plan is. Automatic is who comes first for the profile, and the spare
/// one past 80%.
#[test]
fn a_chosen_engine_is_for_all_the_role_does_and_automatic_has_a_reserve() {
    let mut r = rig("1587-engine", false);
    let p = r.path("proj-a");
    table(&mut r);
    used(&r, [(Claude, 0.95), (Codex, 0.95), (Agy, 0.95)]);
    for engine in ENGINES {
        for (name, role) in [("orchestrator", Role::Orchestrator), ("reviewer", Role::Reviewer)] {
            team(&mut r, &p, name, Some(engine), Some("hard"));
            let runs = next(&r, &p, role);
            assert_eq!((runs.agent, runs.model, runs.spent, runs.reserve), (engine, model_of(engine, "hard"), None, None), "{name}");
        }
    }
    for (first, spare) in [(Claude, Codex), (Codex, Agy), (Agy, Claude)] {
        r.ok(set(Preference::ProfileEngine { grade: s("normal"), spare: false, engine: Some(s(first.code())) }));
        r.ok(set(Preference::ProfileEngine { grade: s("normal"), spare: true, engine: Some(s(spare.code())) }));
        team(&mut r, &p, "reviewer", None, Some("normal"));
        used(&r, [(Claude, 0.1), (Codex, 0.1), (Agy, 0.1)]);
        let runs = next(&r, &p, Role::Reviewer);
        assert_eq!((runs.agent, runs.model, runs.spent, runs.reserve), (first, model_of(first, "normal"), None, Some(spare)));
        let full = |a| if a == first { 0.83 } else { 0.1 };
        used(&r, [(Claude, full(Claude)), (Codex, full(Codex)), (Agy, full(Agy))]);
        let runs = next(&r, &p, Role::Reviewer);
        assert_eq!((runs.agent, runs.model, runs.spent), (spare, model_of(spare, "normal"), Some((first, 83))));
    }
}

/// Line 2: the orchestrator and the reviewers have an engine and a profile, and the reviewers begin as normal.
#[test]
fn the_orchestrator_and_the_reviewers_have_an_engine_and_a_profile() {
    let mut r = rig("1587-roles", false);
    let p = r.path("proj-a");
    table(&mut r);
    used(&r, [(Claude, 0.1), (Codex, 0.1), (Agy, 0.1)]);
    let was = next(&r, &p, Role::Reviewer);
    assert_eq!((was.agent, was.model, was.grade), (Claude, model_of(Claude, "normal"), Some("normal")));
    let was = next(&r, &p, Role::Orchestrator);
    assert_eq!((was.agent, was.model, was.grade), (Claude, None, None), "nobody chose: the engine's own model, as before");
    for engine in ENGINES {
        for grade in ["lite", "normal", "hard", "extreme"] {
            team(&mut r, &p, "orchestrator", Some(engine), Some(grade));
            let now = board(&mut r, &p).next["orchestrator"].clone();
            assert_eq!((now.agent.as_str(), now.model, now.grade), (engine.code(), model_of(engine, grade), Some(s(grade))));
        }
        // For every project, where this one says nothing.
        r.ok(set(Preference::RoleAgent { role: s("orchestrator"), agent: Some(s(engine.code())) }));
        r.ok(set(Preference::RoleGrade { role: s("orchestrator"), grade: Some(s("lite")) }));
        let all = prefs(&mut r).next["orchestrator"].clone();
        assert_eq!((all.agent.as_str(), all.model), (engine.code(), model_of(engine, "lite")));
    }
}

/// Line 4: a model an older Moe saved is the profile it belongs to, or keeps its own name until changed; the executors' is not used any more
/// and that is said once. Nothing saved is deleted.
#[test]
fn a_model_saved_before_is_read_and_nothing_is_deleted() {
    let mut r = rig("1587-saved", false);
    let p = r.path("proj-a");
    let path = PathBuf::from(&p);
    table(&mut r);
    for engine in ENGINES {
        set_project_pick(&path, "reviewer_agent", Some(engine.code()));
        set_project_pick(&path, "reviewer_model", model_of(engine, "hard").as_deref());
        let runs = next(&r, &p, Role::Reviewer);
        assert_eq!((runs.agent, runs.model, runs.grade), (engine, model_of(engine, "hard"), Some("hard")));
        set_project_pick(&path, "reviewer_model", Some("an-old-model"));
        let runs = next(&r, &p, Role::Reviewer);
        assert_eq!((runs.agent, runs.model.as_deref(), runs.grade), (engine, Some("an-old-model"), None));
    }
    team(&mut r, &p, "reviewer", Some(Claude), Some("lite"));
    assert_eq!(next(&r, &p, Role::Reviewer).model, model_of(Claude, "lite"));
    assert_eq!(moe_host::orchestra::project_pick(&path, "reviewer_model").as_deref(), Some("an-old-model"), "it stays");

    set_global_pick("worker_agent", Some("codex"));
    set_global_pick("worker_model", Some("an-old-worker"));
    assert_eq!(prefs(&mut r).dropped_model.as_deref(), Some("an-old-worker"));
    assert_eq!(board(&mut r, &p).dropped_model.as_deref(), Some("an-old-worker"));
    r.ok(set(Preference::ExecutorModelSeen { project: None }));
    assert_eq!((prefs(&mut r).dropped_model, board(&mut r, &p).dropped_model), (None, None));
    assert_eq!(moe_host::orchestra::global_pick("worker_model").as_deref(), Some("an-old-worker"), "it stays");

    // The grades an older Moe saved, each with one engine and one model, are that engine's cells.
    set_global_pick("extreme_agent", Some("agy"));
    set_global_pick("extreme_model", Some("an-old-extreme"));
    set_global_pick("extreme_model_agy", None);
    assert_eq!(prefs(&mut r).profiles["extreme"]["agy"], "an-old-extreme");
    r.ok(set(Preference::ProfileEngine { grade: s("extreme"), spare: false, engine: Some(s("codex")) }));
    let now = prefs(&mut r);
    assert_eq!((now.profiles["extreme"]["agy"].as_str(), now.profiles["extreme"]["codex"].as_str()), ("an-old-extreme", "codex-extreme"));
}

fn git(d: &Path, args: &[&str]) {
    let out = std::process::Command::new("git").current_dir(d).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// An inbox card with its consequences report on file, so the gate asks nobody.
fn card(project: &str, model: Option<&str>) -> moe_db::Card {
    let new = moe_db::NewCard { project: project_key(Path::new(project)), title: "Fix the scroll".into(), spec: "do it".into(), ..Default::default() };
    let id = moe_host::store::with("test: add card", |db| db.add_card(&new)).unwrap();
    if let Some(model) = model.map(str::to_string) {
        moe_host::store::with("test: effort", move |db| db.set_card_model(id, Some(&model), None)).unwrap();
    }
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).unwrap();
    card
}

/// The engine and the model of the worker that starts on the card, and the effort then written on it.
fn start(r: &Rig, project: &str, card: moe_db::Card, asked: Option<&str>) -> (AgentKind, Option<String>, Option<String>) {
    let (id, asked) = (card.id, asked.map(str::to_string));
    let request = SpawnRequest { project: PathBuf::from(project), card: id, brief: "make it so".into(), agent: None, model: asked, from: None, free: None, queue: None, contract: None };
    let reply = r.host(move |h| {
        h.put_card_in_cache(&card);
        h.spawn_worker(request)
    });
    futures::executor::block_on(reply).unwrap().unwrap();
    let on = r.host(move |h| h.sessions.iter().find(|s| s.card_id == Some(id)).map(|s| (s.agent, s.model.clone())).unwrap());
    let written = moe_host::store::with("test: effort", move |db| db.card(id)).unwrap().model;
    (on.0, on.1, written)
}

/// Line 3: the executors have only an engine. The effort is the issue's, normal with none, and what spawn_worker asks for is written on it.
#[test]
fn the_executors_have_an_engine_and_each_issue_says_its_effort() {
    let mut r = rig("1587-executors", false);
    let p = r.path("proj-a");
    git(Path::new(&p), &["init", "-q", "-b", "main"]);
    git(Path::new(&p), &["commit", "-qm", "a", "--allow-empty"]);
    moe_host::orchestra::set_base_branch(Path::new(&p), "main");
    moe_host::orchestra::set_wip_limit(Path::new(&p), 10);
    table(&mut r);
    used(&r, [(Claude, 0.95), (Codex, 0.1), (Agy, 0.1)]);
    for engine in ENGINES {
        team(&mut r, &p, "worker", Some(engine), None);
        assert_eq!(start(&r, &p, card(&p, None), None), (engine, model_of(engine, "normal"), None));
        assert_eq!(start(&r, &p, card(&p, Some("hard")), None), (engine, model_of(engine, "hard"), Some(s("hard"))));
        assert_eq!(start(&r, &p, card(&p, Some("hard")), Some("lite")), (engine, model_of(engine, "lite"), Some(s("lite"))));
        // A Claude model that is a profile's is that profile, on whichever engine.
        assert_eq!(start(&r, &p, card(&p, None), Some("opus")).1, model_of(engine, "hard"));
    }
}

/// Line 5: what "today" says is what the next one starts on.
#[test]
fn today_says_what_starts() {
    let mut r = rig("1587-today", false);
    let p = r.path("proj-a");
    table(&mut r);
    used(&r, [(Claude, 0.9), (Codex, 0.1), (Agy, 0.1)]);
    r.ok(set(Preference::ProfileEngine { grade: s("hard"), spare: true, engine: Some(s("codex")) }));
    r.ok(set(Preference::ProfileEngine { grade: s("hard"), spare: false, engine: Some(s("claude")) }));
    team(&mut r, &p, "orchestrator", None, Some("hard"));
    let today = board(&mut r, &p).next["orchestrator"].clone();
    assert_eq!((today.agent.as_str(), today.model.as_deref(), today.spent.as_deref(), today.percent), ("codex", Some("codex-hard"), Some("claude"), 90));
    let path = PathBuf::from(&p);
    let started = r.host(move |h| {
        let id = h.start_coordinator(&path, None).unwrap();
        let s = h.session(id).unwrap();
        (s.agent, s.model.clone())
    });
    assert_eq!(started, (Codex, Some(s("codex-hard"))));
}
