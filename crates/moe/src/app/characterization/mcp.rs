//! `handle_mcp` / `handle_mcp_step` through a headless `Moe`: tool shapes and the role gate
//! (card #343, area 1). `req` carries the token `add_session` minted for the caller's key (card #664).

use gpui::{Entity, TestAppContext, VisualTestContext};
use moe_core::sleep;
use serde_json::{Value, json};

use crate::app::characterization::{add_session, adopt_card, db_card, moe, new_card};
use crate::app::{McpStep, Moe};

/// The request `from` sends, with the token `add_session` minted for its key: a session's agent always carries it, and a token minted later
/// (a notice that connects the coordinator, card #664) would make a bare key stop proving the caller between two calls.
pub(crate) fn req(tool: &str, args: Value, from: Option<&str>) -> moe_mcp::Request {
    let token = from.and_then(|f| moe_host::store::read("tokens", moe_db::Db::session_tokens).and_then(|t| t.into_iter().find(|(k, _)| k == f)).map(|(_, t)| t));
    moe_mcp::Request { tool: tool.into(), args, from: from.map(Into::into), token }
}

/// The answer the caller would get: `Now` at once, `Later` once started.
pub(crate) fn call(m: &Entity<Moe>, vcx: &mut VisualTestContext, r: &moe_mcp::Request) -> Result<String, String> {
    // What the Host decides first (the caller, the role guard, the target): its message is run, then the window's half.
    let asked = m.update(vcx, |m, _| m.door_mcp_prepare(r));
    m.update(vcx, |m, _| m.barrier());
    let prep = futures::executor::block_on(asked).expect("the Host answers");
    match m.update(vcx, |m, cx| m.handle_mcp_step(r, prep, cx)) {
        McpStep::Now(r) => r,
        McpStep::Actor(answer) => {
            // The Host answers on its own thread: the barrier returns once it has, then the future is polled. A tool with several steps (the
            // shared `board_move` awaits the Host, moe-io, then the Host again) is driven by the test scheduler, which runs the window's task between them.
            m.update(vcx, |m, _| m.barrier());
            vcx.foreground_executor().block_test(answer)
        }
        McpStep::Later(work) => {
            let start = work();
            let mut rx = m.update(vcx, |m, cx| start(m, cx))?;
            // The Host decides on its own thread (card #533: `spawn_worker` is its message): the barrier returns once it has answered, then the
            // window's task that awaits the answer is run.
            m.update(vcx, |m, _| m.barrier());
            vcx.run_until_parked();
            rx.try_recv().ok().flatten().unwrap_or_else(|| Err("no reply yet".into()))
        }
    }
}

fn session_mut(m: &Entity<Moe>, vcx: &mut VisualTestContext, id: u64, f: impl FnOnce(&mut moe_host::session::Session)) {
    m.update(vcx, |m, _| f(&mut m.session_mut(id).expect("session")));
}

/// The agent account of every Claude session sleeps: a message to it waits in `queued` instead of connecting an agent.
pub(crate) fn put_claude_to_sleep(m: &Entity<Moe>, vcx: &mut VisualTestContext) {
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.sleeps.put(&sleep::key("claude", None), i64::MAX / 2));
    });
}

fn queued_texts(m: &Entity<Moe>, vcx: &mut VisualTestContext, id: u64) -> Vec<(String, Option<String>)> {
    m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).map_or_default(|s| s.queued.iter().map(|q| (q.text.clone(), q.system.clone())).collect())))
}

// ---- get_session / list_sessions -----------------------------------------------------------

