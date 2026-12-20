//! Card #616 (ADR 0083): "@Bot text" is answered in the same conversation. The connect is the real one; only the agent is fake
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
use moe_host::mcp_serve::serve_prepared;
use moe_host::session::Session;
use serde_json::json;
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

/// Waits until the conversation holds a bot's reply (or an error), or fails after a timeout.
fn wait_reply(h: &HostHandle, changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>) {
    loop {
        pump(h);
        if items(h).iter().any(|i| matches!(i, Item::BotReply { .. } | Item::Error { .. })) {
            return;
        }
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "timed out: the bot never answered");
    }
}

/// "@Fujoshi oi": the answer lands in the same conversation under Fujoshi's name, it was written with the conversation until then, the
/// conversation's own agent was not called, and the helper that answered cannot touch the board.
#[test]
fn fujoshi_answers_in_place_with_the_conversation_as_context() {
    let fake = Fake::new("moe-616-fujoshi");
    let (_actor, h) = start(&fake);
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(|host| host.bot_ask(1, "fujoshi", "@Fujoshi oi".into(), "oi".into()));
    wait_reply(&h, &mut changes);

    let got = items(&h);
    assert_eq!(got.len(), 4, "{got:?}");
    assert!(matches!(&got[2], Item::User { text, system: None, .. } if text == "@Fujoshi oi"), "what the user wrote stays as a message: {:?}", got[2]);
    assert!(matches!(&got[3], Item::BotReply { bot, name, text, .. } if bot == "fujoshi" && name == "Fujoshi" && text == "from the bot"), "{:?}", got[3]);

    // The bot got its instructions, the conversation until the @, and the request.
    let prompt = fake.prompts();
    assert!(prompt.contains("You are Fujoshi") && prompt.contains("the export feature") && prompt.contains("CSV and JSON") && prompt.contains("oi"), "{prompt}");
    assert_eq!(prompt.lines().count(), 1, "one agent, one prompt: the conversation's own agent was never called: {prompt}");

    // It is one hidden helper, of that conversation, held to the role `bot`.
    let (helpers, role, parent_role) = h
        .test_read("helpers", |host| {
            let helper = host.bot_helpers[0].clone();
            let s = host.session(helper.sid).unwrap();
            (host.bot_helpers.len(), (s.role.clone(), s.parent), host.session(1).unwrap().role.clone())
        })
        .unwrap();
    assert_eq!((helpers, role.0.as_str(), role.1, parent_role.as_str()), (1, "bot", Some(1), "chat"), "the role is stored on the helper session");
    let refused = moe_host::mcp::check_role("board_add", &json!({"title": "x"}), "bot").unwrap_err();
    assert!(refused.contains("a bot cannot call board_add"), "{refused}");
    assert!(moe_host::mcp::check_role("board_list", &json!({}), "bot").is_ok(), "reading is still allowed");

    // A second @ reuses the helper and tells it only what it missed.
    let n = items(&h).len();
    h.post(|host| host.bot_ask(1, "fujoshi", "@Fujoshi e agora?".into(), "e agora?".into()));
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    loop {
        pump(&h);
        if items(&h).len() >= n + 2 {
            break;
        }
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "timed out: the second answer");
    }
    assert_eq!(h.test_read("n", |host| host.bot_helpers.len()).unwrap(), 1, "the helper is reused");
    let sent = fake.prompts();
    assert_eq!(sent.lines().count(), 2, "{sent}");
    assert!(sent.lines().nth(1).unwrap().contains("Since your last answer") && sent.lines().nth(1).unwrap().contains("e agora?"), "{sent}");
}

