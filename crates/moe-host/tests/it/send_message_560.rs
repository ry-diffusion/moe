//! Card #560 (ADR 0067's series, card #541): `send_message`, the loop guard and `needs_user` run on the Host, so the desktop and the daemon
//! answer the same message with the same queue and the same `pending_queues` row. These are the host-side halves of the app's
//! `send_message_*` characterization tests (`crates/moe/src/app/characterization/mcp.rs`); the daemon runs the same handler (its test is
//! `crates/moe-daemon/tests/daemon.rs`). In-memory store, no clock, no sleep: the actor answers `serve_prepared` after the delivery ran.
//! One test function owns the store's `pending_queues` setting, so nothing else in this binary writes it.

use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::mcp_serve::serve_prepared;
use moe_host::session::Session;
use serde_json::json;

fn session(id: u64, key: &str, role: &str) -> Session {
    let mut s = Session::new(id, AgentKind::Claude, ".".into(), Level::Off);
    s.key = key.into();
    s.role = role.into();
    s
}

fn start() -> (HostActor, HostHandle) {
    let mut host = Host::new();
    host.sessions.push(session(1, "sm-boss", "coordinator"));
    host.sessions.push(session(2, "sm-kid", "worker"));
    host.sessions[1].running = true;
    let actor = HostActor::start(host);
    let h = actor.handle();
    (actor, h)
}

/// What the daemon's `handle` and the desktop's `handle_mcp_step` both do: prepare on the Host, then serve.
fn send(h: &HostHandle, args: serde_json::Value) -> Result<String, String> {
    let a = args.clone();
    let prep = h.test_call("prepare", move |host| host.mcp_prepare("send_message", &a, Some("sm-boss"), None)).expect("the actor answers");
    futures::executor::block_on(serve_prepared(h.clone(), "send_message".into(), args, prep)).expect("send_message is served").text
}

fn queued(h: &HostHandle, id: u64) -> Vec<(String, Option<String>)> {
    h.test_read("queued", move |host| host.session(id).unwrap().queued.iter().map(|m| (m.text.clone(), m.system.clone())).collect()).unwrap()
}

/// next / later / now on a running session make the queue and the `pending_queues` row the app's characterization test asserts, and the
/// guard blocks the third identical message and takes the fourth to the card's `needs_you`.
#[test]
fn send_message_next_later_now_and_the_loop_guard_on_the_host() {
    let (_actor, h) = start();
    let kid = 2;
    let msg = |text: &str, prio: Option<&str>| {
        let mut args = json!({"session_id": "sm-kid", "message": text});
        if let Some(p) = prio {
            args["priority"] = p.into();
        }
        args
    };

    // (no client here: the steer stays queued, as in the app's test)
    assert_eq!(send(&h, msg("one", None)).unwrap(), format!("steered: session {kid} reads it in its current turn"), "next is the default");
    assert_eq!(send(&h, msg("two", Some("later"))).unwrap(), format!("queued: session {kid} reads it when its turn ends"));
    assert_eq!(send(&h, msg("three", Some("now"))).unwrap(), format!("interrupted: session {kid}'s turn was stopped; it reads this next"));
    let q = queued(&h, kid);
    assert_eq!(q.len(), 3);
    assert!(q[0].0.ends_with("\n> three") && q[1].0.ends_with("\n> one") && q[2].0.ends_with("\n> two"), "now goes first: {q:?}");
    assert!(q.iter().all(|(t, sys)| sys.as_deref() == Some("note") && t.starts_with("[moe] Message from session 1 (")), "{q:?}");

    // The same JSON in `pending_queues` as the app wrote: the queue by session key, in the same order, all notes. Nothing to migrate.
    h.test_call("barrier", |_| ()).unwrap();
    moe_host::store::flush();
    let snap = moe_host::store::load_pending();
    let saved: Vec<&str> = snap.queued["sm-kid"].iter().map(|s| s.text.rsplit('\n').next().unwrap()).collect();
    assert_eq!(saved, ["> three", "> one", "> two"]);
    assert!(snap.queued["sm-kid"].iter().all(|s| s.system.as_deref() == Some("note")));

    // Bad input is refused before anything is queued.
    assert_eq!(send(&h, msg("x", Some("soon"))).unwrap_err(), "priority must be now, next or later, not \"soon\"");
    assert_eq!(send(&h, json!({"session_id": "sm-kid"})).unwrap_err(), "message is required");
    assert_eq!(send(&h, json!({"message": "x"})).unwrap_err(), "session_id is required");
    assert_eq!(queued(&h, kid).len(), 3);

    // The loop guard: two go out, the third is held with the note for the sender, the fourth also reaches the user (the card's needs_you).
    let card = moe_host::store::with("test: card", |db| db.add_card(&moe_db::NewCard { project: "p".into(), title: "loop".into(), ..Default::default() })).unwrap();
    moe_host::store::with("test: lane", |db| db.move_card(card, "building", None, None)).unwrap();
    let c = moe_host::store::with("test: card", |db| db.card(card)).unwrap();
    h.test_call("card", move |host| {
        host.put_card_in_cache(&c);
        host.session_mut(2).unwrap().card_id = Some(card);
    })
    .unwrap();
    let same = || msg("same", Some("later"));
    assert!(send(&h, same()).unwrap().starts_with("queued:"));
    assert!(send(&h, same()).unwrap().starts_with("queued:"));
    let third = send(&h, same()).unwrap();
    assert!(!third.starts_with("queued:") && !third.starts_with("steered:"), "held with the loop-blocked note: {third}");
    assert_eq!(moe_host::store::with("test: card", |db| db.card(card)).unwrap().lane, "building", "the third does not reach the user yet");
    let fourth = send(&h, same()).unwrap();
    assert!(!fourth.starts_with("queued:"), "{fourth}");
    h.test_call("barrier", |_| ()).unwrap();
    moe_host::store::flush();
    let moved = moe_host::store::with("test: card", |db| db.card(card)).unwrap();
    assert_eq!(moved.lane, "needs_you", "the question goes to the card");
    assert!(moved.note.as_deref().is_some_and(|n| n.contains("same")), "{:?}", moved.note);
    assert_eq!(queued(&h, kid).len(), 5, "the held ones are not queued");
}