/// `get_session` is one object with these ten keys; `last_message` is whole, `parent` is the parent's key.
#[gpui::test]
fn get_session_shape(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let parent = add_session(&m, vcx, "gs-parent", "coordinator", "/tmp/gs");
    let kid = add_session(&m, vcx, "gs-kid", "worker", "/tmp/gs");
    let long = "x".repeat(500);
    session_mut(&m, vcx, kid, |s| {
        s.parent = Some(parent);
        s.title = "Kid".into();
        s.t.apply(&json!({"update": {"sessionUpdate": "plan", "entries": [{"content": "a", "status": "completed"}, {"content": "b", "status": "in_progress"}, {"content": "c", "status": "pending"}]}}));
        s.t.apply(&json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": long}}}));
        s.t.end_turn(&json!({"stopReason": "end_turn", "usage": {"totalTokens": 42}}), 3);
    });
    let out = call(&m, vcx, &req("get_session", json!({"session_id": "gs-kid"}), None)).unwrap();
    let v: Value = serde_json::from_str(&out).unwrap();
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["agent", "cwd", "last_message", "parent", "plan", "session_id", "status", "title", "tokens", "turns"]);
    assert_eq!((v["session_id"].as_str(), v["title"].as_str(), v["agent"].as_str(), v["cwd"].as_str()), (Some("gs-kid"), Some("Kid"), Some("claude"), Some("/tmp/gs")));
    assert_eq!((v["status"].as_str(), v["parent"].as_str()), (Some("closed"), Some("gs-parent")));
    assert_eq!(v["plan"], json!([{"content": "a", "status": "done"}, {"content": "b", "status": "running"}, {"content": "c", "status": "pending"}]));
    assert_eq!(v["last_message"].as_str().map(str::len), Some(500), "get_session never cuts last_message");
    assert_eq!((v["turns"].as_u64(), v["tokens"].as_u64()), (Some(1), Some(42)));
}

/// A session is addressed by its key. A live numeric id is refused with the key to use, an unknown one is named.
#[gpui::test]
fn get_session_targets_by_key_only(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "tg-a", "chat", "/tmp/tg");
    assert_eq!(call(&m, vcx, &req("get_session", json!({}), None)).unwrap_err(), "session_id is required");
    let e = call(&m, vcx, &req("get_session", json!({"session_id": id.to_string()}), None)).unwrap_err();
    assert!(e.starts_with(&format!("numeric ids change when Moe restarts, so {id} is refused: use tg-a")), "{e}");
    let e = call(&m, vcx, &req("get_session", json!({"session_id": "nope"}), None)).unwrap_err();
    assert!(e.starts_with("no session nope: use a session_id from list_sessions"), "{e}");
    // The aliases need a proven caller with a coordinator / parent behind it.
    let e = call(&m, vcx, &req("get_session", json!({"session_id": "orchestrator"}), None)).unwrap_err();
    assert!(e.starts_with("no orchestrator"), "{e}");
    let e = call(&m, vcx, &req("get_session", json!({"session_id": "parent"}), Some("tg-a"))).unwrap_err();
    assert!(e.starts_with("no parent"), "{e}");
}

/// `list_sessions` default: a note line, then a JSON array of live sessions and the caller's children, with
/// `last_message` cut to 300 chars. `all` lists every one; `session_id` gives one in full and no note line.
#[gpui::test]
fn list_sessions_default_all_and_one(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let boss = add_session(&m, vcx, "ls-boss", "coordinator", "/tmp/ls");
    let kid = add_session(&m, vcx, "ls-kid", "worker", "/tmp/ls");
    let _other = add_session(&m, vcx, "ls-other", "chat", "/tmp/ls");
    session_mut(&m, vcx, kid, |s| {
        s.parent = Some(boss);
        s.t.apply(&json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "y".repeat(400)}}}));
    });
    session_mut(&m, vcx, boss, |s| s.running = true);

    let out = call(&m, vcx, &req("list_sessions", json!({}), Some("ls-boss"))).unwrap();
    let (note, body) = out.split_once('\n').unwrap();
    assert_eq!(note, "2 of 3 sessions shown (live ones and your children, last_message cut to 300 chars); all:true lists every one, session_id gives one in full");
    let list: Vec<Value> = serde_json::from_str(body).unwrap();
    let keys: Vec<&str> = list.iter().map(|v| v["session_id"].as_str().unwrap()).collect();
    assert_eq!(keys, ["ls-boss", "ls-kid"], "the running one and the caller's own child; the closed stranger is hidden");
    let cut = list[1]["last_message"].as_str().unwrap();
    assert!(cut.chars().count() <= 301 && cut.ends_with('…'), "cut to 300 plus an ellipsis: {} chars", cut.chars().count());

    let out = call(&m, vcx, &req("list_sessions", json!({"all": true}), Some("ls-boss"))).unwrap();
    assert!(out.starts_with("3 sessions\n["), "{out}");

    let out = call(&m, vcx, &req("list_sessions", json!({"status": "closed", "project": "ls"}), Some("ls-boss"))).unwrap();
    assert!(out.starts_with("2 of 3 sessions shown"), "an explicit status starts from every session, project matches the folder name; the note still says some are hidden: {out}");

    let one = call(&m, vcx, &req("list_sessions", json!({"session_id": "ls-kid"}), Some("ls-boss"))).unwrap();
    let list: Vec<Value> = serde_json::from_str(&one).unwrap();
    assert_eq!(list.len(), 1, "no note line, one entry");
    assert_eq!(list[0]["last_message"].as_str().map(str::len), Some(400), "in full");
}

