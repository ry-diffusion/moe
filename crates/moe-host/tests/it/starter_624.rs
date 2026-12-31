//! Card #624 (ADR 0086): from one sentence to a Rojo project, its first cards and a worker that starts on the first one. The agent is
//! fake (a shell script that speaks ACP); the repo and the folder are temporary.
// The fake agent (or gh) is a /bin/sh script: unix only.
#![cfg(unix)]

use moe_host::actor::HostActor;
use moe_host::host::{AgentCommand, Host};
use moe_host::orchestra::spawn::SpawnRequest;
use moe_host::starter::{self, Kind, SetupId};
use moe_i18n::Lang;
use std::path::Path;

fn git_out(d: &Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git").current_dir(d).args(args).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

#[test]
fn an_idea_becomes_a_rojo_project_with_cards_and_a_worker_that_starts() {
    let parent = moe_tmp::TempPath::new("starter-624", "");
    let agent_dir = moe_tmp::TempPath::new("starter-624-agent", "");
    std::fs::create_dir_all(&agent_dir).unwrap();
    let d = agent_dir.display();
    std::fs::write(
        agent_dir.join("agent.sh"),
        format!(
            r#"read l; echo '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1}}}}'
read l; echo '{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"s1"}}}}'
read l
echo "$l" > "{d}/prompt.txt"
echo '{{"jsonrpc":"2.0","id":3,"result":{{"stopReason":"end_turn"}}}}'
while read l; do :; done"#
        ),
    )
    .unwrap();

    let idea = "um jogo no Roblox onde você constrói uma IA";
    let plan = starter::plan(idea, &parent);
    assert_eq!(plan.kind, Kind::Roblox);
    // The plan is shown in plain words before anything exists.
    let i = moe_i18n::I18n::new(Lang::PtBr);
    let shown: Vec<String> = plan.steps.iter().map(|k| plan.text(&i, k)).collect();
    assert!(shown.iter().any(|s| s.contains("Rojo") && !s.contains("Luau") && !s.contains("git")), "{shown:?}");
    assert!(!plan.folder().exists(), "nothing is created before the yes");

    let mut host = Host::new();
    host.agent_command = Some(AgentCommand { bin: "/bin/sh".into(), args: vec![agent_dir.join("agent.sh").display().to_string()] });
    let created = starter::create_project(&plan, Lang::PtBr).expect("created");
    host.add_project(created.folder.clone());
    let f = &created.folder;

    // The folder: Rojo project, Luau sources, README, a repo with a commit on main.
    let proj: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f.join("default.project.json")).unwrap()).unwrap();
    assert_eq!(proj["tree"]["$className"], "DataModel");
    assert!(f.join("src/server/init.server.luau").is_file() && f.join("src/client/init.client.luau").is_file() && f.join("src/shared/Hello.luau").is_file());
    let readme = std::fs::read_to_string(f.join("README.md")).unwrap();
    assert!(readme.starts_with("# voce-constroi-uma-ia") && readme.contains("rojo serve") && readme.contains("Roblox Studio") && readme.contains(idea), "{readme}");
    assert_eq!(git_out(f, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    assert_eq!(git_out(f, &["status", "--porcelain"]), "");

    // The cards are on the board of the new project.
    let key = moe_host::orchestra::project_key(f);
    let cards = moe_host::store::with("test: cards", move |db| db.cards(Some(&key))).unwrap();
    assert_eq!(cards.len(), 3, "{cards:?}");
    assert_eq!(cards[0].title, "Abrir o projeto no Roblox Studio");
    assert!(cards.iter().any(|c| c.spec.contains(idea)));
    assert_eq!(created.cards.len(), 3);
    assert!(host.projects.iter().any(|p| p == f), "the folder is a project now");

    // The setup steps for the user are listed, and the one Moe can see from here answers (nothing serves rojo in the test).
    assert_eq!(SetupId::for_kind(plan.kind).len(), 5);
    assert!(!starter::rojo_serving(1));

    // Moe starts on the first card: the worker gets the brief.
    let first = cards.iter().min_by_key(|c| c.id).unwrap().clone();
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&first), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    let id = first.id;
    moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).unwrap();
    let brief = starter::brief(&plan, &i, &created.cards);
    assert!(brief.contains("Abrir o projeto no Roblox Studio") && brief.contains(idea));
    let actor = HostActor::start(host);
    let h = actor.handle();
    h.post(move |host| host.put_card_in_cache(&first));
    let req = SpawnRequest { project: f.clone(), card: id, brief: brief.clone(), acknowledged: false, agent: None, model: None, from: None, free: None, queue: None, contract: None };
    let rx = h.test_call("spawn", move |host| host.spawn_worker(req)).unwrap();
    futures::executor::block_on(rx).expect("answers").expect("spawned");
    let prompt = std::time::Instant::now();
    let seen = loop {
        if let Ok(s) = std::fs::read_to_string(agent_dir.join("prompt.txt")) && !s.is_empty() {
            break s;
        }
        assert!(prompt.elapsed().as_secs() < 30, "the agent never got the brief");
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    assert!(seen.contains("Roblox"), "{seen}");

    // A second try on the same folder is refused and touches nothing.
    let again = moe_host::starter::write_project(&plan, Lang::PtBr);
    assert!(matches!(again, Err(starter::CreateError::Exists(_))));
}
