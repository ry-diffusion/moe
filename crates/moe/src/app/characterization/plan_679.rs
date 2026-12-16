//! Card #679 (A-4): the agent's plan is a quiet strip: the current step, the done/total count and a thin bar (a soft band moves along it
//! while the agent works, and holds still under Reduce motion). Render tests with 0, some and all steps done, in light and dark.

use std::time::Duration;

use gpui::{Entity, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::{Item, Level, Step, StepStatus};
use moe_host::session::Session;

use super::{moe, settle};
use crate::app::Moe;

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn steps(done: usize) -> Vec<Step> {
    (0..5)
        .map(|n| Step { content: format!("Step {n}"), status: if n < done { StepStatus::Done } else if n == done { StepStatus::Running } else { StepStatus::Pending } })
        .collect()
}

fn setup(cx: &mut gpui::TestAppContext, done: usize, running: bool, reduce: bool, dark: bool) -> (Entity<Moe>, &mut VisualTestContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, reduce));
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| m.set_tab(moe_ui::tab::MainTab::Code, cx));
    settle(&m, vcx);
    vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
    let id = m.update(vcx, |m, _| {
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/r679".into(), Level::default());
        s.key = format!("r679-{id}");
        s.transcript_loaded = true;
        s.running = running;
        s.t.push_user("go".into(), vec![]);
        s.t.items.push(Item::Plan(steps(done)));
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        id
    });
    m.update(vcx, |m, cx| {
        m.refresh_snapshot(cx);
        cx.notify();
    });
    settle(&m, vcx);
    let skey = m.update(vcx, |m, _| m.sessions().get(id).map(|s| s.key().to_string())).expect("the session is there");
    for _ in 0..60 {
        super::sync_mirror_of(&m, vcx, &[skey.as_str()]);
        frame(vcx);
        if vcx.debug_bounds("plan-strip").is_some() {
            break;
        }
        settle(&m, vcx);
    }
    super::settle_layout(vcx, &["plan-strip", "plan-track", "plan-fill"]);
    (m, vcx)
}

fn fill_ratio(vcx: &mut VisualTestContext) -> f32 {
    let track = vcx.debug_bounds("plan-track").expect("the track is drawn");
    let fill = vcx.debug_bounds("plan-fill").expect("the fill is drawn");
    fill.size.width.as_f32() / track.size.width.as_f32()
}

#[gpui::test]
fn zero_some_and_all_steps_done_light_and_dark(cx: &mut gpui::TestAppContext) {
    for dark in [false, true] {
        for (done, want) in [(0usize, 0.0f32), (2, 0.4), (5, 1.0)] {
            let (_m, vcx) = setup(cx, done, false, true, dark);
            let strip = vcx.debug_bounds("plan-strip").expect("the strip is drawn");
            assert!(strip.size.height.as_f32() < 48., "a quiet strip, not a card: {:?} (done {done}, dark {dark})", strip.size);
            let r = fill_ratio(vcx);
            assert!((r - want).abs() < 0.02, "done {done} dark {dark}: the bar is {r}, want {want}");
            assert!(vcx.debug_bounds("plan-count").is_some());
        }
    }
}

#[gpui::test]
fn the_band_moves_only_while_the_agent_works_and_never_under_reduce_motion(cx: &mut gpui::TestAppContext) {
    let (_m, vcx) = setup(cx, 2, true, false, false);
    assert!(vcx.debug_bounds("plan-band").is_some(), "a running plan carries the moving band");
    let (_m, vcx) = setup(cx, 2, false, false, false);
    assert!(vcx.debug_bounds("plan-band").is_none(), "an idle plan has none");
    let (_m, vcx) = setup(cx, 2, true, true, false);
    assert!(vcx.debug_bounds("plan-band").is_none(), "Reduce motion: the bar holds still");
    let a = fill_ratio(vcx);
    for _ in 0..10 {
        frame(vcx);
    }
    assert_eq!(a, fill_ratio(vcx), "and does not move");
}

#[test]
fn the_strip_names_the_running_step_then_the_next_then_the_last() {
    use moe_ui::items::plan_current;
    assert_eq!(plan_current(&steps(2)), Some(2));
    let mut s = steps(2);
    s[2].status = StepStatus::Pending;
    assert_eq!(plan_current(&s), Some(2));
    assert_eq!(plan_current(&steps(5)), Some(4));
    assert_eq!(plan_current(&[]), None);
}
