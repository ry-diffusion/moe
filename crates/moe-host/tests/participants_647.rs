//! Card #647: a project joins a group chat as a participant ("@Projeto A faz isso"). Same harness as `bots_616.rs`.
//!
//! (Harness copied from card #616.) Card #616 (ADR 0083): "@Bot text" is answered in the same conversation. The connect is the real one; only the agent is fake
//! (`Host::agent_command`): a shell script that speaks ACP, writes every prompt it gets to `prompts.txt` and answers with one text chunk.
//! The store is the in-memory one (`test_db.rs`). A test waits on the Host's own changes with a timeout, never with a sleep.
//! What a fake agent cannot do is call a tool: where the card is made, the test calls `board_add` as the helper's session, through the same
//! role guard and handler the real agent's MCP call takes (`mcp_prepare` then `serve_prepared`).
// The fake agent (or gh) is a /bin/sh script: unix only.
#![cfg(unix)]

use futures::StreamExt as _;
use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{AgentCommand, Change, Host};
use moe_host::session::Session;
use std::time::Duration;

/// The fake agent: it answers the n-th `session/prompt` (counted across every agent of the test) with line n of `replies.txt`, or "from the
/// bot" when there is none, and ends the turn; prompts are kept in `prompts.txt`.
struct Fake {
    dir: moe_tmp::TempPath,
}

impl Fake {
    fn new(name: &str) -> Self {
        Self::with_replies(name, &[])
    }

    fn with_replies(name: &str, replies: &[&str]) -> Self {
        let dir = moe_tmp::TempPath::new(name, "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.display();
        let script = format!(
            r#"read l; echo '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1}}}}'
read l; echo '{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"s1"}}}}'
while read l; do
  case "$l" in
    *session/prompt*)
      echo "$l" >> "{d}/prompts.txt"
      id=$(echo "$l" | sed 's/.*"id":\([0-9]*\).*/\1/')
      n=$(wc -l < "{d}/prompts.txt" | tr -d ' ')
      r=$(sed -n "${{n}}p" "{d}/replies.txt")
      [ -z "$r" ] && r="from the bot"
      echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"'"$r"'"}}}}}}}}'
      echo '{{"jsonrpc":"2.0","id":'$id',"result":{{"stopReason":"end_turn"}}}}' ;;
  esac
done"#
        );
        std::fs::write(dir.join("agent.sh"), script).unwrap();
        std::fs::write(dir.join("replies.txt"), replies.join("\n") + "\n").unwrap();
        Self { dir }
    }

    fn command(&self) -> AgentCommand {
        AgentCommand { bin: "/bin/sh".into(), args: vec![self.dir.join("agent.sh").display().to_string()] }
    }

    fn prompts(&self) -> String {
        std::fs::read_to_string(self.dir.join("prompts.txt")).unwrap_or_default()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn conversation(fake: &Fake) -> Session {
    let mut s = Session::new(1, AgentKind::Claude, fake.dir.to_path_buf(), Level::Off);
    s.key = "main-616".into();
    s.title = "A new feature".into();
    s.t.items.push(Item::User { text: "let us talk about the export feature".into(), images: vec![], files: vec![], at: 0, system: None });
    s.t.items.push(Item::Agent { text: "It should write CSV and JSON.".into(), images: vec![] });
    s
}

fn start(fake: &Fake) -> (HostActor, HostHandle) {
    let mut host = Host::new();
    host.agent_command = Some(fake.command());
    // The conversation is session 1 by hand; the Host numbers the helpers from here on.
    host.next_id.store(100, std::sync::atomic::Ordering::Relaxed);
    host.sessions.push(conversation(fake));
    let actor = HostActor::start(host);
    let h = actor.handle();
    (actor, h)
}

fn items(h: &HostHandle) -> Vec<Item> {
    h.test_read("items", |host| host.session(1).map_or_default(|s| s.t.items.iter().cloned().collect())).unwrap()
}

/// What the desktop shell does with every connection the Host reports (`apply_connected`): it listens to the agent and hands each event
/// to the Host (`take_event`), which folds it into the transcript. A Host with no shell has no one to do it, so the test is the shell.
fn pump(h: &HostHandle) {
    let connected = h.test_read("done", |host| host.take_done().connected).unwrap();
    for c in connected {
        let (h, sid, generation, mut events) = (h.clone(), c.sid, c.generation, c.events);
        std::thread::Builder::new()
            .name("moe-test-events".into())
            .spawn(move || {
                while let Some(ev) = futures::executor::block_on(events.next()) {
                    let _ = h.test_call("event", move |host| host.take_event(sid, generation, ev, moe_i18n::Lang::detect()));
                }
            })
            .unwrap();
    }
}

/// Waits until the conversation holds `n` replies (or errors), or fails after a timeout.
fn wait_replies(h: &HostHandle, changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>, n: usize) {
    loop {
        pump(h);
        if items(h).iter().filter(|i| matches!(i, Item::BotReply { .. } | Item::Error { .. })).count() >= n {
            return;
        }
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "timed out: the bot never answered");
    }
}


