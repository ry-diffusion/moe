//! Card #633: what leaves (a toast, a band, a popover, the `/` list, a tab) stays in the model for the motion module's exit
//! duration, takes no input meanwhile, can be brought back mid-exit, and costs nothing once it has gone.

use std::time::Duration;

use moe_plugins::wit_ui::{Color, Notification, Progress};
use moe_ui::motion::{EXIT_DURATION, REDUCED_FADE};

use super::moe;


pub(super) fn step(vcx: &mut gpui::VisualTestContext, ms: u64) {
    vcx.executor().advance_clock(Duration::from_millis(ms));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

/// No frame is requested and the clock moving makes no render: the CPU is parked.
pub(super) fn assert_parked(vcx: &mut gpui::VisualTestContext) {
    for _ in 0..20 {
        vcx.executor().advance_clock(Duration::from_millis(100));
        vcx.run_until_parked();
        assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0, "no frame once it is over");
    }
}

fn settle(vcx: &mut gpui::VisualTestContext) {
    for _ in 0..60 {
        step(vcx, 16);
    }
}

fn toast(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, id: &str) {
    m.update(vcx, |m, cx| {
        m.notify(id, Notification { title: "hello".into(), body: None, color: Color::Accent, progress: Progress::None, sticky: true, buttons: vec![] });
        cx.notify();
    });
    vcx.run_until_parked();
    settle(vcx);
}

fn present(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, id: &str) -> bool {
    m.update(vcx, |m, _| m.toasts.visible().0.iter().any(|t| t.id == id))
}

fn toast_exit(cx: &mut gpui::TestAppContext, reduce: bool) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, reduce));
    let (m, vcx) = moe(cx);
    toast(&m, vcx, "t633");
    let dur = if reduce { REDUCED_FADE } else { EXIT_DURATION };
    m.update(vcx, |m, cx| m.dismiss_toast(crate::toast::APP, "t633", cx));
    vcx.run_until_parked();
    assert!(m.update(vcx, |m, _| m.toasts.is_leaving(crate::toast::APP, "t633")));
    assert!(present(&m, vcx, "t633"), "still in the tree when it starts leaving");
    step(vcx, (dur.as_millis() as u64) / 2);
    assert!(present(&m, vcx, "t633"), "still there half way");
    step(vcx, dur.as_millis() as u64);
    assert!(!present(&m, vcx, "t633"), "gone after the exit duration");
    assert!(m.update(vcx, |m, _| m.toasts.next_exit().is_none() && m.exit_wake_idle()));
    assert_parked(vcx);
}

#[gpui::test]
fn a_toast_leaves_the_model_after_the_exit_duration_and_the_cpu_parks(cx: &mut gpui::TestAppContext) {
    toast_exit(cx, false);
}

#[gpui::test]
fn under_reduce_motion_a_toast_waits_the_150_ms_fade(cx: &mut gpui::TestAppContext) {
    toast_exit(cx, true);
}

