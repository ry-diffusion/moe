//! What is drawn again, and what is not, with 500 sessions in 20 projects.

use std::cell::Cell;

use rune::{Env, Runtime};

use crate::app::{State, app};
use crate::fixture::{Scenario, TestHost, session, window};

thread_local! {
    /// How many rows were drawn.
    pub static BUILT: Cell<usize> = const { Cell::new(0) };
}

const FRAME: f64 = 1.0 / 60.0;

fn open(host: &TestHost) -> Runtime<State> {
    let state = window(vec![host.named("a")]);
    app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0))
}

fn run(rt: &mut Runtime<State>, frames: usize) -> usize {
    BUILT.set(0);
    for _ in 0..frames {
        rt.frame(FRAME);
    }
    BUILT.get()
}

#[test]
fn only_the_rows_that_change_are_drawn_again() {
    let host = TestHost::new(Scenario::Many);
    let mut rt = open(&host);
    let first = run(&mut rt, 60);
    assert!((10..80).contains(&first), "{first} rows for one screen");
    assert_eq!(run(&mut rt, 60), 0, "a still list");
    // A session far from what is on screen.
    let mut far = session(499);
    far.title = "Outro nome".into();
    host.emit(moe_proto::Event::SessionUpserted { session: far });
    assert_eq!(run(&mut rt, 30), 0, "a change out of sight");
    let mut near = session(0);
    near.cwd = "/exemplo/proj-00".into();
    near.title = "Outro nome".into();
    host.emit(moe_proto::Event::SessionUpserted { session: near });
    let one = run(&mut rt, 30);
    assert!((1..=2).contains(&one), "{one} rows for one change");
    // Scrolling draws each row that comes in, once.
    let rows = rt.state.model.rows.len();
    rt.wheel(150.0, 400.0, -600.0);
    let scrolled = run(&mut rt, 120);
    assert!((5..60).contains(&scrolled), "{scrolled} of {rows} rows");
}

/// The whole list of the made-up data, tall enough for every row of it.
fn tall(reduce_motion: bool) -> Runtime<State> {
    let host = TestHost::new(Scenario::Ready);
    let mut state = window(vec![host.named("a")]);
    state.reduce_motion = reduce_motion;
    let mut rt = app(state).headless_runtime((1200.0, 2400.0), Env::new(false, 1.0));
    run(&mut rt, 90);
    rt
}

fn breathing(rt: &Runtime<State>) -> usize {
    let all = rt.elements().into_iter();
    all.filter(|e| !e.exiting && e.loop_phase.is_some()).count()
}

#[test]
fn the_dots_of_what_is_at_work_breathe_and_hold_still_with_reduce_motion() {
    assert!(breathing(&tall(false)) > 0);
    assert_eq!(breathing(&tall(true)), 0);
}

/// The times the rows say grow old by themselves: with nothing happening the list is looked at again after half a minute.
#[test]
fn the_times_of_the_rows_are_said_again_every_half_minute() {
    let mut rt = tall(true);
    let before = rt.state.model.rows_rev;
    run(&mut rt, 20 * 60);
    assert_eq!(rt.state.model.rows_rev, before, "before its time");
    run(&mut rt, 15 * 60);
    assert_ne!(rt.state.model.rows_rev, before);
}

/// Card MOE-1179: what the Host says of a session, a project and the person is on the screen.
#[test]
fn the_rows_say_the_time_the_limit_the_model_the_failure_and_the_name() {
    let rt = tall(false);
    let said = |words: &str| {
        rt.elements().iter().any(|e| {
            e.text.as_deref() == Some(words)
                || e.label.as_deref().is_some_and(|l| l.contains(words))
        })
    };
    let limit = rt.state.model.listed()[5]
        .place
        .as_ref()
        .and_then(|p| p.asleep_until)
        .expect("made-up data");
    for words in [
        "2m",
        "18m",
        "Sonnet 5",
        "Convidado",
        &moe_core::sleep::clock(limit, None),
    ] {
        assert!(said(words), "{words} is not on the screen");
    }
    let failed = rt.state.i18n.t("rune-failed-mark");
    assert!(said(&failed), "no row says that it failed");
    assert!(
        rt.state.model.logos.values().any(|l| l.shown().is_some()),
        "the logo of the first project did not come"
    );
}

/// The task `nextest` with `--run-ignored only -E 'test(measure_the_sidebar)' --no-capture`.
#[test]
#[ignore = "a measurement, not a check"]
fn measure_the_sidebar_with_500_sessions() {
    let mut rt = open(&TestHost::new(Scenario::Many));
    run(&mut rt, 60);
    BUILT.set(0);
    let mut frames = Vec::new();
    for i in 0..600 {
        rt.wheel(150.0, 400.0, if i < 300 { -120.0 } else { 120.0 });
        let start = std::time::Instant::now();
        rt.frame(1.0 / 120.0);
        frames.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    frames.sort_by(f64::total_cmp);
    let at = |p: f64| frames[((frames.len() - 1) as f64 * p) as usize];
    println!(
        "{} rows; frame ms: half {:.2}, 95% {:.2}, 99% {:.2}, worst {:.2}; rows drawn {}",
        rt.state.model.rows.len(),
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0),
        BUILT.get()
    );
}
