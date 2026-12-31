//! MOE-1522: what an agent may change reaches it over the real connect, when it starts and while it works, and a card does not leave its
//! worker with a file its contract does not have. The agent is a shell script that keeps what it is sent and answers nothing to a prompt.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use moe_core::contract::Contract;
use moe_host::actor::HostActor;
use moe_host::host::{AgentCommand, Host};
use moe_host::orchestra::project_key;
use moe_host::orchestra::spawn::SpawnRequest;
use serde_json::{Value, json};

fn git(d: &Path, args: &[&str]) {
    let out = std::process::Command::new("git").current_dir(d).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A repo on `main` with one commit, that Moe knows as a project with `main` as its base branch.
fn project() -> moe_tmp::TempPath {
    let d = moe_tmp::TempPath::dir("moe-1522");
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("a.rs"), "a").unwrap();
    git(&d, &["add", "."]);
    git(&d, &["commit", "-qm", "a"]);
    moe_host::orchestra::set_base_branch(&d, "main");
    moe_host::store::flush();
    d
}

struct Agent(moe_tmp::TempPath);

impl Agent {
    fn new() -> Self {
        let dir = moe_tmp::TempPath::dir("moe-1522-agent");
        let script = r#"while read -r l; do
  printf '%s\n' "$l" >> "$0.lines"
  id=$(printf '%s' "$l" | sed -n 's/^.*"id":\([0-9][0-9]*\).*$/\1/p')
  case "$l" in
    *'"session/new"'*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"sessionId":"s1"}}' ;;
    *'"session/prompt"'*) ;;
    *) echo '{"jsonrpc":"2.0","id":'$id',"result":{"protocolVersion":1}}' ;;
  esac
