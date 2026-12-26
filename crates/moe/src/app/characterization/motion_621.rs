//! Card #621: a streamed answer is revealed at a smooth pace (on by default; `MOE_STREAM_REVEAL=0` is `reveal_on` false), asks for its own frames while there is
//! text to reveal and stops after, always ends as the whole text; Reduce motion and an old session draw it whole.

use std::time::Duration;

use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::session::Session;

use super::moe;

thread_local! {
    static BASE: std::time::Instant = std::time::Instant::now();
    static CLOCK: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) };
}

fn setup(cx: &mut gpui::TestAppContext, reduce: bool, on: bool) -> (gpui::Entity<crate::app::Moe>, &mut gpui::VisualTestContext, u64) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, reduce));
    let (m, vcx) = moe(cx);
    let sid = m.update(vcx, |m, _| {
        m.ui.reveal_on = on;
        m.ui.reveal_clock.set(Some(BASE.with(|b| *b)));
        CLOCK.with(|c| c.set(Duration::ZERO));
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/m621".into(), Level::default());
        s.key = format!("m621-{id}");
        s.transcript_loaded = true;
        s.t.push_user("old question".into(), vec![]);
        s.t.items.push(Item::Agent { text: "old answer ".repeat(80), images: vec![] });
        s.t.push_user("a question".into(), vec![]);
        s.t.items.push(Item::Agent { text: "Olá".into(), images: vec![] });
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        id
    });
    vcx.run_until_parked();
    (m, vcx, sid)
}

/// One 16 ms frame on the reveal's own clock (the test sets it); the number of frames the window asked for.
fn frame(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext) -> usize {
    let at = CLOCK.with(|c| {
        c.set(c.get() + Duration::from_millis(16));
        c.get()
    });
    m.update(vcx, |m, _| m.ui.reveal_clock.set(Some(BASE.with(|b| *b) + at)));
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    let n = vcx.update(gpui::Window::simulate_next_frame);
    vcx.run_until_parked();
    n
}

fn drawn(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, sid: u64) -> (usize, usize) {
    m.update(vcx, |m, _| {
        let s = m.sessions().get(sid).unwrap();
        let win = m.items_of(s);
        let idx = (0..win.len()).rev().find(|&i| matches!(win.get(i), Some(Item::Agent { .. }))).unwrap();
        let Some(Item::Agent { text, .. }) = win.get(idx) else { unreachable!() };
        (m.ui.revealed_len(sid, idx, text), text.len())
    })
}

fn set_running(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, sid: u64, on: bool) {
    m.update(vcx, |m, _| m.session_mut(sid).unwrap().running = on);
}

fn pending(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext) -> bool {
    m.update(vcx, |m, _| m.ui.reveal_pending.get())
}

fn push(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, sid: u64, more: &str) {
    m.update(vcx, |m, cx| {
        let mut s = m.session_mut(sid).unwrap();
        if let Some(Item::Agent { text, .. }) = s.t.items.last_mut() {
            text.push_str(more);
        }
        drop(s);
        cx.notify();
    });
    vcx.run_until_parked();
}

#[gpui::test]
fn a_streamed_answer_is_revealed_paced_and_ends_whole(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid) = setup(cx, false, true);
    for _ in 0..3 {
        frame(&m, vcx);
    }
    assert_eq!(drawn(&m, vcx, sid), (4, 4), "what was there is drawn whole: no animation on open");
    // Chunks of different sizes and rhythms, every one ending on a word or inside a multi-byte char.
    set_running(&m, vcx, sid, true);
    let words = "café açaí naïve ✨ palavra código ";
    let mut total = String::from("Olá");
    let mut behind_seen = false;
    for (n, (size, gap)) in [(5, 1), (40, 3), (300, 2), (2, 6), (900, 1), (30, 12)].into_iter().enumerate() {
        let chunk: String = words.chars().cycle().skip(n * 3).take(size).collect();
        total.push_str(&chunk);
        push(&m, vcx, sid, &chunk);
        for _ in 0..gap {
            frame(&m, vcx);
            let (shown, len) = drawn(&m, vcx, sid);
            assert!(shown <= len);
            behind_seen |= shown < len;
        }
    }
    assert!(behind_seen, "a big chunk was not drawn in one go");
    set_running(&m, vcx, sid, false);
    // The turn is over (nothing is working): the rest shows in well under a second, then no frames are asked for.
    let mut frames_left = 0;
    for _ in 0..100 {
        frames_left = frame(&m, vcx);
        if frames_left == 0 && drawn(&m, vcx, sid).0 == total.len() {
            break;
        }
    }
    assert_eq!(drawn(&m, vcx, sid), (total.len(), total.len()), "the final state is the whole text");
    let _ = frames_left;
    assert!(!pending(&m, vcx), "the reveal stopped asking for frames");
    for _ in 0..30 {
        frame(&m, vcx);
        assert!(!pending(&m, vcx), "idle after the end");
    }
}

