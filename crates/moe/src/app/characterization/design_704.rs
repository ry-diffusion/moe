//! Card #704: the Design pane (the `FigCraft` document next to the chat, and its lightbox) becomes `impl Ui` in moe-ui. Each test here was
//! written against the shell's own `Moe::design_panel` and stays green after it moves: the same selectors draw in the light and the dark
//! theme, and the same clicks and keys change the same state. No `FigCraft` is involved: the read is seeded (`Moe::design_seed`).

use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use moe_figcraft::{Comment, DocInfo, Frame, Layer, Outline, Page, Reply};
use moe_ui::tiles::Pane;

use super::{add_session, moe_rooted};
use crate::app::Moe;
use crate::panels::SeedDoc;

const CWD: &str = "/tmp/c704-design";

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn frames(vcx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        frame(vcx);
    }
}

fn appearance(vcx: &mut VisualTestContext, dark: bool) {
    vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
    frames(vcx, 3);
}

fn drawn(vcx: &mut VisualTestContext, sel: &str) -> bool {
    vcx.debug_bounds(sel.to_string().leak()).is_some()
}

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let at = vcx.debug_bounds(sel.to_string().leak()).unwrap_or_else(|| panic!("{sel} drew nothing")).center();
    vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    vcx.simulate_click(at, gpui::Modifiers::none());
    frames(vcx, 2);
}

fn layer(id: i64, name: &str, x: f64, y: f64, w: f64, h: f64) -> Layer {
    Layer { id, name: name.into(), kind: "FRAME".into(), x, y, w, h }
}

/// One document, two pages (three frames on the first, none on the second), comments of every kind: pinned, resolved, with no frame.
fn seed() -> SeedDoc {
    let page = |id, name: &str, frames: Vec<Frame>| Page { id, name: name.into(), frames };
    let f = |id, name: &str, width, height| Frame { id, name: name.into(), width, height };
    let comment = |id, text: &str, frame: Option<i64>, pos: Option<(f64, f64)>, resolved| Comment {
        id,
        text: text.into(),
        author: "Ana".into(),
        created: 0,
        resolved,
        frame,
        pos,
        replies: vec![Reply { author: "Bia".into(), text: "ok".into(), created: 0 }],
    };
    SeedDoc {
        docs: vec![DocInfo { id: "d1".into(), name: "App".into(), path: None, active: true }, DocInfo { id: "d2".into(), name: "Site".into(), path: None, active: false }],
        doc: "d1".into(),
        outline: Outline {
            pages: vec![page(1, "Telas", vec![f(10, "Login", 400., 800.), f(11, "Home", 1200., 800.), f(12, "Perfil", 400., 800.)]), page(2, "Vazia", vec![])],
            current_page: Some(1),
            revision: 7,
        },
        comments: vec![
            comment(100, "Mais contraste", Some(10), Some((100., 200.)), false),
            comment(101, "Sem pino", Some(11), None, false),
            comment(102, "Sem tela", None, None, false),
            comment(103, "Resolvido", Some(10), Some((300., 600.)), true),
        ],
        // The frame's own box first, then what is inside it (page coordinates).
        layers: vec![(10, vec![layer(10, "Login", 0., 0., 400., 800.), layer(20, "Botão", 50., 600., 300., 80.), layer(21, "Título", 50., 100., 300., 40.)])],
    }
}

fn setup(cx: &mut TestAppContext) -> (Entity<Moe>, &mut VisualTestContext, u64) {
    let (m, vcx) = moe_rooted(cx);
    std::fs::create_dir_all(CWD).unwrap();
    let sid = add_session(&m, vcx, "c704-design", "worker", CWD);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![CWD.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
            }
            h.current = Some(sid);
        });
    });
    (m, vcx, sid)
}

fn show(m: &Entity<Moe>, vcx: &mut VisualTestContext, sid: u64) {
    m.update_in(vcx, |m, window, cx| {
        m.design_seed(sid, seed());
        if !m.layout_mut(sid).has(Pane::Design) {
            m.toggle_pane(Pane::Design, window, cx);
        }
        cx.notify();
    });
    frames(vcx, 3);
}