/// "@Moe implementa X": Moe's helper does not file a card (ADR 0007): it hands the request, with the spec drawn from the conversation, to the
/// project's orchestrator session, which files the card. The fake agent cannot call a tool, so the test plays the helper's `send_message` and
/// `board_add` through the Host's own guard and handler; Fujoshi's helper cannot even message the orchestrator.
#[test]
fn moe_hands_implement_to_the_orchestrator_and_no_bot_files_a_card() {
    let fake = Fake::new("moe-616-moe");
    let mut host = Host::new();
    host.agent_command = Some(fake.command());
    host.next_id.store(100, std::sync::atomic::Ordering::Relaxed);
    host.sessions.push(conversation(&fake));
    // The project's orchestrator, busy in a turn so the message waits in its queue.
    let mut coord = Session::new(2, AgentKind::Claude, fake.dir.to_path_buf(), Level::Off);
    coord.key = "coord-616".into();
    coord.role = "coordinator".into();
    coord.running = true;
    host.sessions.push(coord);
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(|host| host.bot_ask(1, "moe", "@Moe implementa o export".into(), "implementa o export".into()));
    wait_reply(&h, &mut changes);
    h.post(|host| host.bot_ask(1, "fujoshi", "@Fujoshi oi".into(), "oi".into()));

    // Moe is told to hand implementation to the orchestrator and not to file the card; the conversation went with it.
    let prompt = fake.prompts();
    assert!(prompt.contains("send_message") && prompt.contains("orchestrator") && prompt.contains("the export feature") && prompt.contains("implementa o export"), "{prompt}");
    assert!(prompt.contains("do not create the card yourself"), "{prompt}");
    let keys = h
        .test_read("keys", |host| {
            let of = |id: &str| host.bot_helpers.iter().find(|x| x.bot == id).map(|x| (host.session(x.sid).unwrap().key.clone(), host.session(x.sid).unwrap().role.clone()));
            (of("moe").unwrap(), of("fujoshi"))
        })
        .unwrap();
    let ((moe_key, moe_role), fuj) = keys;
    assert_eq!(moe_role, "bot-board");
    let (fuj_key, fuj_role) = fuj.expect("Fujoshi's helper exists");
    assert_eq!(fuj_role, "bot");

    let call = |tool: &'static str, key: String, args: serde_json::Value| {
        let a = args.clone();
        let k = key.clone();
        // A connected agent holds the token Moe minted for its session; the call proves who it is with it, as the real MCP bridge does.
        moe_host::store::flush();
        let token = moe_host::store::with("test: tokens", |db| db.session_tokens()).unwrap().into_iter().find(|(key_, _)| *key_ == k).map(|(_, t)| t);
        let prep = h.test_call("prepare", move |host| host.mcp_prepare(tool, &a, Some(&k), token.as_deref())).expect("the actor answers");
        futures::executor::block_on(serve_prepared(h.clone(), tool.into(), args, prep)).expect("the tool is served").text
    };
    let spec = "Goal: export. Decided: CSV and JSON.";
    let sent = call("send_message", moe_key.clone(), json!({"session_id": "orchestrator", "message": format!("Implement the export. {spec}")})).expect("Moe's helper may message the orchestrator");
    assert!(sent.contains("steered") || sent.contains("queued"), "{sent}");
    let queued = h.test_read("queued", |host| host.session(2).unwrap().queued.iter().map(|m| m.text.clone()).collect::<Vec<_>>()).unwrap();
    assert!(queued.len() == 1 && queued[0].contains(spec), "the orchestrator got the request with the spec: {queued:?}");

    // No bot files or moves a card, and Fujoshi cannot message the orchestrator.
    for key in [moe_key, fuj_key.clone()] {
        let e = call("board_add", key, json!({"title": "nope"})).unwrap_err();
        assert!(e.contains("a bot cannot call board_add"), "{e}");
    }
    let e = call("send_message", fuj_key, json!({"session_id": "orchestrator", "message": "hi"})).unwrap_err();
    assert!(e.contains("cannot send messages"), "{e}");
}

