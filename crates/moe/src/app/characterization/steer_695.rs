//! Card #695: a message sent while the agent works. While it waits for the agent to read it, it is your bubble with the state
//! "joining the turn" (a steer: no "send now", it is already on its way); once the agent takes it, it is a user bubble in the
//! conversation at that point and the agent's later lines sit below it. An agent that can only queue (agy, plain ACP) keeps
//! the card #648 look: "queued", with "send now", until the next turn.

use std::time::Duration;

use gpui::{Entity, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::session::{PendingMessage, Session};

use super::{moe, settle};
use crate::app::Moe;

fn setup(cx: &mut gpui::TestAppContext, agent: AgentKind, steering: bool) -> (Entity<Moe>, &mut VisualTestContext, u64, u64) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, false));
    let (m, vcx) = moe(cx);
    let (sid, mid) = m.update(vcx, |m, _| {
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, agent, "/m695".into(), Level::default());
        s.key = format!("m695-{id}");
        s.transcript_loaded = true;
        s.running = true;
        s.t.push_user("first question".into(), vec![]);
        s.t.items.push(Item::Agent { text: "before the steer".into(), images: vec![] });
        let mut msg = PendingMessage::new("change course".into(), vec![], None);
        msg.steering = steering;
        let mid = msg.id;
        s.queued.push(msg);
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        (id, mid)
    });
    vcx.run_until_parked();
    frame(vcx);
    (m, vcx, sid, mid)
}

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn has(vcx: &mut VisualTestContext, what: &str, mid: u64) -> bool {
    vcx.debug_bounds(Box::leak(format!("{what}-{mid}").into_boxed_str())).is_some()
}

#[gpui::test]
fn a_steer_waiting_for_the_agent_has_no_send_now_but_keeps_edit_and_delete(cx: &mut gpui::TestAppContext) {
    for dark in [false, true] {
        let (_m, vcx, _sid, mid) = setup(cx, AgentKind::Claude, true);
        vcx.update(|_, cx| gpui::component::Theme::change(if dark { gpui::component::ThemeMode::Dark } else { gpui::component::ThemeMode::Light }, None, cx));
        vcx.run_until_parked();
        frame(vcx);
        assert!(has(vcx, "queue-edit", mid), "dark={dark}: edit stays");
        assert!(has(vcx, "queue-remove", mid), "dark={dark}: delete stays");
        assert!(!has(vcx, "queue-now", mid), "dark={dark}: it is already joining the turn");
    }
}

#[gpui::test]
fn a_message_that_only_queues_keeps_the_648_look_in_both_themes(cx: &mut gpui::TestAppContext) {
    for dark in [false, true] {
        let (_m, vcx, _sid, mid) = setup(cx, AgentKind::Agy, false);
        vcx.update(|_, cx| gpui::component::Theme::change(if dark { gpui::component::ThemeMode::Dark } else { gpui::component::ThemeMode::Light }, None, cx));
        vcx.run_until_parked();
        frame(vcx);
        for what in ["queue-now", "queue-edit", "queue-remove"] {
            assert!(has(vcx, what, mid), "dark={dark}: {what} is under a queued message");
        }
    }
}

#[gpui::test]
fn a_refused_steer_goes_back_to_queued_with_send_now(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid, mid) = setup(cx, AgentKind::Claude, true);
    m.update(vcx, |m, cx| {
        m.with_host(move |h| h.sessions.iter_mut().find(|s| s.id == sid).unwrap().queued[0].steering = false);
        m.refresh_snapshot(cx);
        cx.notify();
    });
    vcx.run_until_parked();
    frame(vcx);
    assert!(has(vcx, "queue-now", mid), "waits for the next turn like any queued message");
}

#[gpui::test]
fn a_taken_steer_is_a_user_bubble_between_the_agent_lines_in_the_order_it_entered(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid, mid) = setup(cx, AgentKind::Claude, true);
    m.update(vcx, |m, cx| {
        m.with_host(move |h| {
            let s = h.sessions.iter_mut().find(|s| s.id == sid).unwrap();
            // The agent reads it in the middle of the turn, then keeps writing.
            s.accept_steer(mid);
            s.t.items.push(Item::Agent { text: "after the steer".into(), images: vec![] });
        });
        m.refresh_snapshot(cx);
        cx.notify();
    });
    vcx.run_until_parked();
    settle(&m, vcx);
    frame(vcx);
    let order: Vec<String> = m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.sessions.iter().find(|s| s.id == sid).unwrap().t.items.iter().map(|it| match it {
                Item::User { text, .. } | Item::Agent { text, .. } => text.clone(),
                _ => "other".into(),
            }).collect()
        })
    });
    assert_eq!(order, ["first question", "before the steer", "change course", "after the steer"]);
    assert!(!has(vcx, "queue-remove", mid), "it left the waiting state");
    assert!(vcx.debug_bounds("ub").is_some(), "and is drawn as a user bubble");
}