// ---- the role gate -------------------------------------------------------------------------

/// A worker (and a caller that proved no session) never reaches the orchestrator's tools; the same call by a
/// coordinator passes the gate. `restart_app` is refused for workers (the coordinator's call is not made: it restarts Moe).
#[gpui::test]
fn workers_and_strangers_are_refused_the_orchestrators_tools(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    add_session(&m, vcx, "rg-worker", "worker", "/tmp/rg");
    for (tool, args) in [
        ("restart_app", json!({})),
        ("start_session", json!({"prompt": "hi"})),
        ("spawn_task", json!({"prompt": "hi"})),
        ("integrate", json!({"card": 1})),
        ("board_link_design", json!({"card": 1, "design": []})),
        ("spawn_worker", json!({"card": 1, "brief": "b"})),
        ("board_add", json!({"title": "t"})),
        ("set_base_branch", json!({"branch": "main"})),
    ] {
        for from in [Some("rg-worker"), None, Some("no-such-key")] {
            let e = call(&m, vcx, &req(tool, args.clone(), from)).unwrap_err();
            let role = if from == Some("rg-worker") { "worker" } else { "untrusted" };
            assert_eq!(e, format!("a {role} cannot call {tool}; ask the orchestrator with a note on your card"), "{tool} from {from:?}");
        }
    }
}

/// A coordinator passes the gate for the tools a worker cannot call. `start_session` has one contract for the app and the daemon (card #561):
/// the prompt is optional, and without one the session is made and no turn starts.
#[gpui::test]
fn the_coordinator_passes_the_gate(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    add_session(&m, vcx, "pg-coord", "coordinator", "/tmp/pg");
    let started: Value = serde_json::from_str(&call(&m, vcx, &req("start_session", json!({}), Some("pg-coord"))).unwrap()).unwrap();
    assert_eq!(started["status"], "started");
    let key = started["session_id"].as_str().unwrap().to_string();
    let (queued, running) = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.key == key).map(|s| (s.queued.len(), s.running)).expect("the session exists")));
    assert_eq!((queued, running), (0, false), "no prompt, no turn");
    assert_eq!(call(&m, vcx, &req("board_add", json!({}), Some("pg-coord"))).unwrap_err(), "title is required");
    assert_eq!(call(&m, vcx, &req("nope", json!({}), Some("pg-coord"))).unwrap_err(), "unknown tool nope");
}

// ---- send_message --------------------------------------------------------------------------

/// A running Claude session: `next` steers (no client here, so the message stays queued, marked a note),
/// `later` queues behind it, `now` goes first and asks the agent to cancel. Each queue change is saved in `pending_queues`.
#[gpui::test]
fn send_message_next_later_now_on_a_running_session(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let boss = add_session(&m, vcx, "sm-boss", "coordinator", "/tmp/sm");
    let kid = add_session(&m, vcx, "sm-kid", "worker", "/tmp/sm");
    session_mut(&m, vcx, kid, |s| s.running = true);
    let send = |m: &Entity<Moe>, vcx: &mut VisualTestContext, text: &str, prio: Option<&str>| {
        let mut args = json!({"session_id": "sm-kid", "message": text});
        if let Some(p) = prio {
            args["priority"] = p.into();
        }
        call(m, vcx, &req("send_message", args, Some("sm-boss")))
    };
    let from = format!("[moe] Message from session {boss} (");
    assert_eq!(send(&m, vcx, "one", None).unwrap(), format!("steered: session {kid} reads it in its current turn"), "next is the default");
    assert_eq!(send(&m, vcx, "two", Some("later")).unwrap(), format!("queued: session {kid} reads it when its turn ends"));
    assert_eq!(send(&m, vcx, "three", Some("now")).unwrap(), format!("interrupted: session {kid}'s turn was stopped; it reads this next"));
    let q = queued_texts(&m, vcx, kid);
    assert_eq!(q.len(), 3);
    assert!(q[0].0.starts_with(&from) && q[0].0.ends_with(")):\nthree") || q[0].0.ends_with("\nthree"), "now goes ahead of the queue: {:?}", q[0]);
    assert!(q[1].0.ends_with("\none") && q[2].0.ends_with("\ntwo"), "{q:?}");
    assert!(q.iter().all(|(_, sys)| sys.as_deref() == Some("note")), "an agent's message is a note, not the user's bubble");

    // ADR 0038: the queue is in the `pending_queues` setting, by session key.
    let snap = crate::app::characterization::pending_on_disk(&m, vcx);
    let mine = &snap.queued["sm-kid"];
    let saved: Vec<&str> = mine.iter().map(|s| s.text.rsplit('\n').next().unwrap()).collect();
    assert_eq!(saved, ["three", "one", "two"]);
    assert!(mine.iter().all(|s| s.system.as_deref() == Some("note")));
}