done"#;
        std::fs::write(dir.join("agent.sh"), script).unwrap();
        Self(dir)
    }

    fn command(&self) -> AgentCommand {
        AgentCommand { bin: "/bin/sh".into(), args: vec![self.0.join("agent.sh").display().to_string()] }
    }

    /// The params of the first request `method` the agent got that `is` so.
    fn got(&self, method: &str, is: impl Fn(&Value) -> bool) -> Value {
        let from = Instant::now();
        loop {
            let lines = std::fs::read_to_string(self.0.join("agent.sh.lines")).unwrap_or_default();
            let all = lines.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
            if let Some(v) = all.filter(|v| v["method"] == method).map(|v| v["params"].clone()).find(&is) {
                return v;
            }
            assert!(from.elapsed() < Duration::from_mins(1), "the agent never got {method}: {lines}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn a_helper_has_its_contract_when_it_starts_and_another_while_it_works() {
    let (p, agent) = (project(), Agent::new());
    // Nothing but the script holds a contract, whatever the person chose for new conversations.
    moe_host::script_only::set_enabled(false);
    let mut host = Host::new();
    host.agent_command = Some(agent.command());
    let boss = host.insert_session(moe_acp::AgentKind::Claude, p.to_path_buf(), None, None, moe_core::Level::Off, "bypassPermissions");
    let actor = HostActor::start(host);
    let h = actor.handle();
    let ask = |args: Value| h.test_call("helper", move |host| host.helper(boss, &args)).unwrap();
    ask(json!({"name": "Ler", "prompt": "leia"})).unwrap();
    let meta = agent.got("session/new", |_| true)["_meta"]["moe"].clone();
    assert_eq!((&meta["contract"], &meta["script"], &meta["commits"]), (&json!({"files": [], "never": []}), &json!(true), &json!(false)));
    let prompt = agent.got("session/prompt", |_| true)["prompt"].to_string();
    assert!(prompt.contains("you may change NO file") && prompt.contains("leia"), "{prompt}");
    ask(json!({"name": "Ler", "files": ["docs/"], "never": ["Bash(git stash*)"]})).unwrap();
    let now = agent.got("_moe/contract", |p| p["contract"]["files"] != json!([]));
    assert_eq!(now, json!({"sessionId": "s1", "contract": {"files": ["docs"], "never": ["Bash(git stash*)"]}}));
}

#[test]
fn a_card_does_not_go_to_validating_with_a_file_out_of_its_contract() {
    let (p, agent) = (project(), Agent::new());
    let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: project_key(&p), title: "the card".into(), spec: "do it".into(), ..Default::default() })).unwrap();
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let (rev, report) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &report)).unwrap();
    let mut host = Host::new();
    host.agent_command = Some(agent.command());
    let actor = HostActor::start(host);
    let h = actor.handle();
    h.post(move |host| host.put_card_in_cache(&card));
    let contract = Contract { files: vec!["docs".into()], never: vec!["Bash(git push*)".into()] };
    let req = SpawnRequest { project: p.to_path_buf(), card: id, brief: "make it so".into(), acknowledged: false, agent: None, model: None, from: None, free: None, queue: None, contract: Some(contract.clone()) };
    let rx = h.test_call("spawn", move |host| host.spawn_worker(req)).unwrap();
    let said: Value = serde_json::from_str(&futures::executor::block_on(rx).unwrap().unwrap()).unwrap();
    let prompt = agent.got("session/prompt", |_| true)["prompt"].to_string();
    assert!(prompt.contains("make it so") && prompt.contains("you may change docs only") && prompt.contains("You never do: Bash(git push*)"), "{prompt}");
    let meta = agent.got("session/new", |_| true)["_meta"]["moe"].clone();
    assert_eq!((&meta["contract"], &meta["commits"]), (&json!(contract), &json!(true)), "it has a branch to commit on");
    moe_host::store::flush();
    assert_eq!(moe_host::contract::last_of(id), Some(contract), "whoever starts it again gives the same");

    let copy = PathBuf::from(said["worktree"].as_str().unwrap());
    let (key, epoch) = (said["session_id"].as_str().unwrap().to_string(), said["epoch"].clone());
    let token = moe_host::store::with("test: token", |db| db.ensure_session_token(&key, "none")).unwrap();
    let moved = |note: &str| {
        let (key, token, args) = (key.clone(), token.clone(), json!({"card": id, "lane": "validating", "epoch": epoch, "note": note}));
        let a = args.clone();
        let prep = h.test_call("prepare", move |host| host.mcp_prepare("board_move", &a, Some(&key), Some(&token))).unwrap();
        assert!(prep.refused.is_ok(), "{:?}", prep.refused);
        smol::block_on(moe_host::mcp_serve::serve_prepared(h.clone(), "board_move".into(), args, prep)).unwrap().text
    };
    std::fs::create_dir_all(copy.join("docs")).unwrap();
    std::fs::write(copy.join("docs/café.md"), "x").unwrap();
    git(&copy, &["add", "."]);
    git(&copy, &["commit", "-qm", "in"]);
    assert_eq!(moe_host::contract::handed_over(id), Ok(()), "a file of it, whatever its name");
    // Moved into the folder: it is gone from where it was.
    git(&copy, &["mv", "a.rs", "docs/a.rs"]);
    git(&copy, &["commit", "-qm", "out"]);
    let e = moved("no decision").unwrap_err();
    assert!(e.starts_with("the branch changed a.rs, and the contract of this card lets it change docs only"), "{e}");
    moe_host::store::flush();
    assert_eq!(moe_host::store::with("test: card", |db| db.card(id)).unwrap().lane, "building");
    // The way out it was told.
    assert!(e.contains("git restore --staged --source="), "{e}");
    git(&copy, &["restore", "--staged", "--source=main", "--", "a.rs"]);
    git(&copy, &["commit", "-qm", "back"]);
    assert_eq!(moe_host::contract::handed_over(id), Ok(()));
    let e = moved("").unwrap_err();
    assert!(e.contains("say what was decided first"), "past the contract, the next rule: {e}");
}
