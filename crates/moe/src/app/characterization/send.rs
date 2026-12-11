//! The send path and `pending_queues` (card #343, area 2); the MCP `send_message` side is in `mcp.rs`.

use gpui::TestAppContext;
use moe_acp::AgentKind;
use moe_core::{Item, Level};

use super::{add_session, moe};
use moe_host::session::{PendingMessage, Session};

fn kid() -> Session {
    Session::new(1, AgentKind::Claude, "/tmp".into(), Level::default())
}

/// A steer the agent confirmed moves the queued message into the transcript as the user's (or Moe's note) message,
/// in place of the queue entry. A message that is not being steered stays queued.
#[test]
fn a_taken_steer_leaves_the_queue_and_enters_the_transcript() {
    let mut s = kid();
    let (a, b) = (PendingMessage::new("steer me".into(), vec![], Some("note")), PendingMessage::new("wait".into(), vec![], None));
    let (aid, bid) = (a.id, b.id);
    s.queued = vec![a, b];
    s.accept_steer(aid);
    assert_eq!(s.queued.len(), 2, "not marked as steering: nothing happens");
    s.queued[0].steering = true;
    s.accept_steer(bid);
    assert_eq!(s.queued.len(), 2, "only the message that was sent as a steer is taken");
    s.accept_steer(aid);
    assert_eq!(s.queued.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["wait"]);
    match &s.t.items.to_vec()[..] {
        [Item::User { text, system, at, .. }] => assert_eq!((text.as_str(), system.as_deref(), *at > 0), ("steer me", Some("note"), true)),
        other => panic!("{other:?}"),
    }
}

/// A user message to a session that cannot send yet (its account sleeps) waits in order; a `migrate` hand-off
/// goes to the front. Every change is saved in `pending_queues` by session key (ADR 0038), and a restart gives it back in order.
#[gpui::test]
fn queued_messages_keep_order_survive_a_restart_and_the_migrate_handoff_goes_first(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "snd-k", "chat", "/tmp/snd");
    m.update(vcx, |m, _| {
        m.host.sleeps.put(&moe_core::sleep::key("claude", None), i64::MAX / 2);
    });
    m.update(vcx, |m, cx| {
        m.send_user(id, "first".into(), vec![], cx);
        m.send_user(id, "second".into(), vec![], cx);
        m.send_system(id, "[moe] note".into(), "note", cx);
        m.send_system(id, "handoff".into(), "migrate", cx);
    });
    let order = |m: &mut crate::app::Moe| m.host.sessions.iter().find(|s| s.id == id).unwrap().queued.iter().map(|q| (q.text.clone(), q.system.clone())).collect::<Vec<_>>();
    let want = vec![("handoff".to_string(), Some("migrate".to_string())), ("first".into(), None), ("second".into(), None), ("[moe] note".into(), Some("note".into()))];
    assert_eq!(m.update(vcx, |m, _| order(m)), want);

    let snap = moe_host::store::load_pending();
    let saved: Vec<(String, Option<String>)> = snap.queued["snd-k"].iter().map(|q| (q.text.clone(), q.system.clone())).collect();
    assert_eq!(saved, want, "what is saved is what is queued");

    // The restart: the queue is gone from memory, `restore_pending` reads it back.
    m.update(vcx, |m, _| {
        m.session_mut(id).unwrap().queued.clear();
        m.restore_pending();
    });
    assert_eq!(m.update(vcx, |m, _| order(m)), want);

    // Emptying the queues clears the saved setting.
    m.update(vcx, |m, _| {
        m.session_mut(id).unwrap().queued.clear();
        m.persist_pending();
    });
    assert!(moe_host::store::load_pending().queued.is_empty());
}

/// Coordinator notices are saved with the queues, keyed by the coordinator's session key, and come back as notices.
#[gpui::test]
fn coordinator_notices_are_saved_and_restored(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "snd-c", "coordinator", "/tmp/snd");
    m.update(vcx, |m, _| {
        m.host.coord_queue.insert(id, vec!["card #1 moved".into(), "card #2 moved".into()]);
        m.persist_pending();
    });
    assert_eq!(moe_host::store::load_pending().coord_queue["snd-c"], ["card #1 moved", "card #2 moved"]);
    m.update(vcx, |m, _| {
        m.host.coord_queue.clear();
        m.restore_pending();
    });
    assert_eq!(m.update(vcx, |m, _| m.host.coord_queue.get(&id).cloned()), Some(vec!["card #1 moved".to_string(), "card #2 moved".to_string()]));
    m.update(vcx, |m, _| {
        m.host.coord_queue.clear();
        m.persist_pending();
    });
}
