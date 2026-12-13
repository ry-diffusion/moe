//! Card #592: text of a chat row wraps inside the window, and the title bar keeps its controls inside it.
//! Renders the real `Moe` with a worker's `send_message` card and a long title.

use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::session::Session;

use super::moe;

const MSG: &str = "goes through the window's create_session/send_user and requires a prompt; the daemon already has its own in daemon/mc, so a second path would only drift apart from it over time";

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
    vcx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    let width = f32::from(vcx.update(|w, _| w.viewport_size().width));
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
        let u = vcx.debug_bounds("ub").expect("the user bubble was drawn");
        eprintln!("user bubble {u:?}");
        assert!(f32::from(u.origin.x + u.size.width) <= width + 0.5, "the bubble runs past the window (open={open}): {u:?}");
        assert!(f32::from(b.origin.x + b.size.width) <= width + 0.5, "the card runs past the window (open={open}): {b:?}");
    }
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
