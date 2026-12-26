//! The send path and `pending_queues` (card #343, area 2); the MCP `send_message` side is in `mcp.rs`.

use gpui::TestAppContext;
use moe_acp::AgentKind;
use moe_core::{Item, Level};

use super::{add_session, moe, settle};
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
        m.with_host(move |h| h.sleeps.put(&moe_core::sleep::key("claude", None), i64::MAX / 2));
    });
    m.update(vcx, |m, cx| {
        m.send_user(id, "first".into(), vec![], cx);
        m.send_user(id, "second".into(), vec![], cx);
        m.send_system(id, "[moe] note".into(), "note", cx);
        m.send_system(id, "handoff".into(), "migrate", cx);
    });
    settle(&m, vcx);
    let order = |m: &mut crate::app::Moe| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().queued.iter().map(|q| (q.text.clone(), q.system.clone())).collect::<Vec<_>>());
    let want = vec![("handoff".to_string(), Some("migrate".to_string())), ("first".into(), None), ("second".into(), None), ("[moe] note".into(), Some("note".into()))];
    assert_eq!(m.update(vcx, |m, _| order(m)), want);

    moe_host::store::flush();
    let snap = crate::app::characterization::pending_on_disk(&m, vcx);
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
    moe_host::store::flush();
    assert!(crate::app::characterization::pending_on_disk(&m, vcx).queued.is_empty());
}

/// Coordinator notices are saved with the queues, keyed by the coordinator's session key, and come back as notices.
#[gpui::test]
fn coordinator_notices_are_saved_and_restored(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "snd-c", "coordinator", "/tmp/snd");
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.coord_queue.insert(id, vec!["card #1 moved".into(), "card #2 moved".into()]));
        m.persist_pending();
    });
    moe_host::store::flush();
    assert_eq!(crate::app::characterization::pending_on_disk(&m, vcx).coord_queue["snd-c"], ["card #1 moved", "card #2 moved"]);
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.coord_queue.clear());
        m.restore_pending();
    });
    assert_eq!(m.update(vcx, |m, _| m.with_host(move |h| h.coord_queue.get(&id).cloned())), Some(vec!["card #1 moved".to_string(), "card #2 moved".to_string()]));
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.coord_queue.clear());
        m.persist_pending();
    });
}

/// The agent event's UI effects (card #501, ADR 0061): the Host decides, the shell runs them when the Host's answer to the
/// event lands (card #537), in the same task as the event.
#[gpui::test]
fn a_question_card_takes_the_keyboard_in_the_same_event(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "fx-q", "chat", "/tmp/fx");
    m.update(vcx, |m, _| assert_eq!(m.ask_autofocus, None));
    let plain = moe_acp::Event::Permission { id: serde_json::json!(1), params: serde_json::json!({"toolCall": {"title": "Bash"}, "options": []}) };
    let task = m.update(vcx, |m, cx| m.on_event(id, plain, cx));
    super::finish(&m, vcx, task);
    m.update(vcx, |m, _| assert_eq!(m.ask_autofocus, None, "a plain permission does not take the keyboard"));
    let ask = moe_acp::Event::Permission { id: serde_json::json!(2), params: serde_json::json!({"toolCall": {"title": "Ask", "_meta": {"moe": {"questions": []}}}, "options": []}) };
    let task = m.update(vcx, |m, cx| m.on_event(id, ask, cx));
    super::finish(&m, vcx, task);
    m.update(vcx, |m, _| assert_eq!(m.ask_autofocus, Some(id), "set by the event's effect, when the Host's answer lands"));
}

#[gpui::test]
fn a_rejected_rate_limit_puts_the_agent_to_sleep_in_the_same_event(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "fx-r", "chat", "/tmp/fx2");
    let key = moe_core::sleep::key("claude", None);
    let task = m.update(vcx, |m, cx| {
        m.with_host(move |h| h.limit_mode = moe_core::sleep::LimitMode::Sleep);
        let key = key.clone();
        m.with_host(move |h| h.sleeps.clear(&key));
        let reset = crate::app::sleep::now_secs() + 3600;
        let ev = moe_acp::Event::Update(serde_json::json!({"update": {"sessionUpdate": "session_info_update", "_meta": {"moe": {"rateLimit": {"rateLimitType": "five_hour", "status": "rejected", "resetsAt": reset}}}}}));
        m.on_event(id, ev, cx)
    });
    super::finish(&m, vcx, task);
    m.update(vcx, |m, _| assert!(m.with_host(move |h| h.sleeps.until(&key).is_some()), "the quota hit ran with the event"));
}

/// No UI freeze on a big send (card #501): the call on the UI thread, with a 4 MB message and big images (base64
/// is done off the thread), stays inside the stall detector's budget (`slow`). Both doors: a
/// session that can send, and one whose agent sleeps (the message is held and saved).
#[gpui::test]
fn a_big_send_does_not_hold_the_ui_thread(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "big-k", "chat", "/tmp/big");
    let text = "lorem ipsum ".repeat(350_000);
    let images = |n: usize| (0..n).map(|i| moe_core::Img::new("image/png", vec![i as u8; 3 << 20])).collect::<Vec<_>>();
    // The stall detector's 100 ms is for release. A debug build runs the base64 of 18 MB of images about 10x slower,
    // so the debug limit is 1.5 s: it catches a long wait on this thread; the held send below is the one that catches the encoding.
    let limit = std::time::Duration::from_millis(if cfg!(debug_assertions) { 1500 } else { 100 });

    let (imgs, t) = (images(6), text.clone());
    let took = m.update(vcx, |m, cx| {
        let t0 = std::time::Instant::now();
        m.send_user(id, t, imgs, cx);
        t0.elapsed()
    });
    assert!(took < limit, "send_user held the UI thread for {took:?}");

    m.update(vcx, |m, _| m.with_host(move |h| h.sleeps.put(&moe_core::sleep::key("claude", None), i64::MAX / 2)));
    // The held send only stages the queue on this thread; base64, JSON and the write run on moe-io (card #504), so
    // this one has a much tighter limit, in debug too. 48 images because the encoding must cost well over the limit to be seen: 6 take only
    // about 16 ms (base64 is a dependency, optimized even in debug), 48 take over 100 ms (card #1124).
    let held_limit = std::time::Duration::from_millis(50);
    let took = super::quickest(held_limit, || {
        let (imgs, t) = (images(48), text.clone());
        m.update(vcx, |m, cx| {
            let t0 = std::time::Instant::now();
            m.send_user(id, t, imgs, cx);
            m.persist_pending();
            t0.elapsed()
        })
    });
    assert!(took < held_limit, "a held send held the UI thread for {took:?}");
}