#[gpui::test]
fn a_leaving_toast_takes_no_click(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    toast(&m, vcx, "a");
    toast(&m, vcx, "b");
    m.update(vcx, |m, cx| m.dismiss_toast(crate::toast::APP, "b", cx));
    vcx.run_until_parked();
    step(vcx, 16);
    // "b" is the newest, so it is the first card: its ×. A click that reached it would remove "b" on the spot.
    let x = vcx.debug_bounds("toast-x-b").expect("b's × is drawn");
    vcx.simulate_click(x.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert!(present(&m, vcx, "b"), "the click did not reach the leaving toast");
    assert!(m.update(vcx, |m, _| m.toasts.is_leaving(crate::toast::APP, "b")), "and it is still leaving");
    step(vcx, 300);
    let (pb, pa) = (present(&m, vcx, "b"), present(&m, vcx, "a"));
    assert!(!pb && pa, "b={pb} a={pa}");
    // Control: the same click on a toast that is not leaving does reach it.
    let x = vcx.debug_bounds("toast-x-a").expect("a's ×");
    vcx.simulate_click(x.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert!(m.update(vcx, |m, _| m.toasts.is_leaving(crate::toast::APP, "a")), "a live toast takes the click");
}

#[gpui::test]
fn a_toast_shown_again_mid_exit_stays(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    toast(&m, vcx, "t633");
    m.update(vcx, |m, cx| m.dismiss_toast(crate::toast::APP, "t633", cx));
    step(vcx, 80);
    assert!(present(&m, vcx, "t633"));
    // The same toast raised again: the exit stops, the spring turns round from where it is.
    toast_again(&m, vcx);
    step(vcx, 400);
    assert!(present(&m, vcx, "t633"), "the old deadline did not remove it");
    assert!(!m.update(vcx, |m, _| m.toasts.is_leaving(crate::toast::APP, "t633")));
    settle(vcx);
    assert_parked(vcx);
}

fn toast_again(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext) {
    m.update(vcx, |m, cx| {
        m.notify("t633", Notification { title: "again".into(), body: None, color: Color::Accent, progress: Progress::None, sticky: true, buttons: vec![] });
        cx.notify();
    });
    vcx.run_until_parked();
}

fn ms(vcx: &mut gpui::VisualTestContext, n: u64) {
    vcx.executor().advance_clock(Duration::from_millis(n));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn open_slash(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, open: bool) {
    vcx.update(|w, cx| {
        m.update(cx, |m, cx| {
            if open {
                m.composer.update(cx, |s, cx| s.set_value("/", w, cx));
            }
            m.ui.slash_open = open;
            cx.notify();
        });
    });
    vcx.run_until_parked();
}

fn slash(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext) -> (bool, bool, bool) {
    // (drawn, leaving, the keys see a list)
    m.update(vcx, |m, cx| (m.exits.slash.shown().is_some(), m.exits.slash.is_leaving(), !m.slash_items(cx).is_empty()))
}

fn slash_exit(cx: &mut gpui::TestAppContext, reduce: bool) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, reduce));
    let (m, vcx) = moe(cx);
    let dur = if reduce { REDUCED_FADE } else { EXIT_DURATION }.as_millis() as u64;
    open_slash(&m, vcx, true);
    settle(vcx);
    assert_eq!(slash(&m, vcx), (true, false, true), "open: drawn, live");
    open_slash(&m, vcx, false);
    assert_eq!(slash(&m, vcx), (true, true, false), "closed: still drawn, leaving, and the keys no longer see it");
    ms(vcx, dur / 2);
    assert!(slash(&m, vcx).0, "half way: still in the tree");
    ms(vcx, dur);
    assert_eq!(slash(&m, vcx), (false, false, false), "gone after the exit");
    assert_parked(vcx);
}

#[gpui::test]
fn the_slash_list_leaves_the_model_after_the_exit_duration(cx: &mut gpui::TestAppContext) {
    slash_exit(cx, false);
}

#[gpui::test]
fn the_slash_list_under_reduce_motion_waits_the_fade(cx: &mut gpui::TestAppContext) {
    slash_exit(cx, true);
}

#[gpui::test]
fn the_slash_list_opened_again_mid_exit_stays(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    open_slash(&m, vcx, true);
    settle(vcx);
    open_slash(&m, vcx, false);
    ms(vcx, 80);
    open_slash(&m, vcx, true);
    ms(vcx, 400);
    assert_eq!(slash(&m, vcx), (true, false, true), "the old deadline did not remove it");
    settle(vcx);
    assert_parked(vcx);
}

#[gpui::test]
fn the_sleep_band_leaves_after_the_exit_duration(cx: &mut gpui::TestAppContext) {
    use super::{add_session, settle as host_settle};
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "b633", "chat", "/tmp/b633");
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.limit_mode = moe_core::sleep::LimitMode::default();
            h.sleeps = moe_core::sleep::Sleeps::default();
            h.current = Some(id);
            h.sessions.iter_mut().find(|s| s.id == id).unwrap().running = true;
        });
    });
    m.update(vcx, |m, cx| m.turn_failed(id, "You've hit your usage limit", None, cx));
    host_settle(&m, vcx);
    m.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    settle(vcx);
    assert_eq!(m.update(vcx, |m, _| m.exits.sleep.shown().map(|(_, l)| l)), Some(false), "the sleep band is up");
    m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter_mut().find(|s| s.id == id).unwrap().running = false));
    m.update(vcx, |m, cx| m.wake_now(id, cx));
    host_settle(&m, vcx);
    m.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    assert_eq!(m.update(vcx, |m, _| m.exits.sleep.shown().map(|(_, l)| l)), Some(true), "woken: the band stays, leaving");
    ms(vcx, 100);
    assert!(m.update(vcx, |m, _| m.exits.sleep.shown().is_some()), "still in the tree half way");
    ms(vcx, 200);
    assert!(m.update(vcx, |m, _| m.exits.sleep.shown().is_none()), "gone after the exit duration");
    assert_parked(vcx);
}

