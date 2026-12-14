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