/// Gemini (agy) speaks plain ACP: `next` cannot steer there and waits like `later`. Bad input is refused before anything is queued.
#[gpui::test]
fn send_message_agy_and_bad_input(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    add_session(&m, vcx, "sa-boss", "coordinator", "/tmp/sa");
    let kid = add_session(&m, vcx, "sa-kid", "worker", "/tmp/sa");
    session_mut(&m, vcx, kid, |s| {
        s.running = true;
        s.agent = moe_acp::AgentKind::Agy;
    });
    let r = call(&m, vcx, &req("send_message", json!({"session_id": "sa-kid", "message": "hello"}), Some("sa-boss"))).unwrap();
    assert_eq!(r, format!("queued: session {kid} reads it when its turn ends"));
    let e = call(&m, vcx, &req("send_message", json!({"session_id": "sa-kid", "message": "x", "priority": "soon"}), Some("sa-boss"))).unwrap_err();
    assert_eq!(e, "priority must be now, next or later, not \"soon\"");
    assert_eq!(call(&m, vcx, &req("send_message", json!({"session_id": "sa-kid"}), Some("sa-boss"))).unwrap_err(), "message is required");
    assert_eq!(call(&m, vcx, &req("send_message", json!({"message": "x"}), Some("sa-boss"))).unwrap_err(), "session_id is required");
    assert_eq!(queued_texts(&m, vcx, kid).len(), 1);
}

/// An idle session whose account sleeps: the call answers "sent", but the message waits in the queue (the agent is not started).
#[gpui::test]
fn send_message_to_an_idle_sleeping_session_is_queued_behind_the_sleep(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    add_session(&m, vcx, "si-boss", "coordinator", "/tmp/si");
    let kid = add_session(&m, vcx, "si-kid", "worker", "/tmp/si");
    put_claude_to_sleep(&m, vcx);
    let r = call(&m, vcx, &req("send_message", json!({"session_id": "si-kid", "message": "wake", "priority": "later"}), Some("si-boss"))).unwrap();
    assert_eq!(r, format!("sent: session {kid} starts a turn with it"));
    let q = queued_texts(&m, vcx, kid);
    assert_eq!(q.len(), 1);
    assert!(q[0].0.ends_with("\nwake") && q[0].1.as_deref() == Some("note"), "{q:?}");
}

/// The third identical message from the same sender to the same session is not delivered (loop guard).
#[gpui::test]
fn send_message_repeats_are_blocked_after_two(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    add_session(&m, vcx, "sr-boss", "coordinator", "/tmp/sr");
    let kid = add_session(&m, vcx, "sr-kid", "worker", "/tmp/sr");
    session_mut(&m, vcx, kid, |s| s.running = true);
    let send = |m: &Entity<Moe>, vcx: &mut VisualTestContext| call(m, vcx, &req("send_message", json!({"session_id": "sr-kid", "message": "same", "priority": "later"}), Some("sr-boss"))).unwrap();
    assert!(send(&m, vcx).starts_with("queued:"));
    assert!(send(&m, vcx).starts_with("queued:"));
    let third = send(&m, vcx);
    assert!(!third.starts_with("queued:") && !third.starts_with("steered:"), "blocked, with the loop-blocked note: {third}");
    assert_eq!(queued_texts(&m, vcx, kid).len(), 2, "the blocked one is not queued");
}

