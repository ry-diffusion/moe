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
