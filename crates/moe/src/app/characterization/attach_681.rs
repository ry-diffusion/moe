//! Card #681 (C-2): the attachments row of the composer. A pasted picture and an attached file are pieces of one kind in one row,
//! each with its remove button; a new piece enters in 0.18 s, the ones after a removed piece slide into the gap, and under Reduce
//! motion none of it animates. The attachment model (`Moe::attachments`, `Moe::files`) is the one it always was.

use std::time::Duration;

use moe_core::FileRef;
use moe_ui::motion::{ATTACH, Motion};

use super::composer_680::{click, drawn, frame, setup};

/// A 1×1 PNG: a real picture, so the thumbnail has a texture.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44,
    0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn pdf(n: u64) -> FileRef {
    FileRef { path: format!("/nowhere/f{n}.pdf"), name: format!("f{n}.pdf"), size: 1024 * n, ..Default::default() }
}

fn counts(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext) -> (usize, usize) {
    m.update(vcx, |m, _| (m.attachments.len(), m.files.len()))
}

fn pos(vcx: &mut gpui::VisualTestContext, sel: &'static str) -> (f32, f32) {
    let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    (f32::from(b.origin.x), f32::from(b.origin.y))
}

/// Advances the clock and draws a frame; `ms` of animation time pass.
fn tick(vcx: &mut gpui::VisualTestContext, ms: u64) {
    vcx.executor().advance_clock(Duration::from_millis(ms));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn rest(vcx: &mut gpui::VisualTestContext) {
    for _ in 0..30 {
        tick(vcx, 16);
    }
}

/// Paste a picture (through the clipboard), attach a file by path, remove one, then the other: the row follows the model.
#[gpui::test]
fn paste_a_picture_attach_a_file_and_remove_one_then_the_other(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _id) = setup(cx, "c681-row", false);
    // The test platform has no clipboard (`read_clipboard` is `None`), so the pasted picture is what `paste_image` makes of it:
    // an `Img` pushed on `attachments`. The clipboard read itself is checked in a real session.
    m.update(vcx, |m, cx| {
        m.attachments.push(moe_core::Img::new("image/png", PNG.to_vec()));
        cx.notify();
    });
    let dir = std::env::temp_dir().join(format!("moe-681-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("spec.pdf");
    std::fs::write(&file, vec![0u8; 64]).unwrap();
    m.update(vcx, |m, cx| m.attach_paths(std::slice::from_ref(&file), cx));
    vcx.run_until_parked();
    frame(vcx);
    assert_eq!(counts(&m, vcx), (1, 1));
    assert!(drawn(vcx, "att-rm-0") && drawn(vcx, "file-rm-0"), "both pieces have a remove button");
    click(&m, vcx, "att-rm-0");
    assert_eq!(counts(&m, vcx), (0, 1));
    assert!(!drawn(vcx, "att-rm-0") && drawn(vcx, "file-rm-0"));
    click(&m, vcx, "file-rm-0");
    assert_eq!(counts(&m, vcx), (0, 0));
    assert!(!drawn(vcx, "file-rm-0"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// (how far the new piece is from its place when it appears, how far the piece after a removed one is from its place when it moves).
fn offsets(cx: &mut gpui::TestAppContext, reduce: bool) -> ((f32, f32), (f32, f32)) {
    cx.update(|cx| Motion::set_reduce(cx, reduce));
    let (m, vcx, _id) = setup(cx, if reduce { "c681-reduce" } else { "c681-motion" }, false);
    rest(vcx);
    m.update(vcx, |m, cx| {
        m.files = vec![pdf(1)];
        cx.notify();
    });
    vcx.run_until_parked();
    frame(vcx);
    let first = pos(vcx, "file-rm-0");
    rest(vcx);
    let placed = pos(vcx, "file-rm-0");
    let enter = (first.0 - placed.0, first.1 - placed.1);
    m.update(vcx, |m, cx| {
        m.files = vec![pdf(1), pdf(2)];
        cx.notify();
    });
    vcx.run_until_parked();
    frame(vcx);
    rest(vcx);
    m.update(vcx, |m, cx| {
        m.files.remove(0);
        cx.notify();
    });
    vcx.run_until_parked();
    frame(vcx);
    let moving = pos(vcx, "file-rm-0");
    rest(vcx);
    let home = pos(vcx, "file-rm-0");
    (enter, (moving.0 - home.0, moving.1 - home.1))
}

/// Motion on: a new piece starts off its place (it rises) and the piece after a removed one starts to the right of its place, and
/// both end up where the layout puts them once 0.18 s have passed.
#[gpui::test]
fn a_new_piece_enters_and_the_rest_slide_in_a_removal(cx: &mut gpui::TestAppContext) {
    let (enter, slide) = offsets(cx, false);
    assert!(enter.1 > 0.5, "a new piece starts lower than its place: {enter:?}");
    assert!(slide.0 > 20., "the piece after the removed one starts to the right of its place: {slide:?}");
    assert_eq!(ATTACH.as_millis(), 180);
}

/// Reduce motion on: the pieces are where the layout puts them from the first frame.
#[gpui::test]
fn under_reduce_motion_the_pieces_do_not_animate(cx: &mut gpui::TestAppContext) {
    let (enter, slide) = offsets(cx, true);
    assert_eq!((enter, slide), ((0., 0.), (0., 0.)), "nothing moves");
}