// ---- start_session / stop_session ----------------------------------------------------------

/// `start_session` answers `{session_id, status: "started"}`. The new session is a child of the caller,
/// inherits its agent, is titled by the prompt's first 70 chars, and holds the prompt (here: asleep, so no agent starts).
#[gpui::test]
fn start_session_creates_a_child_with_the_prompt(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let cwd = std::env::temp_dir().display().to_string();
    let boss = add_session(&m, vcx, "ss-boss", "coordinator", &cwd);
    put_claude_to_sleep(&m, vcx);
    let prompt = "p".repeat(90);
    let out = call(&m, vcx, &req("start_session", json!({"prompt": prompt}), Some("ss-boss"))).unwrap();
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["status"], "started");
    let key = v["session_id"].as_str().unwrap().to_string();
    assert_eq!(v.as_object().unwrap().len(), 2);
    let (parent, agent, title, queued, role) = m.update(vcx, |m, _| {
        let s = m.with_host(move |h| h.sessions.iter().find(|s| s.key == key).expect("new session").read_copy());
        (s.parent, s.agent, s.title.clone(), s.queued.iter().map(|q| q.text.clone()).collect::<Vec<_>>(), s.role.clone())
    });
    assert_eq!((parent, agent), (Some(boss), moe_acp::AgentKind::Claude));
    assert_eq!(title, "p".repeat(70));
    assert_eq!(queued, [prompt]);
    assert!(role.is_empty() || role == "chat", "a started session is a plain chat: {role:?}");
}

/// `stop_session`: a worker may stop only itself; the coordinator any session it started; an idle target "was not running";
/// `end:true` archives it.
#[gpui::test]
fn stop_session_rules_and_replies(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let boss = add_session(&m, vcx, "st-boss", "coordinator", "/tmp/st");
    let w1 = add_session(&m, vcx, "st-w1", "worker", "/tmp/st");
    let w2 = add_session(&m, vcx, "st-w2", "worker", "/tmp/st");
    session_mut(&m, vcx, w1, |s| s.parent = Some(boss));
    let stop = |m: &Entity<Moe>, vcx: &mut VisualTestContext, from: &str, target: &str, end: bool| call(m, vcx, &req("stop_session", json!({"session_id": target, "end": end}), Some(from)));
    let e = stop(&m, vcx, "st-w1", "st-w2", false).unwrap_err();
    assert_eq!(e, format!("session {w1} may only stop itself"));
    let e = stop(&m, vcx, "st-boss", "st-w2", false).unwrap_err();
    assert_eq!(e, format!("session {boss} may only stop itself or sessions it started"));
    assert_eq!(stop(&m, vcx, "st-boss", "st-w1", false).unwrap(), format!("session {w1} was not running"));
    session_mut(&m, vcx, w1, |s| s.running = true);
    let r = stop(&m, vcx, "st-boss", "st-w1", false).unwrap();
    assert!(r.starts_with(&format!("cancelled: session {w1}'s turn stops")), "{r}");
    assert_eq!(stop(&m, vcx, "st-boss", "st-w1", true).unwrap(), format!("ended: session {w1} stopped and archived"));
    let (archived, running) = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == w1).map(|s| (s.archived, s.running)).unwrap()));
    assert!(archived && !running);
    assert!(!m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == w2).unwrap().archived)), "the other worker is untouched");
}

// ---- board tools ---------------------------------------------------------------------------

/// `board_list`: the whole-board JSON for the caller's project (or `project`), its WIP and limit.
#[gpui::test]
fn board_list_shape(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    add_session(&m, vcx, "bl-coord", "coordinator", "/nonexistent/343-bl");
    let id = new_card("/nonexistent/343-bl", "first card");
    adopt_card(&m, vcx, id);
    let out = call(&m, vcx, &req("board_list", json!({}), Some("bl-coord"))).unwrap();
    let v: Value = serde_json::from_str(&out).unwrap();
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["adrs", "base_branch", "cards", "checked_out", "project", "projects", "wip", "wip_limit"]);
    assert_eq!(v["project"], "/nonexistent/343-bl");
    assert_eq!((v["wip"].as_i64(), v["wip_limit"].as_i64()), (Some(0), Some(3)));
    assert!(v["base_branch"].is_null() && v["checked_out"].is_null(), "no git there");
    let cards = v["cards"].as_array().unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!((cards[0]["card"].as_i64(), cards[0]["title"].as_str(), cards[0]["lane"].as_str()), (Some(id), Some("first card"), Some("inbox")));
    // A board call without a project and without a session has nowhere to look.
    assert_eq!(call(&m, vcx, &req("board_list", json!({}), None)).unwrap_err(), "project is required (absolute path)");
}

