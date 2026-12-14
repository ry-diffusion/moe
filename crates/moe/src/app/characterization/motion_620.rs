//! Card #620: a live message (yours or the agent's) rises in over the smooth spring, ends at rest and stops asking for frames;
//! history opened or scrolled into view does not animate; Reduce motion keeps only the fade.

use std::time::Duration;

use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::session::Session;

use super::moe;

fn setup(cx: &mut gpui::TestAppContext, reduce: bool) -> (gpui::Entity<crate::app::Moe>, &mut gpui::VisualTestContext, u64) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, reduce));
    let (m, vcx) = moe(cx);
    let sid = m.update(vcx, |m, _| {
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/m620".into(), Level::default());
        s.key = format!("m620-{id}");
        s.transcript_loaded = true;
        for i in 0..3 {
            s.t.push_user(format!("old question {i}"), vec![]);
            s.t.items.push(Item::Agent { text: format!("old answer {i}"), images: vec![] });
        }
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        id
    });
    vcx.run_until_parked();
    (m, vcx, sid)
}

fn frames_until_still(vcx: &mut gpui::VisualTestContext) -> usize {
    for n in 0..400 {
        vcx.executor().advance_clock(Duration::from_millis(16));
        vcx.run_until_parked();
        if vcx.update(gpui::Window::simulate_next_frame) == 0 {
            return n;
        }
    }
    panic!("the entry never finished");
}

#[gpui::test]
fn history_does_not_animate_a_live_message_does(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid) = setup(cx, false);
    assert!(m.update(vcx, |m, _| m.ui.fresh_rows.borrow().is_empty()), "opened history is not an arrival");
    frames_until_still(vcx);

    m.update(vcx, |m, _| {
        let mut s = m.session_mut(sid).unwrap();
        s.t.push_user("a new question".into(), vec![]);
    });
    m.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    assert_eq!(m.update(vcx, |m, _| m.ui.fresh_rows.borrow().len()), 1, "the new message is a live arrival");
    // It animates for a few frames, then nothing is requested any more.
    let n = frames_until_still(vcx);
    assert!(n >= 3, "it animated over several frames, got {n}");
    for _ in 0..20 {
        vcx.executor().advance_clock(Duration::from_millis(100));
        vcx.run_until_parked();
        assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0, "no frame after it ended");
    }
}

#[gpui::test]
fn reduce_motion_still_marks_the_arrival_but_only_fades(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid) = setup(cx, true);
    frames_until_still(vcx);
    m.update(vcx, |m, _| {
        let mut s = m.session_mut(sid).unwrap();
        s.t.push_user("q".into(), vec![]);
        s.t.items.push(Item::Agent { text: "a new answer".into(), images: vec![] });
    });
    m.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    assert_eq!(m.update(vcx, |m, _| m.ui.fresh_rows.borrow().len()), 1, "the question; an answer grows in place and does not rise (card #645)");
    frames_until_still(vcx);
}

fn tool_call() -> serde_json::Value {
    serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Edit", "kind": "edit", "status": "completed", "content": [{"type": "diff", "path": "/w/f.rs", "oldText": "a", "newText": "b"}]}})
}

/// Opening and closing a tool card animates its height, and each ends and stops asking for frames. (Run under both settings.)
fn tool_card(cx: &mut gpui::TestAppContext, reduce: bool) {
    let (m, vcx, sid) = setup(cx, reduce);
    m.update(vcx, |m, _| {
        let mut s = m.session_mut(sid).unwrap();
        s.t.apply(&tool_call());
    });
    m.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    frames_until_still(vcx);
    let idx = 6;
    m.update(vcx, |m, cx| m.toggle_open(sid, idx, cx));
    vcx.run_until_parked();
    let n = frames_until_still(vcx);
    if !reduce {
        assert!(n >= 3, "opening animated over several frames, got {n}");
    }
    assert!(m.update(vcx, |m, _| m.open.contains(&(sid, idx))));
    m.update(vcx, |m, cx| m.toggle_open(sid, idx, cx));
    vcx.run_until_parked();
    frames_until_still(vcx);
    assert!(m.update(vcx, |m, _| !m.open.contains(&(sid, idx))));
    for _ in 0..20 {
        vcx.executor().advance_clock(Duration::from_millis(100));
        vcx.run_until_parked();
        assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0, "no frame after it ended");
    }
}

#[gpui::test]
fn tool_card_height_animates_and_stops(cx: &mut gpui::TestAppContext) {
    tool_card(cx, false);
}

#[gpui::test]
fn tool_card_under_reduce_motion_fades_and_stops(cx: &mut gpui::TestAppContext) {
    tool_card(cx, true);
}

/// A toast drops in, ends at rest and stops asking for frames.
#[gpui::test]
fn toast_enters_and_stops(cx: &mut gpui::TestAppContext) {
    use moe_core::notice::{Color, Notification, Progress};
    let (m, vcx, _) = setup(cx, false);
    frames_until_still(vcx);
    m.update(vcx, |m, cx| {
        m.notify("t620", Notification { title: "hello".into(), body: None, color: Color::Accent, progress: Progress::None, sticky: true, buttons: vec![] });
        cx.notify();
    });
    vcx.run_until_parked();
    let n = frames_until_still(vcx);
    assert!(n >= 3, "the toast animated over several frames, got {n}");
    for _ in 0..20 {
        vcx.executor().advance_clock(Duration::from_millis(100));
        vcx.run_until_parked();
        assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0, "no frame after it ended");
    }
}

/// Switching between the Orchestrator and the Board fades the incoming tab in, then stops; a plain re-render does not replay it.
#[gpui::test]
fn tab_switch_crossfades_and_stops(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = setup(cx, false);
    frames_until_still(vcx);
    m.update(vcx, |m, cx| m.open_board(std::path::PathBuf::from("/m620"), cx));
    vcx.run_until_parked();
    let n = frames_until_still(vcx);
    assert!(n >= 3, "the board faded in over several frames, got {n}");
    m.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0, "a re-render of the same tab does not replay it");
    m.update(vcx, |m, cx| {
        m.board = None;
        cx.notify();
    });
    vcx.run_until_parked();
    let n = frames_until_still(vcx);
    assert!(n >= 3, "the orchestrator faded back in, got {n}");
}
