//! Card #772: "o aplicativo não tá rodando a 60 fps liso". The scenes of the card drawn by the real `Moe` with animations ON, each frame
//! timed (render + layout + prepaint + paint on the CPU, test platform; the GPU and the compositor's blur are not in it):
//!
//! `cargo test -p moe perf_772_scenes -- --ignored --nocapture` (and the same with `--release`) prints mean / p95 / frames over 16.7 ms
//! and renders per virtual second for: a long chat scrolled, the sidebar opened and closed, a running session (the "Outbranching…"
//! shimmer and the spinner), the progress chip ("CI running"), the Orchestrator ⇄ Board switch, and glass on / off.
//!
//! The regression tests (they run in the gate) count how many times the window renders per second: an idle app renders only for the
//! composer's caret blink (2 a second); a running one renders only at its animations' own step rate.

use std::time::{Duration, Instant};

use gpui::{Entity, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::session::Session;
use moe_ui::perf::{Summary, summarize};

use super::{moe, settle};
use crate::app::Moe;

const WIN: (f32, f32) = (1400., 900.);

fn frame(vcx: &mut VisualTestContext, ms: u64) -> Duration {
    frame_with(vcx, ms, |_| ())
}

/// One frame of `ms` of virtual time; `input` runs inside the clock because an event draws the window too in the test platform.
fn frame_with(vcx: &mut VisualTestContext, ms: u64, input: impl FnOnce(&mut VisualTestContext)) -> Duration {
    // Advancing the clock wakes the animations' timers, which dirty the window: it is drawn in the calls below, so the stopwatch is
    // already running (render + layout + prepaint + paint).
    let t = Instant::now();
    vcx.executor().advance_clock(Duration::from_millis(ms));
    input(vcx);
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
    t.elapsed()
}

fn renders(m: &Entity<Moe>, vcx: &mut VisualTestContext) -> u64 {
    m.update(vcx, |m, _| m.ui.frame_stats.renders())
}

fn tool(i: usize) -> serde_json::Value {
    serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call", "toolCallId": format!("t{i}"), "title": "Edit", "kind": "edit", "status": "completed", "content": [{"type": "diff", "path": format!("/w/f{}.rs", i % 40), "oldText": "a", "newText": "b"}]}})
}

/// A session on screen with `turns` turns (a question, an answer of a few lines, an edit) in a window of [`WIN`], animations on.
fn scene(cx: &mut gpui::TestAppContext, turns: usize, running: bool) -> (Entity<Moe>, &mut VisualTestContext, u64) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, false));
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| m.set_tab(moe_ui::tab::MainTab::Code, cx));
    settle(&m, vcx);
    vcx.simulate_resize(gpui::size(gpui::px(WIN.0), gpui::px(WIN.1)));
    let id = m.update(vcx, |m, _| {
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/proj-a".into(), Level::default());
        s.key = format!("p772-{id}");
        s.transcript_loaded = true;
        s.running = running;
        for i in 0..turns {
            s.t.push_user(format!("pergunta {i}"), vec![]);
            s.t.items.push(Item::Agent { text: format!("resposta {i}: {}\n\n- um\n- dois\n\n`código` e **negrito**", "palavra ".repeat(40)), images: vec![] });
            s.t.apply(&tool(i));
        }
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        id
    });
    m.update(vcx, |m, cx| {
        m.refresh_snapshot(cx);
        cx.notify();
    });
    settle(&m, vcx);
    let key = m.update(vcx, |m, _| m.sessions().get(id).map(|s| s.key().to_string())).expect("the session is there");
    for _ in 0..8 {
        super::sync_mirror_of(&m, vcx, &[key.as_str()]);
        frame(vcx, 16);
        settle(&m, vcx);
    }
    // The startup screen holds for 900 ms of real time (`pump_plugins`): wait it out, it is not the steady state.
    for _ in 0..100 {
        if !m.update(vcx, |m, _| m.booting) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        frame(vcx, 300);
    }
    // Let the entrance animations finish: what follows is the steady state.
    for _ in 0..40 {
        frame(vcx, 16);
    }
    (m, vcx, id)
}

fn report(name: &str, times: &[Duration], renders: u64, seconds: f64) {
    let Summary { frames, mean_ms, p95_ms, max_ms, over_budget } = summarize(times);
    println!("perf_772 | {name:<34} | frames {frames:>3} | mean {mean_ms:>7.2} ms | p95 {p95_ms:>7.2} ms | max {max_ms:>7.2} ms | >16.7ms {over_budget:>3} | renders/s {:>5.1}", renders as f64 / seconds);
}

