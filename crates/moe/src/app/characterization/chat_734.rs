//! Card #734: the transcript of a session as `docs/design/chat-behaviour.md` describes it, drawn by the real `Moe` and read through the
//! rows' debug selectors. One test per behaviour: a long message of yours is cut with "Show more"; a group of tools is one line that
//! opens; a picture a tool read is a thumbnail at the line's right edge and opens the viewer; a message's actions exist only under the
//! pointer; the list follows the end and shows the round button once you scroll up; the composer stays whole under a tall question;
//! no message draws an avatar; old kinds of item still draw. Data is made up (proj-a, "EU").

use std::time::Duration;

use gpui::{Bounds, Entity, Pixels, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::{Img, Item, Level, Permission, Tool, ToolStatus};
use moe_host::session::Session;
use moe_ui::chat_look::{ASK_ROW_H, CUT_H, THUMB_H, THUMB_MAX_W, USER_MAX_W};
use moe_ui::theme::z;
use serde_json::json;

use super::{moe, moe_rooted, settle};
use crate::app::Moe;

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn frames(m: &Entity<Moe>, vcx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        settle(m, vcx);
        frame(vcx);
    }
}

fn b(vcx: &mut VisualTestContext, sel: &'static str) -> Bounds<Pixels> {
    vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

fn drawn(vcx: &mut VisualTestContext, sel: &'static str) -> bool {
    vcx.debug_bounds(sel).is_some()
}

fn click(m: &Entity<Moe>, vcx: &mut VisualTestContext, sel: &'static str) {
    let at = b(vcx, sel);
    vcx.simulate_click(at.center(), gpui::Modifiers::none());
    frames(m, vcx, 3);
}

fn near(a: Pixels, b: Pixels) -> bool {
    (a - b).as_f32().abs() <= 1.5
}

fn user(text: &str) -> Item {
    Item::User { text: text.into(), images: vec![], files: vec![], at: 1_797_000_000, system: None }
}

fn agent(text: &str) -> Item {
    Item::Agent { text: text.into(), images: vec![] }
}

fn tool(kind: &str, title: &str, status: ToolStatus) -> Tool {
    Tool { id: title.into(), title: title.into(), kind: kind.into(), status, command: (kind == "execute").then(|| title.to_string()), output: String::new(), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![] }
}

/// A PNG header declaring `w`x`h`: enough for the thumbnail's box (the pixels never decode, so the box stays the placeholder's).
fn png(w: u32, h: u32) -> Img {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
    bytes.extend(w.to_be_bytes());
    bytes.extend(h.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    Img::new("image/png", bytes)
}

/// A session of the Code tab on screen with `items` as its transcript, in a window of `size`; frames are drawn until `wait` is on screen.
fn chat<'a>(cx: &'a mut gpui::TestAppContext, key: &str, items: Vec<Item>, running: bool, rooted: bool, size: (f32, f32), wait: &'static str) -> (Entity<Moe>, &'a mut VisualTestContext, u64) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = if rooted { moe_rooted(cx) } else { moe(cx) };
    m.update(vcx, |m, cx| m.set_tab(moe_ui::tab::MainTab::Code, cx));
    settle(&m, vcx);
    vcx.simulate_resize(gpui::size(gpui::px(size.0), gpui::px(size.1)));
    let key = key.to_string();
    let id = m.update(vcx, |m, _| {
        // The look under test, whatever the environment of the run says.
        m.ui.chat_look = true;
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/proj-a".into(), Level::default());
        s.key = format!("{key}-{id}");
        s.transcript_loaded = true;
        s.running = running;
        s.t.items = items.into();
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        id
    });
    m.update(vcx, |m, cx| {
        m.refresh_snapshot(cx);
        cx.notify();
    });
    settle(&m, vcx);
    let skey = m.update(vcx, |m, _| m.sessions().get(id).map(|s| s.key().to_string())).expect("the session is there");
    for _ in 0..60 {
        super::sync_mirror_of(&m, vcx, &[skey.as_str()]);
        frame(vcx);
        if drawn(vcx, wait) {
            break;
        }
        settle(&m, vcx);
    }
    frames(&m, vcx, 3);
    assert!(drawn(vcx, wait), "{wait} is drawn");
    // The panes beside the chat arrive over a few frames: measure only once the row holds still.
    super::settle_layout(vcx, &[wait]);
    (m, vcx, id)
}

const WIN: (f32, f32) = (1400., 900.);


/// A long message of yours is a bubble at the right, at most two thirds of the column wide, cut at 9.5 lines under a fade with
/// "Show more"; the click shows all of it, and a second one cuts it again. A short one has no button.
#[gpui::test]
fn a_long_message_is_cut_with_show_more_and_a_short_one_is_whole(cx: &mut gpui::TestAppContext) {
    let long = (1..=40).map(|n| format!("Linha {n} do pedido para a Loja.")).collect::<Vec<_>>().join("\n\n");
    let (m, vcx, _) = chat(cx, "c734-cut", vec![user(&long)], false, false, WIN, "ub");
    let (bubble, row) = (b(vcx, "ub-box"), b(vcx, "u-msg"));
    assert!(near(bubble.right(), row.right()), "the bubble is at the right edge of the column: {bubble:?} in {row:?}");
    assert!(bubble.size.width <= z(USER_MAX_W) + gpui::px(1.), "at most {USER_MAX_W} units wide: {bubble:?}");
    assert!(bubble.left() > row.left() + gpui::px(100.), "it does not span the column: {bubble:?} in {row:?}");
    let cut = b(vcx, "ub-text");
    assert!(near(cut.size.height, z(CUT_H)), "the visible part is {:?} tall, not {:?}", cut.size.height, z(CUT_H));
    let fade = b(vcx, "ub-fade");
    assert!(near(fade.bottom(), cut.bottom()), "the fade is over the last visible lines: {fade:?} {cut:?}");
    let more = b(vcx, "ub-more");
    assert!(more.top() >= cut.bottom() - gpui::px(1.) && more.bottom() <= bubble.bottom(), "\"Show more\" is under the text, inside the bubble");

    click(&m, vcx, "ub-more");
    let whole = b(vcx, "ub-text");
    assert!(whole.size.height > z(CUT_H) * 2., "open, the whole message is drawn: {whole:?}");
    assert!(!drawn(vcx, "ub-fade"), "and nothing fades");
    click(&m, vcx, "ub-more");
    assert!(near(b(vcx, "ub-text").size.height, z(CUT_H)), "\"Show less\" cuts it again");

    let (_m, vcx, _) = chat(cx, "c734-short", vec![user("Aplica o tema novo no checkout da Loja.")], false, false, WIN, "ub");
    assert!(!drawn(vcx, "ub-more") && !drawn(vcx, "ub-fade"), "a short message has no button and no fade");
}
