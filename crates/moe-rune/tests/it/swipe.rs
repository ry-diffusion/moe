//! Going back with two fingers (MOE-1275), and the places of a phone (MOE-1278).

use moe_rune::app::{State, app};
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::settings::{Page, form};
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

/// To the issues of a project, as a person goes there on a phone.
fn to_issues(rt: &mut Runtime<State>) {
    for key in [
        "nav-projects",
        "projects-one-/exemplo/proj-a",
        "projects-issues",
    ] {
        rt.click(key);
        run(rt, 0.8);
    }
}

/// The first conversation of the project that is open.
fn talk(rt: &mut Runtime<State>) {
    let all = rt.elements();
    let of = |e: &rune::ElementInfo| {
        let key = e
            .key
            .as_deref()
            .filter(|k| k.starts_with("projects-talk-"))?;
        (!e.exiting).then(|| key.to_string())
    };
    let first = all.iter().find_map(of).expect("it has one");
    rt.click(&first);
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

/// Card MOE-1342: with the search as the only way, nobody found the conversations on a phone.
#[test]
fn a_phone_goes_from_the_projects_to_one_and_from_it_to_all_it_has() {
    let mut rt = opened((390.0, 844.0));
    assert!(there(&rt, "home") && there(&rt, "nav-bar") && !there(&rt, "sidebar"));
    rt.click("nav-projects");
    run(&mut rt, 0.8);
    assert!(there(&rt, "projects") && there(&rt, "nav-bar") && !there(&rt, "nav-up"));
    rt.click("projects-one-/exemplo/proj-a");
    run(&mut rt, 0.8);
    assert!(there(&rt, "project") && there(&rt, "nav-bar") && there(&rt, "nav-up"));
    for (way, page) in [
        ("projects-issues", "board"),
        ("projects-docs", "files"),
        ("projects-views", "views"),
        ("projects-settings", "set-nav"),
        ("projects-talk", "conversation"),
    ] {
        if way == "projects-talk" {
            talk(&mut rt);
        } else {
            rt.click(way);
        }
        run(&mut rt, 0.8);
        assert!(there(&rt, page) && !there(&rt, "nav-bar"), "{way}");
        // The menu of the settings has a way back of its own.
        let menu = there(&rt, "project-back");
        rt.click(if menu { "project-back" } else { "nav-up" });
        run(&mut rt, 0.8);
        assert!(there(&rt, "project"), "{way}: and back to the project");
    }
    // One of the Views is over the list of them, and that one over the project.
    for (press, page) in [
        ("projects-views", "views-list"),
        ("view-1", "view-screen"),
        ("nav-up", "views-list"),
        ("nav-up", "project"),
        ("projects-results", "results-list"),
        ("view-saved-1", "view-saved-page"),
        ("nav-up", "results-list"),
        ("nav-up", "project"),
    ] {
        rt.click(press);
        run(&mut rt, 0.8);
        assert!(there(&rt, page), "{press}: no {page}");
    }
    rt.click("nav-up");
    run(&mut rt, 0.8);
    assert!(there(&rt, "projects") && !there(&rt, "project"));
    rt.click("nav-home");
    run(&mut rt, 0.8);
    assert!(there(&rt, "home"));
}

#[test]
fn an_issue_on_a_phone_goes_back_to_the_issues() {
    let mut rt = opened((390.0, 844.0));
    to_issues(&mut rt);
    rt.click("card-at-14");
    run(&mut rt, 0.8);
    assert!(there(&rt, "card") && !there(&rt, "nav-bar"));
    rt.click("nav-up");
    run(&mut rt, 0.8);
    assert!(there(&rt, "board") && !there(&rt, "card"));
}

/// An installed page on an iPhone lacks as much height as its clock takes. Taken for a keyboard, it hid the bar of the places and left a strip
/// at the foot (2026-12-26).
#[test]
fn a_page_of_a_phone_is_the_whole_screen_and_a_strip_is_no_keyboard() {
    let mut rt = opened((402.0, 874.0));
    rt.set_safe_area([62.0, 0.0, 34.0, 0.0]);
    rt.set_keyboard_inset(62.0);
    run(&mut rt, 0.5);
    let rect = |rt: &Runtime<State>, key: &str| {
        let all = rt.elements();
        let it = all
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key));
        it.map(|e| e.rect).expect("it is there")
    };
    assert!(there(&rt, "nav-bar"), "the places are at hand");
    let bar = rect(&rt, "nav-bar");
    assert!(
        (bar[1] + bar[3] - 874.0).abs() < 1.0,
        "{bar:?}: at the edge"
    );
    let place = rect(&rt, "nav-projects");
    assert!(
        (place[1] + place[3] - (874.0 - 21.0)).abs() < 1.0,
        "{place:?}: close over the line of the iPhone"
    );
    assert!(
        rect(&rt, "sheet")[1].abs() < 1.0,
        "and the page at the other"
    );
    for key in ["nav-projects", "projects-one-/exemplo/proj-a"] {
        rt.click(key);
        run(&mut rt, 0.8);
    }
    talk(&mut rt);
    run(&mut rt, 1.0);
    assert!(rect(&rt, "bar-name")[1] >= 62.0, "not under the clock");
    let foot = rect(&rt, "composer");
    assert!(foot[1] + foot[3] <= 874.0 - 34.0 + 1.0, "{foot:?}");
}

