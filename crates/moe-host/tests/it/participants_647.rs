//! Card #647: a project joins a group chat as a participant ("@Projeto A faz isso"). Card #669: the ask goes to the project's orchestrator (its
//! coordinator session) and comes back through `chat_reply`, or as the final words of the turn that took it. Same harness as `bots_616.rs`;
//! a file `hold` in the fake agent's folder keeps its turn open, so a test can act while the orchestrator is "in the middle of" a turn.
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
use moe_host::mcp_serve::serve_prepared;
use serde_json::json;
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
      while [ -e "{d}/hold" ]; do sleep 0.05; done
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

fn children(h: &HostHandle) -> Vec<u64> {
    h.test_read("children", |host| host.sessions.iter().filter(|s| s.parent == Some(1)).map(|s| s.id).collect()).unwrap()
}

/// The coordinators the Host has: (id, folder).
fn coordinators(h: &HostHandle) -> Vec<(u64, std::path::PathBuf)> {
    h.test_read("coordinators", |host| host.sessions.iter().filter(|s| s.role == "coordinator").map(|s| (s.id, s.cwd.clone())).collect()).unwrap()
}

fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let start = std::time::Instant::now();
    while !ok() {
        assert!(start.elapsed() < Duration::from_secs(30), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A call to the sessions MCP as session `key`, through the same proof, role guard and handler a real agent's call takes.
fn call(h: &HostHandle, tool: &'static str, key: &str, args: serde_json::Value) -> Result<String, String> {
    moe_host::store::flush();
    let k = key.to_string();
    let token = moe_host::store::with("test: tokens", |db| db.session_tokens()).unwrap().into_iter().find(|(key_, _)| *key_ == k).map(|(_, t)| t);
    let a = args.clone();
    let prep = h.test_call("prepare", move |host| host.mcp_prepare(tool, &a, Some(&k), token.as_deref())).expect("the actor answers");
    futures::executor::block_on(serve_prepared(h.clone(), tool.into(), args, prep)).expect("the tool is served").text
}

fn key_of(h: &HostHandle, sid: u64) -> String {
    h.test_read("key", move |host| host.session(sid).unwrap().key.clone()).unwrap()
}

fn chat_key(h: &HostHandle) -> String {
    key_of(h, 1)
}

/// "@Projeto A faz isso": the ask reaches the project's orchestrator, not a new session in the project's folder. The project has none, so one
/// is created (role coordinator, the project's folder, the same session the Orchestrator screen shows); its answer is in the chat under the
/// project's name. The next ask goes to the same coordinator (also after a restart, when the Host forgot its helpers), told only what it
/// missed; a second project is a second coordinator; and no session is a child of the chat.
#[test]
fn the_ask_reaches_the_projects_coordinator_and_one_is_created_when_there_is_none() {
    let fake = Fake::new("moe-669-create");
    let (_actor, h) = start(&fake);
    let a = project_dir(&fake);
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    assert_eq!(coordinators(&h).len(), 0);
    let pa = a.clone();
    h.post(move |host| host.project_ask(1, pa, "Projeto A".into(), Some("@Projeto A faz isso".into()), "faz isso".into()));
    wait_replies(&h, &mut changes, 1);

    let got = items(&h);
    assert!(matches!(&got[2], Item::User { text, .. } if text == "@Projeto A faz isso"), "{:?}", got[2]);
    let id = moe_host::participants::participant_id(&a);
    assert!(matches!(&got[3], Item::BotReply { bot, name, text, .. } if *bot == id && name == "Projeto A" && text == "from the bot"), "{:?}", got[3]);
    let prompt = fake.prompts();
    assert!(prompt.contains("group chat") && prompt.contains("A new feature") && prompt.contains("asked by the user"), "marked as from the chat, with its name and who asked: {prompt}");
    assert!(prompt.contains("faz isso") && prompt.contains("the export feature") && prompt.contains("chat_reply"), "the ask, the chat so far and how to answer: {prompt}");
    let coords = coordinators(&h);
    assert_eq!(coords.len(), 1, "one coordinator was created");
    assert_eq!(coords[0].1, a, "in the project's folder");
    assert!(children(&h).is_empty(), "no session child of the chat: nothing runs in the project's folder besides its orchestrator");
    let cid = coords[0].0;

    // The same participant again: the same coordinator, told only what it missed.
    let pa = a.clone();
    h.post(move |host| host.project_ask(1, pa, "Projeto A".into(), Some("@Projeto A de novo".into()), "de novo".into()));
    wait_replies(&h, &mut changes, 2);
    assert_eq!(coordinators(&h), vec![(cid, a.clone())], "a continuation, not a new coordinator");
    let sent = fake.prompts();
    assert_eq!(sent.lines().count(), 2, "{sent}");
    assert!(sent.lines().nth(1).unwrap().contains("Since your last answer") && sent.lines().nth(1).unwrap().contains("de novo"), "{sent}");

    // After a restart the Host has no memory of what the orchestrator was told: it is found again, and told from the project's last reply.
    h.post(|host| host.chat_seen.clear());
    let pa = a.clone();
    h.post(move |host| host.project_ask(1, pa, "Projeto A".into(), Some("@Projeto A mais uma".into()), "mais uma".into()));
    wait_replies(&h, &mut changes, 3);
    assert_eq!(coordinators(&h), vec![(cid, a.clone())]);
    assert!(fake.prompts().lines().nth(2).unwrap().contains("Since your last answer"), "{}", fake.prompts());

    // Another project is another participant, with its own orchestrator.
    let b = fake.dir.join("Projeto B");
    std::fs::create_dir_all(&b).unwrap();
    let pb = b.clone();
    h.post(move |host| host.project_ask(1, pb, "Projeto B".into(), None, "oi".into()));
    wait_replies(&h, &mut changes, 4);
    assert_eq!(coordinators(&h).len(), 2);
    assert!(coordinators(&h).iter().any(|k| k.1 == b));
    assert_eq!(children(&h).len(), 0);
}

/// A project that already has a coordinator gets the ask in that session: nothing is created, the request waits behind what it does.
#[test]
fn an_existing_coordinator_gets_the_ask() {
    let fake = Fake::new("moe-669-existing");
    let (_actor, h) = start(&fake);
    let a = project_dir(&fake);
    let pa = a.clone();
    h.post(move |host| {
        let mut s = Session::new(50, AgentKind::Claude, pa, Level::Off);
        s.role = "coordinator".into();
        s.key = "coord-a".into();
        host.sessions.push(s);
    });
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(move |host| host.project_ask(1, a, "Projeto A".into(), Some("@Projeto A oi".into()), "oi".into()));
    wait_replies(&h, &mut changes, 1);
    assert_eq!(coordinators(&h).len(), 1, "the one that was there");
    let seen = h.test_read("items", |host| host.session(50).unwrap().t.items.iter().filter_map(|i| if let Item::User { text, .. } = i { Some(text.clone()) } else { None }).collect::<Vec<_>>()).unwrap();
    assert!(seen.iter().any(|t| t.contains("group chat") && t.contains("oi")), "it got the request as a note: {seen:?}");
}

/// The orchestrator answers with `chat_reply` while its turn goes on: the text is the project's reply in the chat, the "is typing" line
/// follows the request, and the end of the turn adds nothing.
#[test]
fn chat_reply_posts_the_text_under_the_projects_name() {
    let fake = Fake::new("moe-669-reply");
    std::fs::write(fake.dir.join("hold"), "").unwrap();
    let (_actor, h) = start(&fake);
    let a = project_dir(&fake);
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    let pa = a.clone();
    h.post(move |host| host.project_ask(1, pa, "Projeto A".into(), Some("@Projeto A status?".into()), "status?".into()));
    wait_for("the request reaches the agent", || {
        pump(&h);
        !fake.prompts().is_empty()
    });
    let (cid, _) = coordinators(&h)[0].clone();
    let typing = h.test_read("typing", move |host| host.session(cid).unwrap().handling_chats.clone()).unwrap();
    assert_eq!(typing, [1], "the orchestrator is handling this chat's request: the chat shows the project as typing");

    let ck = key_of(&h, cid);
    let out = call(&h, "chat_reply", &ck, json!({"chat": chat_key(&h), "text": "Tudo em dia: 3 cards no ar."}));
    assert!(out.is_ok(), "{out:?}");
    let id = moe_host::participants::participant_id(&a);
    let got = items(&h);
    assert!(matches!(got.last(), Some(Item::BotReply { bot, name, text, .. }) if *bot == id && name == "Projeto A" && text == "Tudo em dia: 3 cards no ar."), "{:?}", got.last());
    let typing = h.test_read("typing", move |host| host.session(cid).unwrap().handling_chats.clone()).unwrap();
    assert!(typing.is_empty(), "answered: no longer typing");
    // Calling it again has nothing to answer.
    assert!(call(&h, "chat_reply", &ck, json!({"chat": chat_key(&h), "text": "outra"})).is_err());

    // The turn ends: its words are not posted on top of the answer.
    std::fs::remove_file(fake.dir.join("hold")).unwrap();
    wait_for("the turn ends", || {
        pump(&h);
        !h.test_read("running", move |host| host.session(cid).unwrap().running).unwrap()
    });
    let _ = &mut changes;
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(items(&h).iter().filter(|i| matches!(i, Item::BotReply { .. })).count(), 1, "{:?}", items(&h));
}

/// With no `chat_reply`, the final words of the turn that handled the request are the project's reply.
#[test]
fn without_chat_reply_the_final_text_of_the_turn_is_the_answer() {
    let fake = Fake::with_replies("moe-669-fallback", &["Resposta final do turno."]);
    let (_actor, h) = start(&fake);
    let a = project_dir(&fake);
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(move |host| host.project_ask(1, a, "Projeto A".into(), Some("@Projeto A e aí?".into()), "e aí?".into()));
    wait_replies(&h, &mut changes, 1);
    assert!(matches!(items(&h).last(), Some(Item::BotReply { name, text, .. }) if name == "Projeto A" && text == "Resposta final do turno."), "{:?}", items(&h).last());
}

/// Only an orchestrator may call `chat_reply`; a long text and a pile of requests are bounded.
#[test]
fn chat_reply_is_for_coordinators_and_is_bounded() {
    let fake = Fake::new("moe-669-limits");
    std::fs::write(fake.dir.join("hold"), "").unwrap();
    let (_actor, h) = start(&fake);
    let a = project_dir(&fake);
    let pa = a.clone();
    h.post(move |host| host.project_ask(1, pa, "Projeto A".into(), Some("@Projeto A x".into()), "x".into()));
    wait_for("the request reaches the agent", || {
        pump(&h);
        !fake.prompts().is_empty()
    });
    let (cid, _) = coordinators(&h)[0].clone();
    // Other roles are refused (a worker, a chat, a bot, and a caller that proved nothing).
    for (n, role) in ["worker", "chat", "reviewer", "bot-board", "side"].into_iter().enumerate() {
        let id = 60 + n as u64;
        let key = format!("other-{n}");
        let pa = a.clone();
        h.post(move |host| {
            let mut s = Session::new(id, AgentKind::Claude, pa, Level::Off);
            s.role = role.into();
            s.key = key;
            host.sessions.push(s);
        });
        let r = call(&h, "chat_reply", &format!("other-{n}"), json!({"chat": chat_key(&h), "text": "eu respondo"}));
        assert!(r.is_err_and(|e| e.contains("only the project's orchestrator")), "{role} was not refused");
    }
    assert!(call(&h, "chat_reply", "nobody", json!({"chat": chat_key(&h), "text": "eu"})).is_err(), "an unproven caller");
    assert!(items(&h).iter().all(|i| !matches!(i, Item::BotReply { .. })), "nothing was posted");

    // The text is limited; a refusal leaves the request open.
    let ck = key_of(&h, cid);
    let long = "x".repeat(moe_host::chat_ask::MAX_REPLY_CHARS + 1);
    let r = call(&h, "chat_reply", &ck, json!({"chat": chat_key(&h), "text": long}));
    assert!(r.is_err_and(|e| e.contains("Shorten")));
    assert!(call(&h, "chat_reply", &ck, json!({"chat": chat_key(&h), "text": "curto"})).is_ok(), "still open after the refusal");

    // The queue of requests of one project is limited: the sixth is not given, the chat gets a note.
    let pa = a.clone();
    h.post(move |host| {
        host.chat_asks.clear();
        let who = moe_host::bots::Bot { id: "project:x".into(), name: "X".into(), avatar: String::new(), agent: None, profile_id: None, instructions: String::new(), tools: moe_host::bots::BotTools::None, builtin: false };
        for chat in 10..10 + moe_host::chat_ask::MAX_ASKS_PER_PROJECT as u64 {
            host.chat_asks.push(moe_host::chat_ask::ChatAsk { n: 900 + chat, cid, chat, who: who.clone(), queued: true, replied: false });
        }
        host.project_ask(1, pa, "Projeto A".into(), Some("@Projeto A de novo".into()), "de novo".into());
    });
    let last = items(&h).last().cloned();
    assert!(matches!(last, Some(Item::Error { text }) if text.contains("Projeto A")), "{:?}", items(&h).last());
    let n = h.test_read("asks", |host| host.chat_asks.iter().filter(|a| a.chat == 1).count()).unwrap();
    assert_eq!(n, 0, "no request of this chat was queued");
    std::fs::remove_file(fake.dir.join("hold")).unwrap();
}

/// The project sessions the group chats made before #669 are archived, not deleted: their history stays readable.
#[test]
fn old_project_sessions_of_chats_are_archived_and_stay_readable() {
    let fake = Fake::new("moe-669-archive");
    let (_actor, h) = start(&fake);
    let a = project_dir(&fake);
    let home = moe_host::settings::data_dir().join("chats");
    h.post(move |host| {
        host.sessions[0].cwd = home;
        let mut old = Session::new(70, AgentKind::Claude, a, Level::Off);
        old.role = "chat".into();
        old.parent = Some(1);
        old.key = "old-project-child".into();
        old.t.items.push(Item::User { text: "faz isso".into(), images: vec![], files: vec![], at: 1, system: None });
        old.t.items.push(Item::Agent { text: "feito".into(), images: vec![] });
        host.sessions.push(old);
        // A session that is no project child of a chat is left alone.
        let mut other = Session::new(71, AgentKind::Claude, "/elsewhere".into(), Level::Off);
        other.role = "chat".into();
        other.key = "plain".into();
        host.sessions.push(other);
    });
    assert_eq!(h.test_call("archive", moe_host::host::Host::archive_project_children).unwrap(), 1);
    assert_eq!(h.test_call("archive again", moe_host::host::Host::archive_project_children).unwrap(), 0, "once");
    let (archived, kept, plain) = h.test_read("old", |host| {
        let old = host.session(70).unwrap();
        (old.archived, old.t.items.iter().filter_map(|i| match i { Item::User { text, .. } | Item::Agent { text, .. } => Some(text.clone()), _ => None }).collect::<Vec<_>>(), host.session(71).unwrap().archived)
    }).unwrap();
    assert!(archived && !plain);
    assert_eq!(kept, ["faz isso", "feito"], "the history is intact");
    assert_eq!(h.test_read("count", |host| host.sessions.len()).unwrap(), 3, "nothing was deleted");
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

/// And the other way: the Fujoshi answers with a line that starts with a project's name; that project's orchestrator is asked in the same chat.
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
    assert_eq!(coordinators(&h).iter().filter(|c| c.1 == a).count(), 1);
    assert!(fake.prompts().contains("Fujoshi asks you: confere isso"), "{}", fake.prompts());
}

/// MOE-1103: what the user wrote is never dropped in silence. A participant that cannot take it leaves the words in the chat with the note, and
/// a chat that is not in memory refuses them.
#[test]
fn words_nobody_can_take_stay_in_the_chat_or_are_refused() {
    let fake = Fake::new("moe-1103-words");
    std::fs::write(fake.dir.join("hold"), "").unwrap();
    let (_actor, h) = start(&fake);
    let say = |text: &'static str| h.test_call("say", move |host| host.group_send(1, text).map(|d| d.kind)).unwrap();
    assert_eq!(say("oi"), Ok("sent"));
    let busy = |host: &mut Host| host.bot_helpers.iter().any(|b| host.session(b.sid).is_some_and(|s| s.running));
    wait_for("the Fujoshi is at work", || {
        pump(&h);
        h.test_call("busy", busy).unwrap()
    });
    assert_eq!(say("mais uma coisa"), Ok("sent"));
    let all = items(&h);
    assert!(matches!(&all[all.len() - 2..], [Item::User { text, .. }, Item::Error { .. }] if text == "mais uma coisa"), "{all:?}");
    h.test_call("unload", |host| host.session_mut(1).unwrap().transcript_loaded = false).unwrap();
    assert!(say("perdida?").is_err());
    std::fs::remove_file(fake.dir.join("hold")).unwrap();
}