#[gpui::test]
fn the_design_grid_draws_in_light_and_dark_and_switches_pages(cx: &mut TestAppContext) {
    let (m, vcx, sid) = setup(cx);
    show(&m, vcx, sid);
    for dark in [false, true] {
        let mode = if dark { "dark" } else { "light" };
        appearance(vcx, dark);
        m.update(vcx, |m, _| m.design_touch());
        frames(vcx, 1);
        // One document chip per document (more than one), one per page, and a thumbnail per frame of the page.
        for sel in ["dz-doc-d1", "dz-doc-d2", "dz-page-1", "dz-page-2", "dz-th-10", "dz-th-11", "dz-th-12"] {
            assert!(drawn(vcx, sel), "{mode}: {sel} draws");
        }
        // Unpinned open threads: the one with no pin and the one with no frame; the pinned one and the resolved one are not listed.
        assert!(drawn(vcx, "dz-unpinned-0") && drawn(vcx, "dz-unpinned-1"), "{mode}: the two unpinned threads are listed");
        assert!(!drawn(vcx, "dz-unpinned-2"), "{mode}: nothing else is listed");
        assert_eq!(m.update(vcx, |m, _| m.design_snap().page), Some(1), "{mode}: the first page is on");
        // A page chip picks the page and its first frame (none on the empty page).
        click(vcx, "dz-page-2");
        let snap = m.update(vcx, |m, _| m.design_snap());
        assert_eq!((snap.page, snap.frame), (Some(2), None), "{mode}: the empty page");
        assert!(!drawn(vcx, "dz-th-10"), "{mode}: the first page's thumbnails are gone");
        click(vcx, "dz-page-1");
        let snap = m.update(vcx, |m, _| m.design_snap());
        assert_eq!((snap.page, snap.frame), (Some(1), Some(10)), "{mode}: back to the first page, its first frame selected");
        assert!(drawn(vcx, "dz-th-12"), "{mode}: and its thumbnails");
    }
}

fn lightbox_scenario(cx: &mut TestAppContext, dark: bool) {
    let (m, vcx, sid) = setup(cx);
    show(&m, vcx, sid);
    let mode = if dark { "dark" } else { "light" };
    appearance(vcx, dark);
    m.update(vcx, |m, _| m.design_touch());
    frames(vcx, 2);
    // A click on a thumbnail opens the lightbox on that frame.
    assert!(m.update(vcx, |m, _| m.design_snap().lightbox.is_none()), "{mode}: closed at first");
    click(vcx, "dz-th-10");
    frames(vcx, 3);
    let lb = m.update(vcx, |m, _| m.design_snap().lightbox).unwrap_or_else(|| panic!("{mode}: the click opens the lightbox"));
    assert_eq!((lb.frame, lb.zoom, lb.pan), (10, 1., (0., 0.)), "{mode}: fit, no pan");
    assert!(drawn(vcx, "dz-lb-image"), "{mode}: the image area draws");
    // The pinned open thread shows a pin; the resolved one only when asked; the unpinned one never.
    assert!(drawn(vcx, "dz-pin-0"), "{mode}: the open pinned thread has a pin");
    assert!(!drawn(vcx, "dz-pin-1"), "{mode}: the resolved thread has none until shown");
    // Hovering outlines the layer under the pointer; a click picks it and shows its name under the image.
    let b = vcx.debug_bounds("dz-lb-image").expect("image");
    let at = |fx: f32, fy: f32| gpui::point(b.origin.x + b.size.width * fx, b.origin.y + b.size.height * fy);
    vcx.simulate_mouse_move(at(0.5, 0.80), None, gpui::Modifiers::none());
    frames(vcx, 1);
    assert_eq!(m.update(vcx, |m, _| m.design_snap().lightbox.and_then(|l| l.hover)), Some(20), "{mode}: the button is under the pointer");
    vcx.simulate_click(at(0.5, 0.80), gpui::Modifiers::none());
    frames(vcx, 2);
    assert_eq!(m.update(vcx, |m, _| m.design_snap().lightbox.and_then(|l| l.picked)), Some(20), "{mode}: the click picks it");
    assert!(drawn(vcx, "dz-lb-layer"), "{mode}: its name shows under the image");
    // ⌘+ zooms in and keeps the pan inside the image, ⌘- never goes below fit, ⌘0 goes back to fit.
    vcx.simulate_keystrokes("secondary-=");
    frames(vcx, 1);
    let lb = m.update(vcx, |m, _| m.design_snap().lightbox).expect("open");
    assert!(lb.zoom > 1.2 && lb.zoom < 1.3, "{mode}: one step is 1.25x, got {}", lb.zoom);
    assert!(lb.pan.0 <= 0. && lb.pan.1 <= 0., "{mode}: the pan stays inside the image: {:?}", lb.pan);
    vcx.simulate_keystrokes("secondary-- secondary--");
    frames(vcx, 1);
    assert_eq!(m.update(vcx, |m, _| m.design_snap().lightbox).expect("open").zoom, 1., "{mode}: never below fit");
    vcx.simulate_keystrokes("secondary-= secondary-= secondary-0");
    frames(vcx, 1);
    assert_eq!(m.update(vcx, |m, _| m.design_snap().lightbox).expect("open").zoom, 1., "{mode}: ⌘0 fits");
}