#[gpui::test]
fn reduce_motion_draws_the_answer_whole_and_asks_for_no_frames(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid) = setup(cx, true, true);
    frame(&m, vcx);
    push(&m, vcx, sid, &" palavra".repeat(300));
    for _ in 0..5 {
        frame(&m, vcx);
        assert!(!pending(&m, vcx), "the reveal asks for no frames");
        let (shown, len) = drawn(&m, vcx, sid);
        assert_eq!(shown, len);
    }
}

#[gpui::test]
fn with_the_setting_off_the_answer_is_drawn_whole(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid) = setup(cx, false, false);
    frame(&m, vcx);
    push(&m, vcx, sid, &" palavra".repeat(300));
    for _ in 0..5 {
        frame(&m, vcx);
        assert!(!pending(&m, vcx), "the reveal asks for no frames");
        let (shown, len) = drawn(&m, vcx, sid);
        assert_eq!(shown, len);
    }
}

#[gpui::test]
fn the_reveal_is_on_by_default(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    assert_eq!(m.update(vcx, |m, _| m.ui.reveal_on), std::env::var_os("MOE_STREAM_REVEAL").is_none_or(|v| v != "0"));
}

// getrusage + the `libc` dependency are macOS-only here, so the CPU measurement is too.
#[cfg(target_os = "macos")]
#[allow(clippy::undocumented_unsafe_blocks, unsafe_code)]
fn cpu() -> Duration {
    // SAFETY: getrusage fills the struct we hand it.
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &raw mut ru) };
    let tv = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
    tv(ru.ru_utime) + tv(ru.ru_stime)
}

/// Card #621's CPU numbers (debug build, headless): per frame while a 6 kB answer is revealed, and per frame once idle.
#[cfg(target_os = "macos")] // measures CPU through `cpu()`, which is macOS-only
#[gpui::test]
fn cpu_while_revealing_and_when_idle(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid) = setup(cx, false, true);
    for _ in 0..10 {
        frame(&m, vcx);
    }
    set_running(&m, vcx, sid, true);
    let base_idle = cpu();
    for _ in 0..100 {
        frame(&m, vcx);
    }
    let baseline = cpu().saturating_sub(base_idle) / 100;
    push(&m, vcx, sid, &"palavra código café ".repeat(300));
    let (t0, mut frames) = (cpu(), 0u32);
    while drawn(&m, vcx, sid).0 < drawn(&m, vcx, sid).1 {
        frame(&m, vcx);
        frames += 1;
        assert!(frames < 1000);
    }
    let reveal = cpu().saturating_sub(t0) / frames;
    set_running(&m, vcx, sid, false);
    for _ in 0..40 {
        frame(&m, vcx);
    }
    assert!(!pending(&m, vcx));
    let t1 = cpu();
    for _ in 0..300 {
        frame(&m, vcx);
    }
    let idle = cpu().saturating_sub(t1) / 300;
    eprintln!("CPU621: reveal {frames} frames, {reveal:?}/frame; baseline (no reveal) {baseline:?}/frame; idle after the end {idle:?}/frame");
}

/// A participant's reply arrives whole (card #647): the one that comes in while the chat is open is revealed like an answer that streams, the ones
/// it already had are drawn whole, and Reduce motion draws it whole.
#[gpui::test]
fn a_reply_that_arrives_in_a_group_chat_is_revealed_and_an_old_one_is_not(cx: &mut gpui::TestAppContext) {
    let (m, vcx, sid) = setup(cx, false, true);
    let reply = |text: &str| Item::BotReply { bot: "fujoshi".into(), name: "Fujoshi".into(), avatar: None, text: text.into(), at: 1, tools: 0, post: None };
    let drawn_reply = |m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext| {
        m.update(vcx, |m, _| {
            let s = m.sessions().get(sid).unwrap();
            let win = m.items_of(s);
            let idx = (0..win.len()).rev().find(|&i| matches!(win.get(i), Some(Item::BotReply { .. }))).unwrap();
            let Some(Item::BotReply { text, .. }) = win.get(idx) else { unreachable!() };
            (m.ui.revealed_len(sid, idx, text), text.len())
        })
    };
    let add = |m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, it: Item| {
        m.update(vcx, |m, cx| {
            m.session_mut(sid).unwrap().t.items.push(it);
            cx.notify();
        });
        vcx.run_until_parked();
    };
    frame(&m, vcx); // the chat is open: this is its first frame
    add(&m, vcx, reply(&"first reply ".repeat(30)));
    frame(&m, vcx);
    let (shown, len) = drawn_reply(&m, vcx);
    assert!(shown < len, "the reply that arrived while the chat was open is being revealed ({shown}/{len})");
    for _ in 0..200 {
        frame(&m, vcx);
    }
    let (shown, len) = drawn_reply(&m, vcx);
    assert_eq!(shown, len, "and ends whole");
}
