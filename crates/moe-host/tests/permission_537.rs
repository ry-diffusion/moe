//! Card #537 (ADR 0055): a permission answered on the Host reaches the agent, in the order it was posted, and a remembered answer persists its
//! rule. The agent is a fake one (a shell script that speaks ACP over stdio and copies each line it receives to a FIFO the test reads), the
//! store is the in-memory one (`test_db.rs`). The test waits on the FIFO and the mailbox (`barrier`), never with a sleep.

use std::io::BufRead as _;

use moe_acp::{AgentKind, Client};
use moe_core::{Item, Level};
use moe_host::actor::HostActor;
use moe_host::host::Host;
use moe_host::session::Session;
use serde_json::{Value, json};

struct Fake {
    dir: moe_tmp::TempPath,
    client: std::sync::Arc<Client>,
    acp: String,
    _events: futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>,
}

impl Fake {
    /// An agent that opens a session and writes every line it receives afterwards to `got.fifo`.
    fn start(name: &str) -> Self {
        let dir = moe_tmp::TempPath::new(name, "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(
            std::process::Command::new("mkfifo")
                .arg(dir.join("got.fifo"))
                .status()
                .unwrap()
                .success()
        );
        let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read l; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
exec 3> got.fifo
while read l; do echo "$l" >&3; done"#;
        let file = dir.join("agent.sh");
        std::fs::write(&file, script).unwrap();
        let (tx, events) = futures::channel::mpsc::unbounded();
        let client =
            Client::spawn_command_with_env("/bin/sh", &[file.display().to_string()], &dir, tx, &[])
                .unwrap();
        let (acp, _) =
            futures::executor::block_on(client.open_session(&dir, vec![], json!({}))).unwrap();
        Self {
            dir,
            client,
            acp,
            _events: events,
        }
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.client.terminate();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn request(rpc: u64, tool: &str, target: &str) -> Item {
    let p = serde_json::from_value(json!({
        "rpc_id": rpc, "title": "Run", "command": target, "answer": null, "tool": tool, "target": target,
        "options": [{"id": "yes", "name": "Allow", "kind": "allow_once"}, {"id": "no", "name": "Reject", "kind": "reject_once"}]
    }))
    .unwrap();
    Item::Permission(p)
}

fn connected(fake: &Fake, items: Vec<Item>) -> Host {
    let mut s = Session::new(1, AgentKind::Claude, fake.dir.to_path_buf(), Level::Off);
    s.key = "perm-537".into();
    s.client = Some(fake.client.clone());
    s.acp_id = Some(fake.acp.clone());
    s.t.items = items.into();
    let mut h = Host::new();
    h.sessions.push(s);
    h
}

fn answer(host: &mut Host, index: usize, option: &str) -> Result<(), moe_proto::ProtoError> {
    host.answer_permission(
        "perm-537",
        None,
        index,
        Some(option.into()),
        None,
        None,
        "skipped".into(),
        &moe_i18n::I18n::new(moe_i18n::Lang::En),
    )
}

/// What the agent received: (the request id the answer is for, the option it chose), one per line read off the FIFO.
fn received(fifo: &std::path::Path, n: usize) -> Vec<(u64, String)> {
    let mut lines = std::io::BufReader::new(std::fs::File::open(fifo).unwrap()).lines();
    (0..n)
        .map(|_| {
            let v: Value =
                serde_json::from_str(&lines.next().expect("the agent got a line").unwrap())
                    .unwrap();
            (
                v["id"].as_u64().unwrap(),
                v["result"]["outcome"]["optionId"]
                    .as_str()
                    .unwrap()
                    .to_string(),
            )
        })
        .collect()
}

#[test]
fn permissions_answered_on_the_host_reach_the_agent_in_order() {
    let fake = Fake::start("moe-537-order");
    let actor = HostActor::start(connected(
        &fake,
        vec![
            request(11, "Bash", "ls"),
            request(12, "Bash", "pwd"),
            request(13, "Bash", "date"),
        ],
    ));
    let h = actor.handle();
    // Posted, never awaited: the two first, then the one the test waits for. The mailbox is FIFO, so the agent hears them in this order.
    h.post(|host| drop(answer(host, 0, "yes")));
    h.post(|host| drop(answer(host, 1, "no")));
    assert_eq!(
        h.test_call("third", |host| answer(host, 2, "yes")),
        Some(Ok(()))
    );
    h.test_read("barrier", |_| ()).expect("the actor answers");
    assert_eq!(
        received(&fake.dir.join("got.fifo"), 3),
        [
            (11, "yes".to_string()),
            (12, "no".to_string()),
            (13, "yes".to_string())
        ]
    );
    // Answered once: the same request refused the second time, and nothing more reaches the agent.
    let again = h.test_call("again", |host| answer(host, 0, "no")).unwrap();
    assert_eq!(again.unwrap_err().code, moe_proto::ErrorCode::Conflict);
}

#[test]
fn a_remembered_answer_stores_its_rule_and_the_rule_survives_a_restart() {
    let fake = Fake::start("moe-537-rule");
    let actor = HostActor::start(connected(&fake, vec![request(21, "Bash", "cargo test")]));
    let h = actor.handle();
    let done = h.test_call("remember", |host| {
        host.answer_permission(
            "perm-537",
            None,
            0,
            None,
            None,
            Some(moe_proto::Remember::Always),
            "skipped".into(),
            &moe_i18n::I18n::new(moe_i18n::Lang::En),
        )
    });
    assert_eq!(done, Some(Ok(())));
    h.test_read("barrier", |_| ()).expect("the actor answers");
    assert_eq!(
        received(&fake.dir.join("got.fifo"), 1),
        [(21, "yes".to_string())],
        "the agent was answered by the rule's verdict"
    );
    let rules = h
        .test_read("rules", |host| host.perm_rules.clone())
        .unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].tool, "Bash");
    // The restart: what a starting app loads from the store is the rule the answer saved.
    moe_host::store::flush();
    assert_eq!(moe_host::perm::load_rules(), rules);
    // The same answer to the same request does not store the rule twice.
    let again = h
        .test_call("again", |host| {
            host.answer_permission(
                "perm-537",
                None,
                0,
                None,
                None,
                Some(moe_proto::Remember::Always),
                "skipped".into(),
                &moe_i18n::I18n::new(moe_i18n::Lang::En),
            )
        })
        .unwrap();
    assert!(again.is_err());
    assert_eq!(
        h.test_read("rules", |host| host.perm_rules.len()).unwrap(),
        1
    );
}
