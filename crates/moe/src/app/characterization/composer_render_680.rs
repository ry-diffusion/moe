//! Card #680 (C-1): render tests of the new composer in light and dark: the measures of Claude Desktop's composer (research doc #672,
//! section 3) with Moe's warm colours. The geometry is read from the debug selectors (`composer-*`); it must be the same in both modes,
//! and the palette the box draws with must stay warm.

use std::time::Duration;

use gpui::{Bounds, Entity, Pixels, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::session::Session;
use moe_ui::composer::{BOX_PAD, DOCK_GAP};
use moe_ui::theme::{Pal, z};

use super::{moe, settle};
use crate::app::Moe;

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn setup(cx: &mut gpui::TestAppContext) -> (Entity<Moe>, &mut VisualTestContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| m.set_tab(moe_ui::tab::MainTab::Code, cx));
    settle(&m, vcx);
    let id = m.update(vcx, |m, _| {
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/r680".into(), Level::default());
        s.key = format!("r680-{id}");
        s.transcript_loaded = true;
        s.t.push_user("hi".into(), vec![]);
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
        if vcx.debug_bounds("composer-box").is_some() {
            break;
        }
        settle(&m, vcx);
    }
    (m, vcx)
}

fn appearance(vcx: &mut VisualTestContext, dark: bool) {
    vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
    super::settle_layout(vcx, &["composer-box"]);
}

type Rects = Vec<(&'static str, Bounds<Pixels>)>;

const RECTS: [&str; 7] = ["composer-box", "composer-attach", "composer-send", "composer-chin", "composer-model", "composer-mode", "composer-ring"];

/// Measured only once every one of them holds still (card #715), not after a fixed number of frames.
fn rects(vcx: &mut VisualTestContext) -> Rects {
    super::settle_layout(vcx, &RECTS);
    RECTS
        .into_iter()
        .map(|s| (s, vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"))))
        .collect()
}

fn get(r: &Rects, s: &str) -> Bounds<Pixels> {
    r.iter().find(|(n, _)| *n == s).unwrap().1
}

fn type_x(m: &Entity<Moe>, vcx: &mut VisualTestContext) {
    vcx.update(|w, cx| m.update(cx, |m, cx| m.composer.update(cx, |s, cx| s.set_value("x", w, cx))));
    frame(vcx);
}

fn near(a: Pixels, b: Pixels, tol: f32, what: &str) {
    assert!((a.as_f32() - b.as_f32()).abs() <= tol, "{what}: {a:?} vs {b:?}");
}

/// The box: Claude's md padding (12) around the plus, the text and the send button, the chin one xs gap (8) under it, the box no wider
/// than the 768 column. The same rectangles in light and in dark.
#[gpui::test]
fn the_box_has_claudes_padding_and_the_same_rectangles_in_light_and_dark(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = setup(cx);
    type_x(&m, vcx);
    appearance(vcx, false);
    let light = rects(vcx);
    appearance(vcx, true);
    let dark = rects(vcx);
    // Where the column starts can differ by a scrollbar; the box and what is in it do not move or resize against each other.
    let rel = |r: &Rects| -> Vec<(&'static str, gpui::Size<Pixels>, gpui::Point<Pixels>)> {
        let o = get(r, "composer-box").origin;
        r.iter().map(|(n, b)| (*n, b.size, b.origin - o)).collect()
    };
    assert_eq!(rel(&light), rel(&dark), "the rectangles are the same in light and in dark");
    let (boxb, attach, send, chin) = (get(&light, "composer-box"), get(&light, "composer-attach"), get(&light, "composer-send"), get(&light, "composer-chin"));
    // One pixel of border, then the padding.
    near(attach.left() - boxb.left(), z(BOX_PAD), 2., "the plus sits one padding from the left edge");
    near(boxb.right() - send.right(), z(BOX_PAD), 2., "send sits one padding from the right edge");
    assert!(attach.top() - boxb.top() >= z(BOX_PAD), "and at least one padding from the top (the text may be taller than the button)");
    near(chin.top() - boxb.bottom(), z(DOCK_GAP), 1., "the chin is one xs gap under the box");
    assert!(boxb.size.width <= z(moe_ui::chat::COLUMN) + gpui::px(1.), "the box is no wider than the column: {:?}", boxb.size.width);
    let want = z(BOX_PAD) * 2. + z(moe_ui::scale::GLYPH_LG);
    assert!(boxb.size.height >= want && boxb.size.height <= want + z(moe_ui::scale::SP_3), "one line: two paddings and a button ({:?} for {want:?})", boxb.size.height);
}

/// The warm palette stays: the colours the box draws with (card, text, accent, border) have a warm hue in both modes, not Claude's grey.
#[gpui::test]
fn the_box_keeps_moes_warm_colours_in_both_modes(cx: &mut gpui::TestAppContext) {
    let _ = cx;
    for dark in [false, true] {
        let p = Pal::new(dark);
        for (name, c) in [("card", p.card), ("text", p.text), ("acc", p.acc), ("border", p.border), ("muted", p.muted)] {
            let warm = c.h <= 0.16 || c.h >= 0.95;
            assert!(warm && c.s > 0.0, "{name} in {}: hue {:.3}, saturation {:.3} is not warm", if dark { "dark" } else { "light" }, c.h, c.s);
        }
    }
}

/// The dock above the box is there for the approval cards: with nothing pinned it is not drawn and takes no room (A-5 fills it).
#[gpui::test]
fn the_dock_is_empty_and_takes_no_room_until_a_card_is_pinned(cx: &mut gpui::TestAppContext) {
    let (_m, vcx) = setup(cx);
    assert!(vcx.debug_bounds("composer-dock").is_none());
}

/// With a long text the box grows and the buttons go to its bottom edge (as before); the chin follows it down.
#[gpui::test]
fn a_long_text_grows_the_box_and_keeps_the_buttons_at_the_bottom(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = setup(cx);
    type_x(&m, vcx);
    let one = rects(vcx);
    vcx.update(|w, cx| m.update(cx, |m, cx| m.composer.update(cx, |s, cx| s.set_value("a\nb\nc\nd", w, cx))));
    frame(vcx);
    frame(vcx);
    let many = rects(vcx);
    assert!(get(&many, "composer-box").size.height > get(&one, "composer-box").size.height, "the box grew");
    near(get(&many, "composer-box").bottom() - get(&many, "composer-send").bottom(), z(BOX_PAD), 2., "the send button is one padding from the bottom");
    near(get(&many, "composer-chin").top() - get(&many, "composer-box").bottom(), z(DOCK_GAP), 1., "the chin follows");
}
