//! Card #772: "o aplicativo não tá rodando a 60 fps liso". The scenes of the card drawn by the real `Moe` with animations ON, each frame
//! timed (render + layout + prepaint + paint on the CPU, test platform; the GPU and the compositor's blur are not in it):
//!
//! `cargo test -p moe perf_772_scenes -- --ignored --nocapture` (and the same with `--release`) prints mean / p95 / frames over 16.7 ms
//! and renders per virtual second for: a long chat scrolled, the sidebar opened and closed, a running session (the "Outbranching…"
//! shimmer and the spinner), the progress chip ("CI running"), the Orchestrator ⇄ Board switch, and glass on / off.
//!
//! The regression tests (they run in the gate): an unfocused idle app renders 0 times, a focused one stops after the caret's idle timeout, and a
//! running one renders at one shared 8-a-second grid with a cost ceiling (card #776).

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
        let first = frame_with(vcx, 16, |vcx| m.update(vcx, Moe::toggle_sidebar));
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

/// An app that is open and unfocused asks the shell for no render at all (card #776). Before, the composer's caret blinked on and
/// rendered the whole window twice a second; the window is blurred here, so the caret holds still.
#[gpui::test]
fn an_idle_unfocused_window_does_not_render(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = scene(cx, 60, false);
    vcx.update(gpui::Window::blur);
    frame(vcx, 600);
    // `Window::blur` in the test platform leaves the caret's blink to run to its idle timeout; in the app the input's own blur stops it.
    for _ in 0..((moe_ui::theme::CARET_IDLE.as_millis() as u64 + 1500) / 100) {
        frame(vcx, 100);
    }
    let n = renders_in(&m, vcx, 125);
    assert!(n <= 1, "an idle, unfocused window rendered {n} times in 2 s: something asks for frames while nothing moves");
}

/// A focused composer stops blinking `CARET_IDLE` after the last activity (the caret stays visible): past it the window is as quiet as
/// a blurred one.
#[gpui::test]
fn a_focused_idle_composer_stops_blinking(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = scene(cx, 60, false);
    // Walk the clock past the idle timeout, then count.
    for _ in 0..((moe_ui::theme::CARET_IDLE.as_millis() as u64 + 1500) / 100) {
        frame(vcx, 100);
    }
    let n = renders_in(&m, vcx, 125);
    assert!(n <= 1, "a composer idle for {:?} still rendered the window {n} times in 2 s", moe_ui::theme::CARET_IDLE);
}

/// A running session shows a spinner and a shimmer; they step on one shared 125 ms grid, so the window renders at most 12 times a second
/// (it was ~17 on three clocks). The cost of a render has a ceiling too: p95 under the 16.7 ms frame budget.
#[gpui::test]
fn a_running_session_renders_cheaply_and_on_one_grid(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = scene(cx, 60, true);
    // The caret has stopped blinking by now (a running session is not a typing one).
    for _ in 0..((moe_ui::theme::CARET_IDLE.as_millis() as u64 + 1500) / 100) {
        frame(vcx, 100);
    }
    let before = renders(&m, vcx);
    let times: Vec<_> = (0..125).map(|_| frame(vcx, 16)).collect();
    let n = renders(&m, vcx) - before;
    assert!(n > 0, "a running session animates");
    assert!(n <= 2 * 12, "{n} renders in 2 s: at most 12 a second while only a spinner and a shimmer move");
    // The cost is a sanity ceiling, not a target: wall-clock on a shared box measured 9-12 ms at p95 even run alone (the target is < 8 ms,
    // read it from `perf_772_running`). The render count above is the check.
    let s = summarize(&times);
    assert!(s.p95_ms < 16.7, "p95 of a running frame is {:.2} ms (the frame budget is 16.7 ms)", s.p95_ms);
}

/// Card #803: what the window builds while the composer's caret blinks. Prints, for 2 s of a focused composer in the first seconds
/// (the caret blinks until `CARET_IDLE`), the renders of `Moe` and the builds of the chat and of the composer.
#[gpui::test]
#[ignore = "a measurement: cargo nextest run -p moe -E 'test(blink_803_numbers)' --run-ignored all --no-capture"]
fn blink_803_numbers(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = scene(cx, 400, false);
    let builds = |m: &Entity<Moe>, vcx: &mut VisualTestContext| m.update(vcx, |m, _| (m.ui.frame_stats.region_builds("chat"), m.ui.frame_stats.region_builds("composer")));
    let (r0, (c0, k0)) = (renders(&m, vcx), builds(&m, vcx));
    let t: Vec<_> = (0..120).map(|_| frame(vcx, 16)).collect();
    let (r1, (c1, k1)) = (renders(&m, vcx), builds(&m, vcx));
    report("caret blinking, long chat (2 s)", &t, r1 - r0, 2.);
    println!("perf_803 | Moe renders {} | chat builds {} | composer builds {}", r1 - r0, c1 - c0, k1 - k0);
}

/// Card #803: the chat is a cached view of its own. The caret's blink dirties the composer (and `Moe`, which gpui cannot spare), but a
/// long chat is not built again; it is built when the shell notifies.
#[gpui::test]
fn the_caret_blinking_does_not_rebuild_the_chat(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = scene(cx, 400, false);
    let builds = |m: &Entity<Moe>, vcx: &mut VisualTestContext| m.update(vcx, |m, _| (m.ui.frame_stats.region_builds("chat"), m.ui.frame_stats.region_builds("composer")));
    let (r0, (c0, k0)) = (renders(&m, vcx), builds(&m, vcx));
    for _ in 0..120 {
        frame(vcx, 16);
    }
    let (r1, (c1, k1)) = (renders(&m, vcx), builds(&m, vcx));
    assert!(r1 > r0 && k1 > k0, "the caret blinks: the composer is built again ({} renders, {} composer builds)", r1 - r0, k1 - k0);
    assert_eq!(c1, c0, "the chat was built {} times while only the caret blinked", c1 - c0);
    // A change the shell announces does rebuild it.
    m.update(vcx, |_, cx| cx.notify());
    frame(vcx, 16);
    assert!(builds(&m, vcx).0 > c1, "a notify of the shell rebuilds the chat");
}