#[gpui::test]
fn the_lightbox_opens_hovers_picks_and_zooms_in_light(cx: &mut TestAppContext) {
    lightbox_scenario(cx, false);
}

#[gpui::test]
fn the_lightbox_opens_hovers_picks_and_zooms_in_dark(cx: &mut TestAppContext) {
    lightbox_scenario(cx, true);
}

#[gpui::test]
fn a_chip_reference_opens_the_lightbox_on_its_layer_once_the_document_is_there(cx: &mut TestAppContext) {
    let (m, vcx, sid) = setup(cx);
    show(&m, vcx, sid);
    m.update(vcx, |m, _| m.design_touch());
    let meta = moe_core::DesignMeta { doc: "d1".into(), doc_name: "App".into(), frame: 10, frame_name: "Login".into(), layer: Some((21, "Título".into())), ..Default::default() };
    m.update_in(vcx, |m, window, cx| m.design_open_ref(&meta, window, cx));
    frames(vcx, 3);
    let lb = m.update(vcx, |m, _| m.design_snap().lightbox).expect("the document and frame are there: the lightbox opens at once");
    assert_eq!(lb.frame, 10);
    assert_eq!(lb.picked, Some(21), "the chip's layer is picked from the cached boxes");
    // A chip of a document this source does not have changes nothing and opens nothing.
    m.update_in(vcx, |m, window, cx| {
        let other = moe_core::DesignMeta { doc: "nope".into(), frame: 1, ..Default::default() };
        m.design_open_ref(&other, window, cx);
    });
    frames(vcx, 2);
    assert_eq!(m.update(vcx, |m, _| m.design_snap().doc).as_deref(), Some("d1"), "an unknown document leaves the panel on its own");
}

#[gpui::test]
fn a_refresh_answer_fills_the_pane_and_a_failure_says_why(cx: &mut TestAppContext) {
    use moe_core::design::{DesignFail, DesignRead};
    use moe_ui::ui::Ui;
    let (m, vcx, sid) = setup(cx);
    show(&m, vcx, sid);
    let s = seed();
    let read = DesignRead { docs: s.docs.clone(), doc: "d1".into(), outline: s.outline.clone(), comments: s.comments.clone(), is_app: true };
    // A late answer (another scope since) changes nothing.
    m.update(vcx, |m, cx| Ui::design_refreshed(m, 99, Err(DesignFail::NoFigcraft), cx));
    assert_eq!(m.update(vcx, |m, _| m.design_snap().error), None, "an answer for an old epoch is dropped");
    // A failure says why, in the words of the language; the document already read stays on screen.
    for (fail, key) in [(DesignFail::NoFigcraft, "design-no-figcraft"), (DesignFail::NoCli, "design-no-cli")] {
        m.update(vcx, |m, cx| Ui::design_refreshed(m, 1, Err(fail), cx));
        let (got, want) = m.update(vcx, |m, _| (m.design_snap().error, moe_ui::shell::ShellReads::i18n(m).t(key)));
        assert_eq!(got, Some(want), "{key}");
        assert_eq!(m.update(vcx, |m, _| m.design_snap().page), Some(1), "the pane keeps what it had");
    }
    m.update(vcx, |m, cx| Ui::design_refreshed(m, 1, Err(DesignFail::Other("boom".into())), cx));
    assert!(m.update(vcx, |m, _| m.design_snap().error).is_some_and(|e| e.contains("boom")));
    // A good answer clears the sentence and re-picks the page and frame.
    m.update(vcx, |m, cx| Ui::design_refreshed(m, 1, Ok(read), cx));
    let snap = m.update(vcx, |m, _| m.design_snap());
    assert_eq!((snap.error, snap.page, snap.frame, snap.doc.as_deref()), (None, Some(1), Some(10), Some("d1")));
    frames(vcx, 2);
    assert!(drawn(vcx, "dz-th-10"), "and the grid draws it");
}
