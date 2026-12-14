//! Card #616 (ADR 0083 item 5), after the review: a bot helper's limited role is the session's own, saved with it, so a restart of Moe does not give
//! it the board again. The store is a temp file (never the user's moe.db); "the restart" opens the same file with a new connection and loads the
//! rows as a starting app does, into a Host whose in-memory state is empty. This test binary has no other test: it owns the store's connection.

use moe_acp::AgentKind;
use moe_core::Level;
use moe_db::Db;
use moe_host::actor::HostActor;
use moe_host::host::Host;
use moe_host::mcp_serve::serve_prepared;
use moe_host::session::Session;
use serde_json::json;

#[test]
fn a_bot_helper_is_still_limited_after_a_restart() {
    let dir = moe_tmp::TempPath::dir("moe-bots-restart-616");
    let path = dir.path().join("moe.db");
    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());

    // Before the restart: a conversation, the project's orchestrator, and the helpers of Moe and Fujoshi, saved with their tokens.
    let mut host = Host::new();
    host.next_id.store(100, std::sync::atomic::Ordering::Relaxed);
    let mut main = Session::new(1, AgentKind::Claude, dir.path().to_path_buf(), Level::Off);
    main.key = "main-r616".into();
    let mut coord = Session::new(2, AgentKind::Claude, dir.path().to_path_buf(), Level::Off);
    coord.key = "coord-r616".into();
    coord.role = "coordinator".into();
    host.sessions.push(main);
    host.sessions.push(coord);
    let bots = moe_host::bots::all(&[]);
    let helpers: Vec<(String, u64)> = bots
        .iter()
        .map(|b| {
            let id = host.start_bot_helper(1, b, AgentKind::Claude, "A new feature", "the conversation");
            (b.id.clone(), id)
        })
        .collect();
    let mut keys = std::collections::BTreeMap::new();
    for (bot, id) in &helpers {
        host.save(*id);
        let key = host.session(*id).unwrap().key.clone();
        let (k, t) = (key.clone(), format!("token-of-{key}"));
        moe_host::store::with("test: token", move |db| db.ensure_session_token(&k, &t)).expect("token minted");
        keys.insert(bot.clone(), key);
    }
    host.save(1);
    host.save(2);
    assert!(helpers.iter().all(|(_, id)| moe_core::is_side(&host.session(*id).unwrap().role)), "hidden like a side chat");
    moe_host::store::flush();

    // The restart: the same file, a new connection, the rows a starting app loads. `bot_helpers` is empty in the new Host.
    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());
    let mut n = 1_000_000;
    let rows = moe_host::store::load_rows(|| {
        n += 1;
        n
    });
    let mut after = Host::new();
    assert!(after.bot_helpers.is_empty());
    for mut s in rows {
        if s.role == "coordinator" {
            s.running = true; // busy in a turn: a message for it waits in its queue
        }
        after.sessions.push(s);
    }
    let role_of = |h: &Host, bot: &str| h.sessions.iter().find(|s| s.key == keys[bot]).map(|s| s.role.clone());
    assert_eq!(role_of(&after, "moe").as_deref(), Some("bot-board"), "the role came back from the database");
    assert_eq!(role_of(&after, "fujoshi").as_deref(), Some("bot"));

    let actor = HostActor::start(after);
    let h = actor.handle();
    let call = |tool: &'static str, bot: &str, args: serde_json::Value| {
        let (a, k) = (args.clone(), keys[bot].clone());
        let token = format!("token-of-{k}");
        let prep = h.test_call("prepare", move |host| host.mcp_prepare(tool, &a, Some(&k), Some(&token))).expect("the actor answers");
        futures::executor::block_on(serve_prepared(h.clone(), tool.into(), args, prep)).expect("the tool is served").text
    };
    for bot in ["moe", "fujoshi"] {
        for (tool, args) in [("board_add", json!({"title": "nope"})), ("spawn_worker", json!({"card": 1, "brief": "x"})), ("board_move", json!({"card": 1, "lane": "building"}))] {
            let e = call(tool, bot, args).unwrap_err();
            assert!(e.contains("a bot cannot call"), "{bot} {tool}: {e}");
        }
    }
    let e = call("send_message", "fujoshi", json!({"session_id": "orchestrator", "message": "hi"})).unwrap_err();
    assert!(e.contains("cannot send messages"), "{e}");
    let sent = call("send_message", "moe", json!({"session_id": "orchestrator", "message": "implement the export"})).expect("Moe's helper may message the orchestrator after a restart too");
    assert!(sent.contains("steered") || sent.contains("queued"), "{sent}");
}
