//! Card #592: text of a chat row wraps inside the window, and the title bar keeps its controls inside it.
//! Renders the real `Moe` with a worker's `send_message` card and a long title.

use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::session::Session;

use super::moe;

const MSG: &str = "#561 question (I keep working meanwhile): I read start_session as a tool that goes through the window's create_session/send_user and requires a prompt; the daemon already has its own in daemon/mc, so a second path would only drift apart from it over time";

fn tool_call(input: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "mcp__moe__send_message", "kind": "other", "status": "completed",
        "rawInput": input, "_meta": {"moe": {"server": "moe", "tool": "send_message"}}}})
}

#[gpui::test]
fn a_message_card_wraps_inside_the_window(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let cur = m.update(vcx, |m, _| {
        let id = m.with_host(move |h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/w".into(), Level::default());
        s.key = format!("w592-{id}");
        s.role = "worker".into();
        s.transcript_loaded = true;
        let table = "| Pasta | O que era |\n|---|---|\n| `/tmp/fcmeasure/cl-target/debug` | build |\n";
        s.t.push_user(format!("{MSG}\n\n> {MSG}\n\nlongword /Users/someone/projects/moe/crates/moe/src/view/markdown.rs/and/more/segments/that/never/end/at/all\n\n{table}"), vec![]);
        s.t.apply(&tool_call(serde_json::json!({"session_id": "orchestrator", "message": MSG})));
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        id
    });
    vcx.simulate_resize(gpui::size(gpui::px(1523.), gpui::px(1000.)));
    m.update(vcx, |m, _| m.sidebar_open = true);
    let width = f32::from(vcx.update(|w, _| w.viewport_size().width));
    let mut heights = vec![];
    for open in [false, true] {
        m.update(vcx, |m, cx| {
            if open {
                m.open.insert((cur, 1));
            }
            cx.notify();
        });
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        let b = vcx.debug_bounds("mc-card").expect("the message card was drawn");
        eprintln!("open {open}: card {b:?}, window {width}");
        let d = vcx.debug_bounds("mc-detail").expect("the detail was drawn");
        eprintln!("detail {d:?}");
        assert!(f32::from(d.origin.x + d.size.width) <= f32::from(b.origin.x + b.size.width) - 10. + 0.5, "the detail runs into the card border (open={open}): {d:?} in {b:?}");
        heights.push(f32::from(d.size.height));
        let u = vcx.debug_bounds("ub").expect("the user bubble was drawn");
        eprintln!("user bubble {u:?}");
        assert!(f32::from(u.origin.x + u.size.width) <= width + 0.5, "the bubble runs past the window (open={open}): {u:?}");
        assert!(f32::from(b.origin.x + b.size.width) <= width + 0.5, "the card runs past the window (open={open}): {b:?}");
    }
    // Closed, the preview is at most two lines (ending in an ellipsis, `text_ellipsis`); open, all of it.
    assert!(heights[0] < heights[1], "the closed preview is clamped: {heights:?}");
}

#[gpui::test]
fn a_moved_card_note_wraps_inside_the_window(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let cur = m.update(vcx, |m, _| {
        let id = m.with_host(move |h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/w".into(), Level::default());
        s.key = format!("w592b-{id}");
        s.role = "worker".into();
        s.transcript_loaded = true;
        s.t.items.push(moe_core::Item::User {
            text: format!("[moe] card #561 \"Title\" moved validating → needs_you: {MSG}"),
            images: vec![],
            files: vec![],
            at: 0,
            system: Some("note".into()),
        });
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        id
    });
    vcx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    for open in [false, true] {
        m.update(vcx, |m, cx| {
            if open {
                m.open.insert((cur, 0));
            }
            cx.notify();
        });
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        let b = vcx.debug_bounds("mc-card").expect("the card was drawn");
        eprintln!("moved card open {open}: {b:?}");
        assert!(f32::from(b.origin.x + b.size.width) <= 900.5, "{b:?}");
    }
}

#[gpui::test]
fn a_long_title_stays_left_of_the_title_bar_controls(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, _| {
        let id = m.with_host(move |h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/w/card-561".into(), Level::default());
        s.key = format!("w592c-{id}");
        s.role = "worker".into();
        s.title = "#561 Daemon (c): tools de board e admin no handler compartilhado; terminal e restart_app só na janela".into();
        s.transcript_loaded = true;
        s.t.push_user("hi".into(), vec![]);
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
    });
    for w in [1523., 1000., 700.] {
        vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(900.)));
        m.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        let mid = vcx.debug_bounds("tb-mid").expect("the bar was drawn");
        let title = vcx.debug_bounds("tb-title").expect("the title was drawn");
        eprintln!("wrap {:?} row {:?}", vcx.debug_bounds("tb-wrap"), vcx.debug_bounds("tb-row"));
        eprintln!("window {w}: mid {mid:?} title {title:?}");
        assert!(f32::from(mid.origin.x + mid.size.width) <= w + 0.5, "the bar runs past the window at {w}: {mid:?}");
        assert!(title.origin.x + title.size.width <= mid.origin.x + mid.size.width, "the title runs past the bar at {w}: {title:?} in {mid:?}");
    }
}