/// `board_add` (coordinator) puts a card in the inbox of a registered project; an unregistered `project` is refused.
/// `board_decide` logs a decision on a card.
#[gpui::test]
fn board_add_and_decide(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    add_session(&m, vcx, "ba-coord", "coordinator", "/nonexistent/343-ba");
    let r = call(&m, vcx, &req("board_add", json!({"title": "new thing", "spec": "do it", "urgent": true}), Some("ba-coord"))).unwrap();
    let id: i64 = r.strip_prefix("card ").and_then(|r| r.strip_suffix(" added to the inbox")).and_then(moe_core::code::parse).expect(&r).id;
    let c = db_card(id);
    assert_eq!((c.project.as_str(), c.title.as_str(), c.spec.as_str(), c.lane.as_str(), c.urgent), ("/nonexistent/343-ba", "new thing", "do it", "inbox", true));
    let e = call(&m, vcx, &req("board_add", json!({"title": "x", "project": "/nonexistent/343-other"}), Some("ba-coord"))).unwrap_err();
    assert!(e.contains("343-other") || e.contains("regist"), "{e}");
    adopt_card(&m, vcx, id);
    assert_eq!(call(&m, vcx, &req("board_decide", json!({"card": id, "text": "go left"}), Some("ba-coord"))).unwrap(), format!("decision logged on card {id_code}", id_code = moe_host::store::code_of(id)));
    moe_host::store::flush();
    let events = moe_host::store::with("test: events", |db| db.events(id)).unwrap();
    assert!(events.iter().any(|e| e.kind == "decision" && e.text == "go left"));
    let last = call(&m, vcx, &req("board_decide", json!({"card": id}), Some("ba-coord"))).unwrap_err();
    // Flaked on macOS CI as "project is required": the caller stopped being proven between two calls (card #655). If it happens again this says which
    // way: the session left the Host, or a token for its key appeared (a bare key then stops proving it).
    if last != "text is required" {
        let keys = m.update(vcx, |m, _| m.with_host(|h| h.sessions.iter().map(|s| (s.id, s.key.clone())).collect::<Vec<_>>()));
        panic!("board_decide without text answered {last:?}; sessions {keys:?}, tokens {:?}", moe_host::store::read("tokens", moe_db::Db::session_tokens));
    }
}

/// Card #664: a notice that connects the coordinator mints its token on moe-io, whenever that lands. The caller is still proven after it,
/// because the test's calls carry the token `add_session` gave the key (a bare key stops proving a session that has one).
#[gpui::test]
fn a_notice_that_connects_the_coordinator_does_not_unprove_its_calls(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    add_session(&m, vcx, "nc-coord", "coordinator", "/nonexistent/664-nc");
    m.update(vcx, |m, _| m.with_host(move |h| h.notify_coordinator(std::path::Path::new("/nonexistent/664-nc"), "a notice".into(), false)));
    assert!(m.update(vcx, |m, _| m.barrier()));
    moe_host::store::flush();
    let tokens = moe_host::store::read("tokens", moe_db::Db::session_tokens).unwrap();
    assert_eq!(tokens.iter().filter(|(k, _)| k == "nc-coord").count(), 1, "one token for the key, however many times it was minted");
    assert_eq!(call(&m, vcx, &req("board_decide", json!({"card": 1}), Some("nc-coord"))).unwrap_err(), "text is required");
}

