//! Card #648: a message waiting in the queue is drawn in the transcript as your bubble (a little faded, "Queued" under it) with its
//! own actions (Send now, Edit, Delete) and there is no "One message pending" band over the composer. The actions go through the
//! Host's existing queue commands (`queue_action`); when the message leaves the queue its row stays where the bubble was.

use std::time::Duration;

use gpui::{Entity, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::session::{PendingMessage, Session};

use super::{moe, settle};
use crate::app::Moe;

/// A session on screen whose agent is busy (Agy cannot steer, so a queued message stays local) with `texts` queued behind the turn.
fn setup<'a>(cx: &'a mut gpui::TestAppContext, texts: &[&str]) -> (Entity<Moe>, &'a mut VisualTestContext, u64, Vec<u64>) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, false));
    let (m, vcx) = moe(cx);
    let texts: Vec<String> = texts.iter().map(ToString::to_string).collect();
    let (sid, mids) = m.update(vcx, |m, _| {
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Agy, "/m648".into(), Level::default());
        s.key = format!("m648-{id}");
        s.transcript_loaded = true;
        s.running = true;
        s.t.push_user("first question".into(), vec![]);
        s.t.items.push(Item::Agent { text: "working on it".into(), images: vec![] });
        let mids = texts.iter().map(|t| {
            let msg = PendingMessage::new(t.clone(), vec![], None);
            let mid = msg.id;
            s.queued.push(msg);
            mid
        }).collect();
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        (id, mids)
    });
    vcx.run_until_parked();
    frame(vcx);
    (m, vcx, sid, mids)
}

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn queued(m: &Entity<Moe>, vcx: &mut VisualTestContext, id: u64) -> Vec<String> {
    m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).map_or_default(|s| s.queued.iter().map(|q| q.text.clone()).collect())))
}

/// Where the action of a queued message is drawn (the selector is built per message, so it is leaked: a test, a few bytes).
fn bounds(vcx: &mut VisualTestContext, what: &str, mid: u64) -> Option<gpui::Bounds<gpui::Pixels>> {
    vcx.debug_bounds(Box::leak(format!("{what}-{mid}").into_boxed_str()))
}

fn click(m: &Entity<Moe>, vcx: &mut VisualTestContext, what: &str, mid: u64) {
    let at = bounds(vcx, what, mid).unwrap_or_else(|| panic!("{what} of message {mid} is drawn"));
    vcx.simulate_click(at.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    settle(m, vcx);
    frame(vcx);
}

#[gpui::test]
fn queued_messages_are_bubbles_at_the_end_each_with_its_actions_in_order(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _sid, mids) = setup(cx, &["one", "two", "three"]);
    let ys: Vec<_> = mids.iter().map(|mid| {
        for what in ["queue-now", "queue-edit", "queue-remove"] {
            assert!(bounds(vcx, what, *mid).is_some(), "{what} is under message {mid}");
        }
        bounds(vcx, "queue-now", *mid).unwrap().origin.y
    }).collect();
    assert!(ys[0] < ys[1] && ys[1] < ys[2], "in queue order, top to bottom: {ys:?}");
}

#[gpui::test]
fn the_pending_band_is_gone(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _sid, _mids) = setup(cx, &["one", "two"]);
    assert!(vcx.debug_bounds("queue-toggle").is_none(), "no band header toggle");
    assert!(vcx.debug_bounds("queue-rows").is_none(), "no band rows");
    // The strings of the band are gone from both languages, and the new ones are in both.
    for ftl in [include_str!("../../../../moe-i18n/locales/en.ftl"), include_str!("../../../../moe-i18n/locales/pt-BR.ftl")] {
        for gone in ["queue-count", "queue-actions", "queue-expand", "queue-collapse"] {
            assert!(!ftl.lines().any(|l| l.starts_with(&format!("{gone} "))), "{gone} is removed");
        }
        for key in ["queue-label", "queue-now", "queue-now-tip", "queue-edit", "queue-edit-tip", "queue-remove", "queue-remove-tip"] {
            assert!(ftl.lines().any(|l| l.starts_with(&format!("{key} = "))), "{key} exists");
        }
    }
}

#[gpui::test]
fn delete_takes_it_out_of_the_queue_and_keeps_the_others(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid, mids) = setup(cx, &["one", "two", "three"]);
    click(&m, vcx, "queue-remove", mids[1]);
    assert_eq!(queued(&m, vcx, sid), ["one", "three"]);
    assert!(bounds(vcx, "queue-remove", mids[1]).is_none(), "its bubble is gone");
    assert!(bounds(vcx, "queue-remove", mids[2]).is_some(), "the others stay, each with its actions");
}

#[gpui::test]
fn edit_puts_the_text_back_in_the_composer(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid, mids) = setup(cx, &["one", "two"]);
    click(&m, vcx, "queue-edit", mids[0]);
    assert_eq!(queued(&m, vcx, sid), ["two"]);
    assert_eq!(m.update(vcx, |m, cx| m.composer.read(cx).value().to_string()), "one");
}

#[gpui::test]
fn send_now_goes_through_the_queue_command_and_comes_first(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid, mids) = setup(cx, &["one", "two", "three"]);
    click(&m, vcx, "queue-now", mids[2]);
    // Same plan as the old band's button (card #507's characterization): ahead of the queue, the others keep their order.
    assert_eq!(queued(&m, vcx, sid), ["three", "one", "two"]);
}

#[gpui::test]
fn a_message_that_leaves_the_queue_becomes_a_row_without_the_rise(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid, _mids) = setup(cx, &["one"]);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            let s = h.sessions.iter_mut().find(|s| s.id == sid).unwrap();
            s.queued.clear();
            s.t.push_user("one".into(), vec![]);
        });
    });
    m.update(vcx, |m, cx| {
        m.refresh_snapshot(cx);
        cx.notify();
    });
    vcx.run_until_parked();
    frame(vcx);
    assert_eq!(m.update(vcx, |m, _| m.ui.dequeued_rows.borrow().len()), 1, "the row fades from the queued look in place");
    assert!(m.update(vcx, |m, _| m.ui.fresh_rows.borrow().is_empty()), "and does not rise from below");
    for _ in 0..400 {
        vcx.executor().advance_clock(Duration::from_millis(16));
        vcx.run_until_parked();
        if vcx.update(gpui::Window::simulate_next_frame) == 0 {
            return;
        }
    }
    panic!("the settle never finished");
}
