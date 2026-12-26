//! Going back with two fingers (MOE-1275), and the places of a phone (MOE-1278).

use moe_rune::app::{State, app};
use moe_rune::fixture::{Scenario, TestHost, window};
use rune::{Env, GesturePhase, Runtime, TouchPhase, WheelEvent};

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
    assert!(there(&rt, "home") && there(&rt, "nav-bar") && !there(&rt, "sidebar"));
    rt.click("nav-issues");
    run(&mut rt, 0.8);
    assert!(there(&rt, "board") && there(&rt, "nav-bar"));
    rt.click("card-at-14");
    run(&mut rt, 0.8);
    assert!(there(&rt, "card") && !there(&rt, "nav-bar"));
    rt.click("nav-up");
    run(&mut rt, 0.8);
    assert!(there(&rt, "board") && !there(&rt, "card"));
    // The conversations of the projects are from Home: the bar goes to the Hub (ADR 0198).
    rt.click("nav-home");
    run(&mut rt, 0.8);
    rt.click("home-list");
    run(&mut rt, 0.8);
    assert!(there(&rt, "sidebar") && there(&rt, "nav-bar"));
    rt.click("nav-home");
    run(&mut rt, 0.8);
    assert!(there(&rt, "home"));
}

#[test]
fn a_finger_from_the_side_of_a_phone_goes_back() {
    let mut rt = opened((390.0, 844.0));
    rt.click("nav-issues");
    run(&mut rt, 0.8);
    rt.click("card-at-14");
    run(&mut rt, 0.8);
    let mut at = 0.0;
    let mut finger = |from: f32, far: f32| {
        at += 1.0;
        rt.touch(1, TouchPhase::Started, from, 400.0, at);
        for n in 1..=10_u8 {
            let x = from + far * f32::from(n) / 10.0;
            rt.touch(1, TouchPhase::Moved, x, 400.0, at + f64::from(n) * FRAME);
            rt.frame(FRAME);
        }
        rt.touch(1, TouchPhase::Ended, from + far, 400.0, at + 0.5);
        run(&mut rt, 0.8);
        assert!(rt.state.swipe.page.is_at_rest());
        there(&rt, "card")
    };
    assert!(finger(5.0, 50.0), "it was not far enough");
    assert!(finger(200.0, 150.0), "it was not from the side");
    assert!(!finger(5.0, 150.0));
    assert!(there(&rt, "board") && !there(&rt, "beneath"));
}

#[test]
fn what_a_finger_goes_back_to_shows_under_the_page_and_takes_its_place_where_it_is() {
    let mut rt = opened((390.0, 844.0));
    rt.click("nav-issues");
    run(&mut rt, 0.8);
    rt.click("card-at-14");
    run(&mut rt, 0.8);
    assert!(!there(&rt, "board"));
    rt.touch(1, TouchPhase::Started, 5.0, 400.0, 1.0);
    for n in 1..=12_u8 {
        let x = 5.0 + 20.0 * f32::from(n);
        rt.touch(1, TouchPhase::Moved, x, 400.0, 1.0 + f64::from(n) * FRAME);
        rt.frame(FRAME);
    }
    assert!(there(&rt, "card") && there(&rt, "beneath") && there(&rt, "board"));
    rt.touch(1, TouchPhase::Ended, 245.0, 400.0, 1.5);
    run(&mut rt, 0.1);
    assert!(there(&rt, "card"), "it is still on its way out");
    run(&mut rt, 0.4);
    assert!(!there(&rt, "card") && !there(&rt, "beneath") && there(&rt, "board"));
    // One that has nothing of a place under it leaves too.
    rt.click("nav-home");
    run(&mut rt, 0.8);
    rt.touch(1, TouchPhase::Started, 5.0, 400.0, 9.0);
    rt.touch(1, TouchPhase::Moved, 90.0, 400.0, 9.1);
    run(&mut rt, 0.1);
    assert!(!there(&rt, "beneath"), "there is nothing before the start");
    rt.touch(1, TouchPhase::Ended, 90.0, 400.0, 9.2);
}

#[test]
fn the_back_of_the_browser_is_ours_until_the_start() {
    let mut rt = opened((390.0, 844.0));
    assert!(
        rt.take_history_requests().is_empty(),
        "nothing to leave at the start"
    );
    rt.click("nav-issues");
    run(&mut rt, 0.8);
    rt.click("card-at-14");
    run(&mut rt, 0.8);
    assert_eq!(rt.take_history_requests().len(), 2);
    rt.notify_popstate("https://moe.example/#1");
    run(&mut rt, 0.8);
    assert!(there(&rt, "board") && !there(&rt, "card"));
    // The arrow leaves the entry too.
    rt.click("card-at-14");
    run(&mut rt, 0.8);
    rt.click("nav-up");
    run(&mut rt, 0.8);
    assert_eq!(rt.take_history_requests().len(), 1);
    assert_eq!(rt.take_history_back_requests(), 1);
    rt.notify_popstate("https://moe.example/#1");
    run(&mut rt, 0.8);
    assert!(there(&rt, "board"), "that was the arrow's own");
    rt.notify_popstate("https://moe.example/");
    run(&mut rt, 0.8);
    assert!(there(&rt, "home"));
    assert!(rt.take_history_requests().is_empty() && rt.take_history_back_requests() == 0);
}

#[test]
fn with_no_project_a_phone_has_no_way_to_the_issues_of_one() {
    let state = window(vec![TestHost::new(Scenario::Empty).named("Exemplo")]);
    let mut rt = app(state).headless_runtime((390.0, 844.0), Env::new(true, 1.0));
    run(&mut rt, 0.8);
    assert!(there(&rt, "nav-bar") && there(&rt, "nav-hub") && !there(&rt, "nav-issues"));
}

/// An iPhone does not make the page smaller for its keyboard, it says how much it covers: all there is stands over it.
#[test]
fn the_keyboard_of_a_phone_or_a_tablet_covers_nothing() {
    for size in [(390.0, 844.0), (1024.0, 1366.0)] {
        let mut rt = opened(size);
        if there(&rt, "home-list") && !there(&rt, "session-s1") {
            rt.click("home-list");
            run(&mut rt, 0.8);
        }
        rt.click("session-s1");
        run(&mut rt, 1.0);
        let foot = |rt: &Runtime<State>| {
            let all = rt.elements();
            let it = all
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("composer"));
            it.map(|e| e.rect[1] + e.rect[3])
                .expect("the box to write in")
        };
        let before = foot(&rt);
        rt.set_keyboard_inset(336.0);
        run(&mut rt, 1.0);
        assert!(
            foot(&rt) <= size.1 - 336.0,
            "{size:?}: it ends at {}, under the keyboard",
            foot(&rt)
        );
        rt.set_keyboard_inset(0.0);
        run(&mut rt, 1.0);
        assert!(
            (foot(&rt) - before).abs() < 1.0,
            "{size:?}: and it is back where it was"
        );
    }
}