#[gpui::test]
fn a_popover_closed_leaves_first_and_opened_again_mid_exit_stays(cx: &mut gpui::TestAppContext) {
    use crate::app::exits::Pop;
    let (m, vcx) = moe(cx);
    let state = |m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext| m.update(vcx, |m, _| m.pop_state(Pop::Ctx));
    assert_eq!(state(&m, vcx), (false, false));
    m.update(vcx, |m, cx| m.pop_set(Pop::Ctx, true, cx));
    vcx.run_until_parked();
    settle(vcx);
    assert_eq!(state(&m, vcx), (true, false));
    m.update(vcx, |m, cx| m.pop_set(Pop::Ctx, false, cx));
    vcx.run_until_parked();
    assert_eq!(state(&m, vcx), (true, true), "closed: still open for the library, leaving");
    ms(vcx, 100);
    assert_eq!(state(&m, vcx), (true, true));
    ms(vcx, 150);
    assert_eq!(state(&m, vcx), (false, false), "gone after the exit duration");
    assert_parked(vcx);
    // Back mid-exit.
    m.update(vcx, |m, cx| m.pop_set(Pop::Ctx, true, cx));
    settle(vcx);
    m.update(vcx, |m, cx| m.pop_set(Pop::Ctx, false, cx));
    vcx.run_until_parked();
    ms(vcx, 80);
    m.update(vcx, |m, cx| m.pop_set(Pop::Ctx, true, cx));
    vcx.run_until_parked();
    ms(vcx, 400);
    assert_eq!(state(&m, vcx), (true, false), "the old deadline did not close it");
}

fn tab_leaving(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext) -> Option<(bool, bool)> {
    m.update(vcx, |m, _| m.exits.tab.leaving.shown().map(|(was, l)| (was.is_board(), l)))
}

fn tab_exit(cx: &mut gpui::TestAppContext, reduce: bool) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, reduce));
    let (m, vcx) = moe(cx);
    let dur = if reduce { REDUCED_FADE } else { EXIT_DURATION }.as_millis() as u64;
    settle(vcx);
    assert_eq!(tab_leaving(&m, vcx), None);
    m.update(vcx, |m, cx| m.open_board(std::path::PathBuf::from("/m633"), cx));
    vcx.run_until_parked();
    ms(vcx, 16);
    assert_eq!(tab_leaving(&m, vcx), Some((false, true)), "the orchestrator tab is leaving under the board");
    ms(vcx, dur / 2);
    assert!(tab_leaving(&m, vcx).is_some());
    ms(vcx, dur);
    assert_eq!(tab_leaving(&m, vcx), None, "gone after the exit duration");
    settle(vcx);
    assert_parked(vcx);
}

#[gpui::test]
fn the_outgoing_tab_leaves_after_the_exit_duration(cx: &mut gpui::TestAppContext) {
    tab_exit(cx, false);
}

#[gpui::test]
fn the_outgoing_tab_under_reduce_motion_waits_the_fade(cx: &mut gpui::TestAppContext) {
    tab_exit(cx, true);
}

#[gpui::test]
fn switching_back_mid_exit_makes_the_other_tab_leave_instead(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    settle(vcx);
    m.update(vcx, |m, cx| m.open_board(std::path::PathBuf::from("/m633"), cx));
    vcx.run_until_parked();
    ms(vcx, 16);
    ms(vcx, 60);
    m.update(vcx, |m, cx| {
        m.board = None;
        cx.notify();
    });
    vcx.run_until_parked();
    ms(vcx, 16);
    assert_eq!(tab_leaving(&m, vcx), Some((true, true)), "now the board is the one leaving; the orchestrator is live again");
    ms(vcx, 400);
    assert_eq!(tab_leaving(&m, vcx), None);
    settle(vcx);
    assert_parked(vcx);
}

fn plugin_ui(tree: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "plugin_ui", "tree": tree}})
}

#[gpui::test]
fn the_agent_band_keeps_its_tree_while_it_leaves(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = super::add_session(&m, vcx, "a633", "chat", "/tmp/a633");
    m.update(vcx, |m, _| m.with_host(move |h| h.current = Some(id)));
    let tree = serde_json::json!({"type": "Box", "props": {"flexDirection": "row"}, "children": [{"type": "Text", "props": {}, "children": ["heads up"]}]});
    m.update(vcx, |m, cx| {
        m.session_mut(id).unwrap().t.apply(&plugin_ui(tree));
        cx.notify();
    });
    vcx.run_until_parked();
    settle(vcx);
    assert_eq!(m.update(vcx, |m, _| m.exits.agent.shown().map(|(_, l)| l)), Some(false));
    m.update(vcx, |m, cx| {
        m.session_mut(id).unwrap().t.apply(&plugin_ui(serde_json::Value::Null));
        cx.notify();
    });
    vcx.run_until_parked();
    assert!(m.update(vcx, |m, _| m.session_mut(id).unwrap().t.above_prompt.is_none()), "the model dropped it");
    assert_eq!(m.update(vcx, |m, _| m.exits.agent.shown().map(|(_, l)| l)), Some(true), "the band still draws, leaving");
    ms(vcx, 300);
    assert!(m.update(vcx, |m, _| m.exits.agent.shown().is_none()));
    assert_parked(vcx);
}