/// A worker's `board_move`: only its own card, only to building / validating / `needs_you`, never from done,
/// and it must pass the lease epoch (see board.rs for the epoch fencing itself).
#[gpui::test]
fn board_move_role_gate_for_workers(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = new_card("/nonexistent/343-bm", "mine");
    let other = new_card("/nonexistent/343-bm", "not mine");
    let w = add_session(&m, vcx, "bm-w", "worker", "/nonexistent/343-bm");
    session_mut(&m, vcx, w, |s| s.card_id = Some(id));
    adopt_card(&m, vcx, id);
    adopt_card(&m, vcx, other);
    let mv = |m: &Entity<Moe>, vcx: &mut VisualTestContext, card: i64, lane: &str, epoch: Option<i64>| {
        let mut args = json!({"card": card, "lane": lane});
        if let Some(e) = epoch {
            args["epoch"] = e.into();
        }
        call(m, vcx, &req("board_move", args, Some("bm-w")))
    };
    assert_eq!(mv(&m, vcx, id, "ready", Some(1)).unwrap_err(), "a worker moves its card only to building, validating or needs_you");
    assert_eq!(mv(&m, vcx, id, "done", Some(1)).unwrap_err(), "a worker moves its card only to building, validating or needs_you");
    assert_eq!(mv(&m, vcx, other, "building", Some(1)).unwrap_err(), format!("you work on card {id_code}; you can only move that card", id_code = moe_host::store::code_of(id)));
    assert_eq!(mv(&m, vcx, id, "building", None).unwrap_err(), "pass the card's lease epoch");
    assert_eq!(mv(&m, vcx, id, "sideways", Some(1)).unwrap_err(), "a worker moves its card only to building, validating or needs_you");
    // A reviewer reads the board but may only take a card out of validating.
    let rv = add_session(&m, vcx, "bm-r", "reviewer", "/nonexistent/343-bm");
    session_mut(&m, vcx, rv, |s| s.card_id = Some(id));
    let e = call(&m, vcx, &req("board_move", json!({"card": id, "lane": "ready", "epoch": 1}), Some("bm-r"))).unwrap_err();
    assert_eq!(e, "a reviewer moves a card only out of validating, to ready or building");
}

/// A worker called for a done card is told it is over, whatever lane it asks for.
#[gpui::test]
fn board_move_from_done_is_refused_for_workers(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = new_card("/nonexistent/343-bd", "finished");
    moe_host::store::with("test: done", |db| db.move_card(id, "done", None, None)).unwrap();
    let w = add_session(&m, vcx, "bd-w", "worker", "/nonexistent/343-bd");
    session_mut(&m, vcx, w, |s| s.card_id = Some(id));
    adopt_card(&m, vcx, id);
    let e = call(&m, vcx, &req("board_move", json!({"card": id, "lane": "building", "epoch": 1}), Some("bd-w"))).unwrap_err();
    assert_eq!(e, "this card was already integrated and is done; nothing to do, end your turn");
}

/// `spawn_worker`: a worker cannot spawn (depth 1); the coordinator is refused at the WIP limit, naming the numbers.
#[gpui::test]
fn spawn_worker_refusals(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    // The refusals under test are not the disk one: the host's last disk reading says plenty is free, whatever this machine has.
    m.update(vcx, |m, _| m.with_host(move |h| h.autopilot.data_free = Some((Some(1 << 40), std::time::Instant::now()))));
    let project = "/nonexistent/343-sp";
    add_session(&m, vcx, "sp-coord", "coordinator", project);
    let mut busy = vec![];
    for i in 0..3 {
        let id = new_card(project, &format!("busy {i}"));
        moe_host::store::with("test: lease", |db| db.lease(id, &format!("sp-busy-{i}"), None, None, std::time::Duration::from_secs(600))).unwrap();
        busy.push(adopt_card(&m, vcx, id));
    }
    assert!(busy.iter().all(|c| c.lane == "building" && c.in_wip()));
    let next = new_card(project, "waiting");
    adopt_card(&m, vcx, next);
    let e = call(&m, vcx, &req("spawn_worker", json!({"card": next, "brief": "go"}), Some("sp-coord"))).unwrap_err();
    assert_eq!(e, "WIP limit reached (workers 3/3 · gates 0/1). Wait for one to finish, or do it yourself.");
    // A card past building is refused before the limit is looked at.
    let ready = new_card(project, "in review");
    moe_host::store::with("test: ready", |db| db.move_card(ready, "ready", None, None)).unwrap();
    adopt_card(&m, vcx, ready);
    let e = call(&m, vcx, &req("spawn_worker", json!({"card": ready, "brief": "go"}), Some("sp-coord"))).unwrap_err();
    assert_eq!(e, format!("card {ready_code} is in ready: spawn_worker only starts cards in inbox, building or needs_you", ready_code = moe_host::store::code_of(ready)));
    assert_eq!(call(&m, vcx, &req("spawn_worker", json!({"card": next}), Some("sp-coord"))).unwrap_err(), "brief is required");
}

