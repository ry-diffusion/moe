//! Going back with two fingers (MOE-1275), and the places of a phone (MOE-1278).

use moe_rune::app::{State, app};
use moe_rune::fixture::{Scenario, TestHost, window};
use rune::{Env, GesturePhase, Runtime, WheelEvent};

const FRAME: f64 = 1.0 / 60.0;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn opened(size: (f32, f32)) -> Runtime<State> {
    let state = window(vec![TestHost::new(Scenario::Board).named("Exemplo")]);
    let mut rt = app(state).headless_runtime(size, Env::new(true, 1.0));
    run(&mut rt, 0.5);
    rt
}

fn there(rt: &Runtime<State>, key: &str) -> bool {
    let all = rt.elements();
    all.iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// Two fingers at the middle of the page: down, `steps` of this much, and up.
fn fingers(rt: &mut Runtime<State>, steps: usize, (dx, dy): (f32, f32)) {
    let ev = |phase, dx, dy| {
        let mut ev = WheelEvent::default();
        (ev.dx, ev.dy, ev.x, ev.y) = (dx, dy, 800.0, 500.0);
        (ev.phase, ev.precise) = (phase, true);
        ev
    };
    rt.wheel_event(ev(GesturePhase::Began, 0.0, 0.0));
    for _ in 0..steps {
        rt.wheel_event(ev(GesturePhase::Moved, dx, dy));
        rt.frame(FRAME);
    }
    rt.wheel_event(ev(GesturePhase::Ended, 0.0, 0.0));
    run(rt, 1.0);
}

#[test]
fn two_fingers_go_back_and_letting_go_early_stays() {
    let mut rt = opened((1200.0, 800.0));
    rt.click("rail-/exemplo/proj-a");
    run(&mut rt, 0.5);
    rt.click("go-inbox");
    run(&mut rt, 0.5);
    assert!(rt.state.inbox);
    fingers(&mut rt, 4, (10.0, 0.0));
    assert!(rt.state.inbox, "it was not far enough");
    assert!(rt.state.swipe.page.is_at_rest(), "it is back in its place");
    fingers(&mut rt, 20, (2.0, 10.0));
    assert!(rt.state.inbox, "that was to scroll");
    fingers(&mut rt, 15, (10.0, 0.0));
    assert!(!rt.state.inbox);
    assert!(!rt.state.swipe.armed && rt.state.swipe.page.is_at_rest());
}

#[test]
fn a_phone_goes_to_its_places_and_an_arrow_leaves_what_is_inside_of_one() {
    let mut rt = opened((390.0, 844.0));
    assert!(there(&rt, "hub") && there(&rt, "nav-bar") && !there(&rt, "sidebar"));
    rt.click("nav-issues");
    run(&mut rt, 0.8);
    assert!(there(&rt, "board") && there(&rt, "nav-bar"));
    rt.click("card-at-12");
    run(&mut rt, 0.8);
    assert!(there(&rt, "card") && !there(&rt, "nav-bar"));
    rt.click("nav-up");
    run(&mut rt, 0.8);
    assert!(there(&rt, "board") && !there(&rt, "card"));
    rt.click("nav-talks");
    run(&mut rt, 0.8);
    assert!(there(&rt, "sidebar") && there(&rt, "nav-bar"));
    rt.click("nav-hub");
    run(&mut rt, 0.8);
    assert!(there(&rt, "hub"));
}