#[gpui::test]
#[ignore = "a measurement, not a check: cargo test -p moe perf_772_scenes -- --ignored --nocapture [--release]"]
fn perf_772_scenes(cx: &mut gpui::TestAppContext) {
    println!("perf_772 | profile: {}", if cfg!(debug_assertions) { "debug" } else { "release" });
    let (m, vcx, _) = scene(cx, 400, false);

    // Idle: nothing running, nothing moving.
    let r0 = renders(&m, vcx);
    let t: Vec<_> = (0..120).map(|_| frame(vcx, 16)).collect();
    report("idle, long chat (2 s)", &t, renders(&m, vcx) - r0, 2.);

    // Scroll the long chat: a wheel tick of 40 px per frame, up then down.
    let at = gpui::point(gpui::px(800.), gpui::px(300.));
    for (name, glass) in [("scroll long chat, glass off", false), ("scroll long chat, glass on", true)] {
        m.update(vcx, |_, cx| moe_ui::theme::Glass::set(cx, glass));
        let r0 = renders(&m, vcx);
        let mut t = vec![];
        for i in 0..120 {
            let dy = if (i / 40) % 2 == 0 { 40. } else { -40. };
            t.push(frame_with(vcx, 16, |vcx| vcx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(dy))), ..Default::default() })));
        }
        report(name, &t, renders(&m, vcx) - r0, 2.);
    }

    // The sidebar closed and opened: 30 frames of the animation after each toggle.
    let r0 = renders(&m, vcx);
    let mut t = vec![];
    for _ in 0..2 {
        let first = frame_with(vcx, 16, |vcx| m.update(vcx, |m, cx| m.toggle_sidebar(cx)));
        t.push(first);
        t.extend((0..29).map(|_| frame(vcx, 16)));
    }
    report("sidebar close + open (1 s)", &t, renders(&m, vcx) - r0, 1.);

    // Orchestrator ⇄ chat: the tab switch with its crossfade.
    let r0 = renders(&m, vcx);
    let mut t = vec![];
    for to in [moe_ui::tab::MainTab::Chat, moe_ui::tab::MainTab::Code] {
        let first = frame_with(vcx, 16, |vcx| m.update(vcx, |m, cx| m.set_tab(to, cx)));
        t.push(first);
        t.extend((0..29).map(|_| frame(vcx, 16)));
    }
    report("tab switch Chat/Code (1 s)", &t, renders(&m, vcx) - r0, 1.);
}

#[gpui::test]
#[ignore = "a measurement, not a check: cargo test -p moe perf_772_running -- --ignored --nocapture [--release]"]
fn perf_772_running(cx: &mut gpui::TestAppContext) {
    println!("perf_772 | profile: {}", if cfg!(debug_assertions) { "debug" } else { "release" });
    let (m, vcx, _) = scene(cx, 400, true);
    for (name, glass) in [("running (spinner), glass off", false), ("running (spinner), glass on", true)] {
        m.update(vcx, |_, cx| moe_ui::theme::Glass::set(cx, glass));
        let r0 = renders(&m, vcx);
        let t: Vec<_> = (0..120).map(|_| frame(vcx, 16)).collect();
        report(name, &t, renders(&m, vcx) - r0, 2.);
    }
}

/// How many times the window renders in `frames` frames of 16 ms each, counted from a steady state.
fn renders_in(m: &Entity<Moe>, vcx: &mut VisualTestContext, frames: usize) -> u64 {
    let before = renders(m, vcx);
    for _ in 0..frames {
        frame(vcx, 16);
    }
    renders(m, vcx) - before
}

/// An app that is open and still draws nothing asks the shell for no render but the composer's caret blink (each render rebuilds the whole
/// window). Measured: the composer entity notifies every 500 ms and the window renders with it, so 2 a second is today's floor (4 in 2 s,
/// plus one of slack); a timer or an animation that starts to ask for frames in an idle chat takes it past that.
#[gpui::test]
fn an_idle_window_renders_only_for_the_caret_blink(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = scene(cx, 60, false);
    vcx.update(|w, cx_| w.blur(cx_));
    frame(vcx, 600);
    let n = renders_in(&m, vcx, 125);
    assert!(n <= 5, "an idle window rendered {n} times in 2 s (the caret blink is 4): something asks for frames while nothing moves");
}

/// A running session shows a spinner and a shimmer, which step on their own clocks; the window renders at the union of the steps and no
/// faster (a ceiling, not a target: it was ~18 a second when measured). A continuous animation (a render at every frame, 60 a second)
/// would break it.
#[gpui::test]
fn a_running_session_renders_at_the_step_rate_not_every_frame(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = scene(cx, 60, true);
    let n = renders_in(&m, vcx, 125);
    assert!(n > 0, "a running session animates");
    assert!(n <= 2 * 40, "{n} renders in 2 s: at most 40 a second while only a spinner and a shimmer move");
}
