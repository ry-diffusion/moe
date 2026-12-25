//! The cap on frames (MOE-1253) is for what moves with nobody touching it. These drive the rules a Mac paces frames by, with the rates the
//! window asks for; a window without a screen paces nothing, so there is nothing to see there.

use std::time::{Duration, Instant};

use moe_rune::app::{app, paced};
use moe_rune::fixture::window;
use rune_present::pacing::display_link::DisplayLinkCore;

/// A screen of 120 frames a second.
const SCREEN: f64 = 120.0;

fn hz(rate: f64) -> Duration {
    Duration::from_secs_f64(1.0 / rate)
}

/// The pacing of a window that asked for these caps.
fn link(ambient: Option<Duration>, unfocused: Option<Duration>) -> DisplayLinkCore {
    let mut link = DisplayLinkCore::new(hz(SCREEN));
    link.set_ambient_period(ambient);
    link.set_unfocused_period(unfocused);
    link
}

#[track_caller]
fn runs_at(link: &DisplayLinkCore, at: Instant, rate: f64) {
    let got = 1.0 / link.frame_period_at(at).as_secs_f64();
    assert!(
        (got - rate).abs() < 0.5,
        "{got} frames a second, not {rate}"
    );
}

#[test]
fn what_nobody_touches_is_capped_and_what_the_person_moves_is_not() {
    let window = app(window(Vec::new()));
    let mut link = link(window.ambient_period, window.unfocused_period);
    let start = Instant::now();
    let after = |ms: u64| start + Duration::from_millis(ms);
    // A reply arriving, the list following it, a dot that breathes.
    runs_at(&link, start, 60.0);
    // A click and the transition it starts.
    link.note_input(after(1000));
    runs_at(&link, after(1000), SCREEN);
    runs_at(&link, after(1500), SCREEN);
    runs_at(&link, after(4000), 60.0);
    // Scrolling, dragging and typing keep sending input.
    for ms in (5000..9000).step_by(100) {
        link.note_input(after(ms));
        runs_at(&link, after(ms + 90), SCREEN);
    }
    // Another window has the keyboard: less, until the pointer scrolls here.
    link.set_focused(false);
    runs_at(&link, after(9100), 15.0);
    link.note_input(after(9200));
    runs_at(&link, after(9200), SCREEN);
}

#[test]
fn another_rate_can_be_asked_for_and_zero_is_the_screens() {
    let at = Instant::now();
    for (asked, focused, unfocused) in [
        (Some("30"), 30.0, 15.0),
        (Some("10"), 10.0, 10.0),
        (Some("0"), SCREEN, SCREEN),
        (Some("no number"), 60.0, 15.0),
    ] {
        let window = paced(app(window(Vec::new())), asked);
        let mut link = link(window.ambient_period, window.unfocused_period);
        runs_at(&link, at, focused);
        link.set_focused(false);
        runs_at(&link, at, unfocused);
    }
}