/// Bots talk to each other: a reply that starts a line with "@Other ..." hands the conversation over, at most `MAX_HOPS` times after one
/// message of the user, and the chain ends with a note in the conversation.
#[test]
fn bots_hand_over_to_each_other_up_to_the_hop_limit() {
    let fake = Fake::with_replies("moe-616-hops", &["@Moe take over", "@Fujoshi back to you", "@Moe and again", "@Fujoshi once more", "never asked"]);
    let (_actor, h) = start(&fake);
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(|host| host.bot_ask(1, "fujoshi", "@Fujoshi start".into(), "start".into()));
    loop {
        pump(&h);
        if items(&h).iter().any(|i| matches!(i, Item::Error { .. })) {
            break;
        }
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "timed out: the chain never ended");
    }
    let got = items(&h);
    let who: Vec<String> = got
        .iter()
        .filter_map(|i| match i {
            Item::BotReply { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(who, ["Fujoshi", "Moe", "Fujoshi", "Moe"], "the user's message and three hand-overs: four answers");
    assert!(matches!(got.last(), Some(Item::Error { text }) if text.contains("stopped after 3")), "{:?}", got.last());
    assert_eq!(fake.prompts().lines().count(), 4, "the fifth was never asked");
    // The user's own message is the only one that looks like the user's: the hand-overs are the bots' lines.
    assert_eq!(got.iter().filter(|i| matches!(i, Item::User { system: None, .. })).count(), 2, "the old first message and the one @");

    // A new message of the user starts the count again.
    h.post(|host| host.bot_ask(1, "fujoshi", "@Fujoshi again".into(), "again".into()));
    assert_eq!(h.test_read("hops", |host| host.bot_hops.get(&1).copied().unwrap_or(0)).unwrap(), 0);
}

/// Nothing changes for a conversation without an "@": the Host never reads the message as a call, and a name that is not a bot is a plain message.
#[test]
fn a_message_without_a_known_bot_is_not_a_call() {
    let bots = moe_host::bots::all(&[]);
    for text in ["just a message", "mail me at a@moe.com", "@nobody hi", "@Moe"] {
        assert!(moe_host::bots::parse_mention(text, &bots).is_none(), "{text}");
    }
}

/// A bot made in Settings (`set_bots`) is published with the snapshot, after the built-in ones, so the "@" popup lists it; the Host refuses a
/// list that is over the cap, repeats a name or takes a built-in one, and keeps the old list when it refuses. The stored setting follows.
#[test]
fn a_bot_made_in_settings_is_published_for_the_popup_and_the_rules_hold() {
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    let bot = |name: &str| moe_host::bots::Bot { id: String::new(), name: name.into(), avatar: "Z".into(), agent: Some("codex".into()), profile_id: None, instructions: "be brief".into(), tools: moe_host::bots::BotTools::None, builtin: false };
    let names = |h: &HostHandle| -> Vec<String> {
        h.test_read("barrier", |_| ()).unwrap();
        h.snapshot().bots.iter().map(|b| b.name.clone()).collect()
    };
    assert_eq!(names(&h), ["Moe", "Fujoshi"]);

    let list = vec![bot("Zeca")];
    let ok = h.test_call("set", move |host| host.set_bots(list)).unwrap();
    assert!(ok.is_ok());
    assert_eq!(names(&h), ["Moe", "Fujoshi", "Zeca"], "built-in first, then the user's");
    let all = h.snapshot().bots.clone();
    let zeca = all.iter().find(|b| b.id == "zeca").expect("the id is the slug of the name");
    assert_eq!((zeca.agent.as_deref(), zeca.instructions.as_str(), zeca.tools), (Some("codex"), "be brief", moe_host::bots::BotTools::None), "no board tools by default");
    assert!(moe_host::bots::parse_mention("@zeca hello", &all).is_some(), "and it can be called");

    moe_host::store::flush();
    let stored = moe_host::store::setting("bots").expect("stored");
    assert!(stored.contains("Zeca") && !stored.contains("Fujoshi"), "only the user's bots are stored: {stored}");
    let loaded = moe_host::bots::load();
    assert_eq!(loaded.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["zeca"], "a restart reads them back");

    let list = vec![bot("Moe")];
    assert!(h.test_call("dup", move |host| host.set_bots(list)).unwrap().is_err(), "a built-in name is taken");
    let too_many: Vec<_> = (0..=moe_host::bots::MAX_CUSTOM).map(|i| bot(&format!("b{i}"))).collect();
    assert!(h.test_call("cap", move |host| host.set_bots(too_many)).unwrap().is_err(), "the cap");
    assert_eq!(names(&h), ["Moe", "Fujoshi", "Zeca"], "a refused list changes nothing");
}