/// Entry for the sibling test files: they cannot name the private `handle_mcp_step`.
pub(crate) fn characterization_call(m: &Entity<Moe>, vcx: &mut VisualTestContext, r: &moe_mcp::Request) -> Result<String, String> {
    call(m, vcx, r)
}

// ---- the UI does not wait for the Host (card #537) -----------------------------------------

/// A sessions-MCP call while the Host is busy: `list_sessions`, `get_session` and `send_message` are asked as one message each and the UI thread
/// returns at once (no wait on the mailbox). Nothing is answered until the Host is free; then each answer is what the tool always gave. The
/// Host is held by a channel and freed by the test: no sleep.
#[gpui::test]
fn mcp_tools_do_not_make_the_ui_wait_for_a_busy_host(cx: &mut TestAppContext) {
    use futures::FutureExt as _;
    let (m, vcx) = moe(cx);
    let boss = add_session(&m, vcx, "mn-boss", "coordinator", "/tmp/mn");
    let kid = add_session(&m, vcx, "mn-kid", "worker", "/tmp/mn");
    // An idle session whose account sleeps: the message waits in its queue instead of connecting an agent, whose later saves would land in the
    // next test's `pending_queues`.
    session_mut(&m, vcx, kid, |s| s.parent = Some(boss));
    put_claude_to_sleep(&m, vcx);
    let (hold, held) = std::sync::mpsc::channel::<()>();
    let waits = moe_host::actor::blocking_calls();
    m.update(vcx, |m, _| m.hpost("test: the Host is busy", move |_| {
        held.recv().ok();
    }));
    let asks = [req("list_sessions", json!({}), Some("mn-boss")), req("get_session", json!({"session_id": "mn-kid"}), Some("mn-boss")), req("send_message", json!({"session_id": "mn-kid", "message": "hi"}), Some("mn-boss"))];
    let mut pending: Vec<_> = asks.iter().map(|r| Box::pin(m.update(vcx, |m, _| m.door_mcp_prepare(r)))).collect();
    assert_eq!(moe_host::actor::blocking_calls(), waits, "asking the Host did not wait for its mailbox");
    for p in &mut pending {
        assert!(p.as_mut().now_or_never().is_none(), "the Host is busy: no answer yet, and the UI thread is free");
    }
    hold.send(()).unwrap();
    let mut answers = vec![];
    for (r, p) in asks.iter().zip(pending) {
        m.update(vcx, |m, _| m.barrier());
        let prep = futures::executor::block_on(p).expect("the Host answers");
        let before = moe_host::actor::blocking_calls();
        // The reads answer at once; `send_message` is the shared Host handler (card #560), a future the window drives without waiting.
        let step = m.update(vcx, |m, cx| m.handle_mcp_step(r, prep, cx));
        assert_eq!(moe_host::actor::blocking_calls(), before, "the window's half of {} did not wait on the mailbox", r.tool);
        answers.push(match step {
            McpStep::Now(r) => r,
            McpStep::Actor(answer) => {
                m.update(vcx, |m, _| m.barrier());
                vcx.foreground_executor().block_test(answer)
            }
            McpStep::Later(_) => panic!("these tools answer at once or by the Host's future"),
        });
        assert_eq!(moe_host::actor::blocking_calls(), before, "answering {} did not wait on the mailbox", r.tool);
    }
    assert!(answers[0].as_ref().unwrap().contains("mn-kid"), "{:?}", answers[0]);
    assert!(answers[1].as_ref().unwrap().contains("\"session_id\": \"mn-kid\""), "{:?}", answers[1]);
    assert!(answers[2].is_ok(), "{:?}", answers[2]);
    // The send queued a message and posted the save of the queue. Like the other tests that queue, leave `pending_queues` empty: a queue left
    // behind is written again by this Host's later saves and lands on the next test's copy of the shared setting.
    m.update(vcx, |m, _| {
        m.session_mut(kid).unwrap().queued.clear();
        m.persist_pending();
    });
    crate::app::characterization::pending_on_disk(&m, vcx);
}
