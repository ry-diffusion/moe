//! Card #616 (ADR 0083): "@Bot text" is answered in the same conversation. The connect is the real one; only the agent is fake
//! (`Host::agent_command`): a shell script that speaks ACP, writes every prompt it gets to `prompts.txt` and answers with one text chunk.
//! The store is the in-memory one (`test_db.rs`). A test waits on the Host's own changes with a timeout, never with a sleep.
//! What a fake agent cannot do is call a tool: where the card is made, the test calls `board_add` as the helper's session, through the same
//! role guard and handler the real agent's MCP call takes (`mcp_prepare` then `serve_prepared`).

use futures::StreamExt as _;
use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{AgentCommand, Change, Host};
use moe_host::mcp_serve::serve_prepared;
use moe_host::session::Session;
use serde_json::json;
use std::time::Duration;

/// The fake agent: it answers each `session/prompt` with the text "from the bot" and ends the turn; prompts are kept in `prompts.txt`.
struct Fake {
    dir: moe_tmp::TempPath,
}

impl Fake {
    fn new(name: &str) -> Self {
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
      echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"from the bot"}}}}}}}}'
      echo '{{"jsonrpc":"2.0","id":'$id',"result":{{"stopReason":"end_turn"}}}}' ;;
  esac
done"#
        );
        std::fs::write(dir.join("agent.sh"), script).unwrap();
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
    h.test_read("items", |host| host.session(1).map(|s| s.t.items.iter().cloned().collect()).unwrap_or_default()).unwrap()
}

/// What the desktop shell does with every connection the Host reports (`apply_connected`): it listens to the agent and hands each event
/// to the Host (`take_event`), which folds it into the transcript. A Host with no shell has no one to do it, so the test is the shell.
fn pump(h: &HostHandle) {
    let connected = h.test_read("done", |host| host.take_done().connected).unwrap();
    for c in connected {
        let (h, sid, generation, mut events) = (h.clone(), c.sid, c.generation, c.events);
        std::thread::spawn(move || {
            while let Some(ev) = futures::executor::block_on(events.next()) {
                let _ = h.test_call("event", move |host| host.take_event(sid, generation, ev, moe_i18n::Lang::detect()));
            }
        });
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
            (host.bot_helpers.len(), (s.role.clone(), s.parent, host.mcp_role_of(helper.sid, &s.role)), host.session(1).unwrap().role.clone())
        })
        .unwrap();
    assert_eq!((helpers, role.0.as_str(), role.1, role.2.as_str(), parent_role.as_str()), (1, "side", Some(1), "bot", "chat"));
    let refused = moe_host::mcp::check_role("board_add", &json!({"title": "x"}), "bot").unwrap_err();
    assert!(refused.contains("no board tools"), "{refused}");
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

/// "@Moe implementa X": the bot has the board tools, so the card it files (here the test plays the agent's `board_add` through the Host's
/// own guard and handler) lands in the project's inbox with the spec drawn from the conversation; the same call from Fujoshi's helper is refused.
#[test]
fn moe_has_the_board_so_implement_becomes_a_card_and_fujoshi_cannot() {
    let fake = Fake::new("moe-616-moe");
    let (_actor, h) = start(&fake);
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(|host| host.bot_ask(1, "moe", "@Moe implementa o export".into(), "implementa o export".into()));
    wait_reply(&h, &mut changes);
    h.post(|host| host.bot_ask(1, "fujoshi", "@Fujoshi oi".into(), "oi".into()));

    // Moe's instructions tell it to file a card from the conversation; its helper has the tools of today.
    let prompt = fake.prompts();
    assert!(prompt.contains("board_add") && prompt.contains("the export feature") && prompt.contains("implementa o export"), "{prompt}");
    let (moe_key, moe_role, fuj_key, fuj_role) = h
        .test_read("keys", |host| {
            let key_of = |id: &str| host.bot_helpers.iter().find(|x| x.bot == id).map(|x| host.session(x.sid).unwrap());
            let moe = key_of("moe").unwrap();
            let moe = (moe.key.clone(), host.mcp_role_of(moe.id, &moe.role));
            let fuj = host.bot_helpers.iter().find(|x| x.bot == "fujoshi").map(|x| (host.session(x.sid).unwrap().key.clone(), host.mcp_role_of(x.sid, "side")));
            (moe.0, moe.1, fuj.clone().map(|f| f.0), fuj.map(|f| f.1))
        })
        .unwrap();
    assert_eq!(moe_role, "side", "Moe keeps today's tools");
    assert_eq!(fuj_role.as_deref(), Some("bot"));

    let project = fake.dir.to_path_buf();
    let call = |key: String, args: serde_json::Value| {
        let a = args.clone();
        let k = key.clone();
        // A connected agent holds the token Moe minted for its session; the call proves who it is with it, as the real MCP bridge does.
        moe_host::store::flush();
        let token = moe_host::store::with("test: tokens", |db| db.session_tokens()).unwrap().into_iter().find(|(key_, _)| *key_ == k).map(|(_, t)| t);
        let prep = h.test_call("prepare", move |host| host.mcp_prepare("board_add", &a, Some(&k), token.as_deref())).expect("the actor answers");
        futures::executor::block_on(serve_prepared(h.clone(), "board_add".into(), args, prep)).expect("board_add is served").text
    };
    let spec = "Goal: export. Decided: CSV and JSON.";
    let added = call(moe_key, json!({"title": "Implement the export", "spec": spec})).expect("Moe's helper may file a card");
    assert!(added.contains("added to the inbox"), "{added}");
    moe_host::store::flush();
    let key = moe_host::orchestra::project_key(&project);
    let card = moe_host::store::with("test: cards", move |db| db.cards(Some(&key))).unwrap().into_iter().find(|c| c.title == "Implement the export").expect("the card is in the inbox");
    assert_eq!((card.lane.as_str(), card.spec.as_str()), ("inbox", spec));

    let refused = call(fuj_key.expect("Fujoshi's helper exists"), json!({"title": "nope"})).unwrap_err();
    assert!(refused.contains("no board tools"), "{refused}");
}

/// Nothing changes for a conversation without an "@": the Host never reads the message as a call, and a name that is not a bot is a plain message.
#[test]
fn a_message_without_a_known_bot_is_not_a_call() {
    let bots = moe_host::bots::all(&[]);
    for text in ["just a message", "mail me at a@moe.com", "@nobody hi", "@Moe"] {
        assert!(moe_host::bots::parse_mention(text, &bots).is_none(), "{text}");
    }
}
