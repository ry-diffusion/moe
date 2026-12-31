//! Card #745 (ADR 0106): the model a spawned worker starts with: the argument, the card's model, Opus for a design card, and the refusal of a
//! model named for another engine. Same setup as `spawn_533.rs`: in-memory store, temporary repo.

use moe_host::actor::HostActor;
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
    let d = std::env::temp_dir().join(format!("moe-745-spawn-{tag}-{}", std::process::id()));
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

/// Spawns on the card and returns the reply and the model of the worker's session (if one was made).
fn spawn(card: moe_db::Card, req: SpawnRequest) -> (Result<String, String>, Option<String>, usize) {
    let id = card.id;
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    h.post(move |host| host.put_card_in_cache(&card));
    let rx = h.test_call("spawn", move |host| host.spawn_worker(req)).unwrap();
    let reply = futures::executor::block_on(rx).expect("the Host answers");
    let (model, n) = h.test_read("worker model", move |host| (host.sessions.iter().find(|s| s.card_id == Some(id)).and_then(|s| s.model.clone()), host.sessions.iter().filter(|s| s.card_id == Some(id)).count())).unwrap();
    (reply, model, n)
}

fn with_model(card: &moe_db::Card, model: &str, agent: Option<&str>) -> moe_db::Card {
    let (id, m, a) = (card.id, model.to_string(), agent.map(str::to_string));
    moe_host::store::with("test: card model", move |db| db.set_card_model(id, Some(&m), a.as_deref())).unwrap()
}

#[test]
fn a_design_card_starts_on_opus_and_a_plain_card_on_the_engine_default() {
    let p = project("design");
    let design = inbox_card(&p, "Design: new sidebar");
    let (reply, model, _) = spawn(design.clone(), request(&p, design.id));
    assert!(reply.is_ok(), "{reply:?}");
    assert_eq!(model.as_deref(), Some(moe_host::orchestra::model_pick::DESIGN_MODEL));
    let plain = inbox_card(&p, "Fix the scroll");
    let (reply, model, _) = spawn(plain.clone(), request(&p, plain.id));
    assert!(reply.is_ok(), "{reply:?}");
    assert_eq!(model, None);
}

#[test]
fn the_card_model_beats_the_design_default_and_the_spawn_argument_beats_both() {
    let p = project("order");
    let card = inbox_card(&p, "Design: tabs");
    let card = with_model(&card, "sonnet", None);
    let (reply, model, _) = spawn(card.clone(), request(&p, card.id));
    assert!(reply.is_ok(), "{reply:?}");
    assert_eq!(model.as_deref(), Some("sonnet"));
    let req = SpawnRequest { model: Some("haiku".into()), ..request(&p, card.id) };
    let (reply, model, _) = spawn(card, req);
    assert!(reply.is_ok(), "{reply:?}");
    assert_eq!(model.as_deref(), Some("haiku"));
}

#[test]
fn a_model_named_for_another_engine_is_refused_before_any_session_exists() {
    let p = project("engine");
    // The card says the worker is Codex, the spawn names a model with no engine: it is the orchestrator's (Claude).
    let card = inbox_card(&p, "Port the parser");
    let card = with_model(&card, "gpt-5", Some("codex"));
    let req = SpawnRequest { model: Some("claude-opus-5-5".into()), ..request(&p, card.id) };
    let (reply, model, sessions) = spawn(card.clone(), req);
    let err = reply.expect_err("refused");
    assert!(err.starts_with("model_engine_mismatch"), "{err}");
    assert_eq!((model, sessions), (None, 0), "no session was made");
    // The card's own model and engine agree: it goes through.
    let (reply, model, _) = spawn(card.clone(), request(&p, card.id));
    assert!(reply.is_ok(), "{reply:?}");
    assert_eq!(model.as_deref(), Some("gpt-5"));
}