/// Card MOE-1367, with the numbers of the phone it was seen on.
#[test]
fn over_the_keyboard_of_an_iphone_the_page_ends_just_over_its_bar() {
    for (air, end) in [(0.0, 476.0), (moe_kit::KEYBOARD_AIR, 502.0)] {
        let mut state = window(vec![TestHost::new(Scenario::Board).named("Exemplo")]);
        state.keyboard_air = air;
        let mut rt = app(state).headless_runtime((420.0, 912.0), Env::new(true, 1.0));
        rt.set_safe_area([68.0, 0.0, 34.0, 0.0]);
        run(&mut rt, 0.5);
        for key in ["nav-projects", "projects-one-/exemplo/proj-a"] {
            rt.click(key);
            run(&mut rt, 0.8);
        }
        talk(&mut rt);
        rt.set_keyboard_inset(436.0);
        run(&mut rt, 1.0);
        let all = rt.elements();
        let last = all
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("composer-under"))
            .expect("the row under the box");
        let foot = last.rect[1] + last.rect[3];
        assert!((foot - end).abs() < 1.0, "{foot}, not {end}");
        rt.set_keyboard_inset(0.0);
        run(&mut rt, 1.0);
        let all = rt.elements();
        let last = all
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("composer-under"));
        assert!(
            last.expect("it is there").rect[1] > 700.0,
            "at the foot again"
        );
    }
}

/// Card MOE-1360: the list of the settings had the colour of the window's frame, and what is under it the colour of a page.
#[test]
fn the_settings_of_a_phone_are_of_one_colour_down_to_the_edge() {
    for dark in [true, false] {
        let state = window(vec![TestHost::new(Scenario::Board).named("Exemplo")]);
        let mut rt = app(state).headless_runtime((402.0, 874.0), Env::new(dark, 1.0));
        rt.set_safe_area([62.0, 0.0, 34.0, 0.0]);
        run(&mut rt, 0.5);
        rt.update(|s, tx| form::open(s, tx.clock(), Some(Page::General)));
        run(&mut rt, 0.8);
        assert!(there(&rt, "set-nav") && !there(&rt, "nav-bar"));
        // The last thing with a colour of its own at the left edge, where nothing is written.
        let ground = |y: f32| {
            let all = rt.elements().into_iter().filter(|e| {
                let [x, top, w, h] = e.rect;
                !e.exiting && x <= 1.0 && x + w > 1.0 && top <= y && top + h > y
            });
            let mut solid = all.filter_map(|e| e.effective_fill.filter(|f| f.a == 1.0));
            solid.next_back().expect("a ground")
        };
        assert_eq!(ground(500.0), ground(872.0), "dark {dark}: a strip");
    }
}

#[test]
fn a_finger_from_the_side_of_a_phone_goes_back() {
    let mut rt = opened((390.0, 844.0));
    to_issues(&mut rt);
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
    to_issues(&mut rt);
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
    rt.click("nav-up");
    run(&mut rt, 0.8);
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
    to_issues(&mut rt);
    rt.click("card-at-14");
    run(&mut rt, 0.8);
    assert_eq!(rt.take_history_requests().len(), 4);
    rt.notify_popstate("https://moe.example/#3");
    run(&mut rt, 0.8);
    assert!(there(&rt, "board") && !there(&rt, "card"));
    // The arrow leaves the entry too.
    rt.click("card-at-14");
    run(&mut rt, 0.8);
    rt.click("nav-up");
    run(&mut rt, 0.8);
    assert_eq!(rt.take_history_requests().len(), 1);
    assert_eq!(rt.take_history_back_requests(), 1);
    rt.notify_popstate("https://moe.example/#3");
    run(&mut rt, 0.8);
    assert!(there(&rt, "board"), "that was the arrow's own");
    rt.notify_popstate("https://moe.example/");
    run(&mut rt, 0.8);
    assert!(there(&rt, "home"));
    assert!(rt.take_history_requests().is_empty() && rt.take_history_back_requests() == 0);
}

#[test]
fn with_no_project_a_phone_says_so_in_the_projects() {
    let state = window(vec![TestHost::new(Scenario::Empty).named("Exemplo")]);
    let mut rt = app(state).headless_runtime((390.0, 844.0), Env::new(true, 1.0));
    run(&mut rt, 0.8);
    rt.click("nav-projects");
    run(&mut rt, 0.8);
    assert!(there(&rt, "projects") && there(&rt, "nav-bar"));
}

/// An iPhone does not make the page smaller for its keyboard, it says how much it covers: all there is stands over it.
#[test]
fn the_keyboard_of_a_phone_or_a_tablet_covers_nothing() {
    for size in [(390.0, 844.0), (1024.0, 1366.0)] {
        let mut rt = opened(size);
        if there(&rt, "nav-projects") {
            for key in ["nav-projects", "projects-one-/exemplo/proj-a"] {
                rt.click(key);
                run(&mut rt, 0.8);
            }
            talk(&mut rt);
        } else {
            rt.click("session-s1");
        }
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