/// Card #514: a migration runs on the Host actor. The swap, the save and the handoff text are decided there; the shell only sends what
/// the Host parked, and the handoff goes to the front of what was queued (the existing rule), in the Host's language.
#[gpui::test]
fn a_migration_decided_on_the_host_sends_its_handoff_first(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "mig-k", "chat", "/tmp/mig");
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.sleeps.put(&moe_core::sleep::key("codex", None), i64::MAX / 2);
            h.set_lang(moe_i18n::Lang::En);
        });
    });
    // Two messages the user already sent and that wait in the queue: set up on the Host, not by `send_user`, which races the connect
    // that a send starts (whether the text reached the transcript before the migration depended on how fast the connect failed).
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            let s = h.sessions.iter_mut().find(|s| s.id == id).unwrap();
            for text in ["first", "second"] {
                s.t.push_user(text.into(), vec![]);
                s.queued.push(moe_host::session::PendingMessage::new(text.into(), vec![], None));
            }
        });
    });
    settle(&m, vcx);
    // The second half of a cross-engine migration (the `git status` came back): it runs whole on the actor.
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            let cm = moe_host::migrate::CrossMigration {
                sid: id,
                role: "chat".into(),
                has_parent: false,
                was_active: false,
                was_sleep_cut: false,
                last_failed: false,
                from_label: "Claude".into(),
                to_label: "Codex".into(),
                target_agent: AgentKind::Codex,
                target_profile: None,
                target_models: moe_host::session::default_models(AgentKind::Codex),
                target_model: None,
                card_lane: None,
                card_ctx: None,
                cwd: "/tmp/mig".into(),
                back: None,
            };
            h.finish_migration(cm, None);
        });
    });
    settle(&m, vcx);
    let (agent, queue) = m.update(vcx, |m, _| m.with_host(move |h| {
        let s = h.sessions.iter().find(|s| s.id == id).unwrap();
        (s.agent, s.queued.iter().map(|q| (q.text.clone(), q.system.clone())).collect::<Vec<_>>())
    }));
    assert_eq!(agent, AgentKind::Codex, "the Host swapped the engine");
    // Today's text and order, unchanged: the handoff names both engines and carries the context, and it is the head of the queue.
    assert_eq!(queue[0].1.as_deref(), Some("migrate"), "the handoff goes first: {queue:?}");
    assert!(queue[0].0.starts_with("[moe] Session migrated from Claude to Codex while idle."), "{queue:?}");
    assert!(queue[0].0.contains("**User**: first") && queue[0].0.contains("**User**: second"), "{queue:?}");
}

/// Card #514: a model change on the same engine and account is decided on the Host and takes effect in place; migrating to what the
/// session already is changes nothing.
#[gpui::test]
fn a_model_switch_in_place_is_decided_on_the_host(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "mig-m", "chat", "/tmp/mig-m");
    let model = |m: &mut crate::app::Moe| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().model.clone());
    m.update(vcx, |m, cx| m.migrate_session_to_profile(id, AgentKind::Claude, None, Some("sonnet".into()), cx));
    settle(&m, vcx);
    assert_eq!(m.update(vcx, |m, _| model(m)).as_deref(), Some("sonnet"));
    let agent_before = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().agent));
    m.update(vcx, |m, cx| m.migrate_session_to_profile(id, AgentKind::Claude, None, Some("sonnet".into()), cx));
    settle(&m, vcx);
    assert_eq!(m.update(vcx, |m, _| model(m)).as_deref(), Some("sonnet"));
    assert_eq!(agent_before, AgentKind::Claude);
}

/// Card #514: what the window edits (`thinking_display`) reaches the Host and what the Host discovered (models) reaches the picker, both
/// through the published snapshot, and the next connect reads the Host's value.
#[gpui::test]
fn the_window_setting_and_the_discovered_models_travel_through_the_host_snapshot(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| {
        m.door_set_thinking_display("omitted".into());
        m.door_models_discovered(vec![(AgentKind::Agy, vec![moe_host::session::ModelOpt { id: "gpt-found".into(), name: "Found".into(), efforts: vec![] }])]);
        cx.notify();
    });
    settle(&m, vcx);
    m.update(vcx, super::super::Moe::refresh_snapshot);
    assert_eq!(m.update(vcx, |m, _| m.thinking_display().to_string()), "omitted");
    assert_eq!(m.update(vcx, |m, _| m.with_host(move |h| h.thinking_display.clone())), "omitted", "the next connect reads this one");
    let ids: Vec<String> = m.update(vcx, |m, _| m.models_for(AgentKind::Agy).into_iter().map(|x| x.id).collect());
    assert_eq!(ids, ["gpt-found"]);
}