fn project_dir(fake: &Fake) -> std::path::PathBuf {
    let p = fake.dir.join("Projeto A");
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn children(h: &HostHandle) -> Vec<(u64, std::path::PathBuf, String)> {
    h.test_read("children", |host| host.sessions.iter().filter(|s| s.parent == Some(1)).map(|s| (s.id, s.cwd.clone(), s.role.clone())).collect()).unwrap()
}

/// "@Projeto A faz isso": the project joins the same chat. A session in the project's folder, linked to the chat, got the ask and the chat
/// so far; its answer is in the chat under the project's name. The next ask goes to the same session (also after a restart, when the Host
/// forgot its helpers), and a second project is a second session.
#[test]
fn a_project_joins_the_chat_and_keeps_its_session() {
    let fake = Fake::new("moe-647-project");
    let (_actor, h) = start(&fake);
    let a = project_dir(&fake);
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    let pa = a.clone();
    h.post(move |host| host.project_ask(1, pa, "Projeto A".into(), Some("@Projeto A faz isso".into()), "faz isso".into()));
    wait_replies(&h, &mut changes, 1);

    let got = items(&h);
    assert!(matches!(&got[2], Item::User { text, .. } if text == "@Projeto A faz isso"), "{:?}", got[2]);
    let id = moe_host::participants::participant_id(&a);
    assert!(matches!(&got[3], Item::BotReply { bot, name, text, .. } if *bot == id && name == "Projeto A" && text == "from the bot"), "{:?}", got[3]);
    let prompt = fake.prompts();
    assert!(prompt.contains("faz isso") && prompt.contains("the export feature") && prompt.contains("Projeto A"), "the ask and the chat so far: {prompt}");
    assert_eq!(children(&h), vec![(children(&h)[0].0, a.clone(), "chat".to_string())], "one session, in the project's folder, a normal chat, child of the chat");
    let first = children(&h)[0].0;

    // The same participant again: the same session, told only what it missed.
    let n = items(&h).len();
    let pa = a.clone();
    h.post(move |host| host.project_ask(1, pa, "Projeto A".into(), Some("@Projeto A de novo".into()), "de novo".into()));
    wait_replies(&h, &mut changes, 2);
    assert_eq!(children(&h).len(), 1, "a continuation, not a new session");
    assert!(items(&h).len() >= n + 2);
    let sent = fake.prompts();
    assert_eq!(sent.lines().count(), 2, "{sent}");
    assert!(sent.lines().nth(1).unwrap().contains("Since your last answer") && sent.lines().nth(1).unwrap().contains("de novo"), "{sent}");

    // After a restart the Host has no helpers: the chat's child session in that folder is found again.
    h.post(|host| host.bot_helpers.clear());
    let pa = a.clone();
    h.post(move |host| host.project_ask(1, pa, "Projeto A".into(), Some("@Projeto A mais uma".into()), "mais uma".into()));
    wait_replies(&h, &mut changes, 3);
    assert_eq!(children(&h).len(), 1, "found again, not started again");
    assert_eq!(children(&h)[0].0, first);
    let mode = h.test_read("perm mode", move |host| host.session(first).map(|s| s.perm_mode.clone())).unwrap();
    assert_eq!(mode.as_deref(), Some(moe_host::bot_reply::PROJECT_PERM_MODE), "a project in the chat approves its own tools");
    assert!(fake.prompts().lines().nth(2).unwrap().contains("Since your last answer"), "{}", fake.prompts());

    // Another project is another participant, with its own session.
    let b = fake.dir.join("Projeto B");
    std::fs::create_dir_all(&b).unwrap();
    let pb = b.clone();
    h.post(move |host| host.project_ask(1, pb, "Projeto B".into(), None, "oi".into()));
    wait_replies(&h, &mut changes, 4);
    let kids = children(&h);
    assert_eq!(kids.len(), 2);
    assert!(kids.iter().any(|k| k.1 == b));
}

/// A project that answers "@Fujoshi ..." hands the chat to her (the path of #616, with the chat's participants), and she answers in the chat.
#[test]
fn a_project_may_quote_the_fujoshi_and_she_answers() {
    let fake = Fake::with_replies("moe-647-quote", &["@Fujoshi o que achas?"]);
    let (_actor, h) = start(&fake);
    let a = project_dir(&fake);
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(move |host| host.project_ask(1, a, "Projeto A".into(), Some("@Projeto A pergunta a ela".into()), "pergunta a ela".into()));
    wait_replies(&h, &mut changes, 2);
    let replies: Vec<String> = items(&h).iter().filter_map(|i| if let Item::BotReply { name, .. } = i { Some(name.clone()) } else { None }).collect();
    assert_eq!(replies, ["Projeto A", "Fujoshi"]);
}

/// And the other way: the Fujoshi answers with a line that starts with a project's name; that project is asked in the same chat.
#[test]
fn the_fujoshi_may_call_a_project_in() {
    let fake = Fake::with_replies("moe-647-call", &["@Projeto A confere isso"]);
    let (_actor, h) = start(&fake);
    let a = project_dir(&fake);
    let pa = a.clone();
    h.post(move |host| host.projects = vec![pa]);
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(|host| host.bot_ask(1, "fujoshi", "oi".into(), "oi".into()));
    wait_replies(&h, &mut changes, 2);
    let replies: Vec<String> = items(&h).iter().filter_map(|i| if let Item::BotReply { name, .. } = i { Some(name.clone()) } else { None }).collect();
    assert_eq!(replies, ["Fujoshi", "Projeto A"]);
    assert_eq!(children(&h).iter().filter(|c| c.1 == a).count(), 1);
    assert!(fake.prompts().contains("Fujoshi asks you: confere isso"), "{}", fake.prompts());
}
