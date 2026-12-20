//! Card #738: the image viewer, headless.

use super::*;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use moe_core::{FileRef, Tool, ToolStatus};

const WIN: (f32, f32) = (1400., 900.);
/// A known accent colour (RGB): the picture must come out of the decode with exactly these values.
const ACCENT: [u8; 3] = [0x3d, 0x7b, 0xd8];

/// A real PNG of `w`x`h`, filled with [`ACCENT`].
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![];
    {
        let mut enc = ::png::Encoder::new(&mut out, w, h);
        enc.set_color(::png::ColorType::Rgb);
        enc.set_depth(::png::BitDepth::Eight);
        enc.set_compression(::png::Compression::Fast);
        let mut wr = enc.write_header().expect("header");
        let row: Vec<u8> = ACCENT.iter().copied().cycle().take(w as usize * 3).collect();
        let data: Vec<u8> = row.iter().copied().cycle().take(row.len() * h as usize).collect();
        wr.write_image_data(&data).expect("pixels");
    }
    out
}

fn pic(w: u32, h: u32, name: &str) -> Pic {
    Pic { img: Img::new("image/png", png(w, h)), name: name.to_string().into(), tex: None }
}

fn labels() -> Labels {
    Labels { of: "de".into(), close: "x".into(), prev: "<".into(), next: ">".into(), copy: "c".into(), download: "d".into(), open: "o".into() }
}

fn tex_of(im: &Img) -> Arc<gpui::Image> {
    Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, im.bytes.to_vec()))
}

const TRIGGER: &str = "lightbox-test-trigger";

/// The window: something that looks like the app (a sidebar, a column), a tracked thumbnail and the viewer's layer.
struct Host;

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .child(div().debug_selector(|| "sidebar".into()).absolute().left_0().top_0().w(px(300.)).h_full())
            .child(div().absolute().left(px(600.)).top(px(300.)).w(px(160.)).h(px(100.)).child(crate::morph::tracker(TRIGGER)))
            .child(layer(cx))
    }
}

fn host(cx: &mut TestAppContext, reduce: bool) -> &mut VisualTestContext {
    cx.update(|cx| {
        gpui::component::init(cx);
        crate::motion::Motion::set_reduce(cx, reduce);
    });
    let (_, vcx) = cx.add_window_view(|_, _| Host);
    vcx.simulate_resize(gpui::size(px(WIN.0), px(WIN.1)));
    draw(vcx);
    vcx
}

fn draw(vcx: &mut VisualTestContext) {
    vcx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
}

fn settle(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    draw(vcx);
    vcx.run_until_parked();
    draw(vcx);
}

fn request(pics: &Rc<Vec<Pic>>, idx: usize) -> Request {
    let p = &pics[idx];
    Request { pics: pics.clone(), img: p.img.clone(), tex: p.tex.clone().unwrap_or_else(|| tex_of(&p.img)), name: p.name.clone(), trigger: TRIGGER.into(), labels: labels() }
}

fn gallery(n: usize) -> Rc<Vec<Pic>> {
    // Different sizes, so each has its own bytes.
    Rc::new((0..n).map(|k| pic(320 + k as u32 * 8, 200, &format!("tela{k}.png"))).collect())
}

fn snap(vcx: &mut VisualTestContext) -> Option<Snapshot> {
    vcx.update(|_, cx| snapshot(cx))
}

fn b(vcx: &mut VisualTestContext, sel: &'static str) -> Bounds<Pixels> {
    vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

fn open_at(vcx: &mut VisualTestContext, pics: &Rc<Vec<Pic>>, idx: usize) {
    let req = request(pics, idx);
    vcx.update(|w, cx| open(w, cx, req));
    settle(vcx);
}

// ---- pure ----

fn tool(title: &str, images: Vec<Img>) -> Item {
    Item::Tool(Tool { id: String::new(), title: title.into(), kind: "read".into(), status: ToolStatus::Done, command: None, output: String::new(), diffs: vec![], images, server: None, name: None, input: None, activity: None, subagent_steps: vec![] })
}

/// The gallery is every picture of the conversation in the order it shows them: a message's attachments, the pictures a tool read (named
/// after the file), an answer's pictures, then presented files that are pictures the shell read; a presented file that is no picture, or
/// that is gone, is not in it.
#[test]
fn gallery_follows_the_conversation_order() {
    let im = |n: u8| Img::new("image/png", vec![n; 4]);
    let items = vec![
        Item::User { text: "olha".into(), images: vec![im(1), im(2)], files: vec![], at: 0, system: None },
        tool("Read /w/telas/pares.png", vec![im(3)]),
        Item::Agent { text: "pronto".into(), images: vec![im(4)] },
        Item::Files {
            caption: String::new(),
            files: vec![
                FileRef { path: "/w/a.png".into(), name: "a.png".into(), ..Default::default() },
                FileRef { path: "/w/notas.md".into(), name: "notas.md".into(), ..Default::default() },
                FileRef { path: "/w/gone.png".into(), name: "gone.png".into(), ..Default::default() },
            ],
        },
    ];
    let presented = HashMap::from([
        ("/w/a.png".to_string(), Presented::Image(im(5))),
        ("/w/notas.md".to_string(), Presented::File),
        ("/w/gone.png".to_string(), Presented::Missing),
    ]);
    let g = collect(&items, &presented, "Imagem");
    let order: Vec<u8> = g.iter().map(|p| p.img.bytes[0]).collect();
    assert_eq!(order, [1, 2, 3, 4, 5]);
    let names: Vec<&str> = g.iter().map(|p| p.name.as_ref()).collect();
    assert_eq!(names, ["Imagem", "Imagem", "pares.png", "Imagem", "a.png"]);
    assert_eq!(index_of(&g, &im(4)), Some(3), "found by content too");
    assert_eq!(index_of(&g, &im(9)), None);
}

#[test]
fn the_rollback_switch_only_turns_off_on_an_explicit_no() {
    assert!(enabled_from(None));
    assert!(enabled_from(Some("1")));
    for off in ["0", "false", "off", " 0 "] {
        assert!(!enabled_from(Some(off)), "{off}");
    }
}

#[test]
fn counter_reads_n_of_total() {
    assert_eq!(counter(2, 7, "de"), "3 de 7");
}

/// A 2560 px export fits the slot (never enlarged); a small picture keeps its size and its toggle zooms in.
#[test]
fn fit_and_toggle() {
    let slot = slot(WIN, true);
    let s = fit_scale((2560., 1600.), slot);
    assert!((2560. * s - slot.0).abs() < 0.5 || (1600. * s - slot.1).abs() < 0.5, "touches the slot");
    assert!(2560. * s <= slot.0 + 0.5 && 1600. * s <= slot.1 + 0.5);
    assert_eq!(toggle_target(s), 1.);
    assert_eq!(fit_scale((200., 100.), slot), 1.);
    assert_eq!(toggle_target(1.), 2.);
}

/// Zooming keeps the picture's point under the pointer; the pan never leaves an empty band and centres a picture smaller than the window.
#[test]
fn zoom_keeps_the_point_under_the_pointer_and_pan_is_clamped() {
    let view = WIN;
    let (s, s2) = (0.4, 1.);
    let at = (900., 300.);
    let pan = zoom_pan(at, view, (0., 0.), s, s2);
    // The picture point under `at` before and after.
    let u = |pan: (f32, f32), s: f32| ((at.0 - view.0 / 2. - pan.0) / s, (at.1 - view.1 / 2. - pan.1) / s);
    let (a, b) = (u((0., 0.), s), u(pan, s2));
    assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3);
    assert_eq!(clamp_pan((500., -500.), (2000., 800.), view), (300., 0.));
    assert_eq!(clamp_pan((-5000., 0.), (2000., 1300.), view), (-300., 0.));
}

// ---- headless ----

/// The overlay is drawn on the first frame after the click: the scrim over the whole window (the sidebar too), the picture growing
/// from the thumbnail (its first rect is the thumbnail's), the chrome; then it lands at the fitted size, far larger than the old dialog's.
#[gpui::test]
fn opens_in_the_click_frame_over_the_whole_window(cx: &mut TestAppContext) {
    let vcx = host(cx, false);
    let pics = Rc::new(vec![pic(2560, 1600, "export.png")]);
    let req = request(&pics, 0);
    vcx.update(|w, cx| {
        open(w, cx, req);
        w.draw(cx).clear(cx);
    });
    let s = snap(vcx).expect("open");
    assert!(s.first_frame.is_some(), "drawn in the frame of the click");
    let window = Bounds::new(point(px(0.), px(0.)), gpui::size(px(WIN.0), px(WIN.1)));
    assert_eq!(b(vcx, "lightbox-scrim"), window, "the scrim covers the whole window");
    assert!(b(vcx, "lightbox-scrim").contains(&b(vcx, "sidebar").center()), "the sidebar is under it");
    let first = b(vcx, "lightbox-image");
    let thumb = crate::morph::tracked(TRIGGER).expect("thumbnail painted");
    assert!((f32::from(first.origin.x - thumb.origin.x)).abs() < 2. && (f32::from(first.size.width - thumb.size.width)).abs() < 2., "grows from the thumbnail: {first:?} vs {thumb:?}");
    // Lands (the motion runs on the wall clock).
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        draw(vcx);
    }
    settle(vcx);
    let landed = b(vcx, "lightbox-image");
    let slot = slot(WIN, false);
    let (w, h) = (f32::from(landed.size.width), f32::from(landed.size.height));
    assert!(((w - slot.0).abs() < 1. || (h - slot.1).abs() < 1.) && w <= slot.0 + 1. && h <= slot.1 + 1., "fits the window: {landed:?} vs slot {slot:?}");
    assert!((w / h - 1.6).abs() < 0.01, "not distorted");
    assert!(f32::from(landed.size.width) > 780., "larger than the old dialog's picture");
    assert!((f32::from(landed.center().x) - WIN.0 / 2.).abs() < 1. && (f32::from(landed.center().y) - WIN.1 / 2.).abs() < 1., "centred");
}

/// The picture is the last thing drawn where it is: no chrome box overlaps it at the fitted size, the scrim is under it and it is drawn at
/// full opacity. And its decode keeps the exact colour of the file (an accent pill stays that accent).
#[gpui::test]
fn the_picture_keeps_its_colours_and_nothing_covers_it(cx: &mut TestAppContext) {
    let vcx = host(cx, true);
    let pics = Rc::new((0..3).map(|k| pic(2560 - k * 40, 1600, &format!("e{k}.png"))).collect::<Vec<_>>());
    open_at(vcx, &pics, 1);
    let picture = b(vcx, "lightbox-image");
    for sel in ["lightbox-name", "lightbox-counter", "lightbox-close", "lightbox-copy", "lightbox-download", "lightbox-open", "lightbox-prev", "lightbox-next", "lightbox-peek-prev", "lightbox-peek-next"] {
        let c = b(vcx, sel);
        assert!(!c.intersects(&picture), "{sel} {c:?} overlaps the picture {picture:?}");
    }
    assert!(vcx.debug_bounds("lightbox-full").is_some(), "the full decode is drawn");
    // The decode itself: the pixel at the centre is the file's colour, untouched (BGRA).
    let full = vcx.update(|_, cx| {
        let g = cx.try_global::<LayerGlobal>().expect("layer").0.clone();
        g.read(cx).open.as_ref().and_then(|o| o.full.get(&1).cloned())
    });
    let full = full.expect("decoded");
    let sz = full.size(0);
    let bytes = full.as_bytes(0).expect("frame");
    let at = ((sz.height.0 as usize / 2) * sz.width.0 as usize + sz.width.0 as usize / 2) * 4;
    assert_eq!([bytes[at + 2], bytes[at + 1], bytes[at], bytes[at + 3]], [ACCENT[0], ACCENT[1], ACCENT[2], 255]);
}

/// ← and → move through the gallery and the counter follows, the ends stop; Esc closes. secondary-0 toggles fit and 100%.
#[gpui::test]
fn keyboard_moves_zooms_and_closes(cx: &mut TestAppContext) {
    let vcx = host(cx, true);
    let pics = gallery(7);
    open_at(vcx, &pics, 2);
    assert_eq!(snap(vcx).map(|s| (s.idx, s.total, s.name)), Some((2, 7, "tela2.png".into())));
    vcx.simulate_keystrokes("right");
    draw(vcx);
    assert_eq!(snap(vcx).map(|s| s.idx), Some(3));
    vcx.simulate_keystrokes("left left left left");
    draw(vcx);
    assert_eq!(snap(vcx).map(|s| s.idx), Some(0), "stops at the first");
    // A small picture: the toggle doubles it, and toggles back.
    vcx.simulate_keystrokes("secondary-0");
    draw(vcx);
    assert_eq!(snap(vcx).and_then(|s| s.scale), Some(2.));
    vcx.simulate_keystrokes("secondary-0");
    draw(vcx);
    assert!(snap(vcx).is_some_and(|s| s.fit));
    vcx.simulate_keystrokes("escape");
    draw(vcx);
    assert_eq!(snap(vcx), None, "Esc closes");
}

/// The arrows and the neighbours step too; a click outside the picture closes, the close button closes.
#[gpui::test]
fn clicks_step_and_close(cx: &mut TestAppContext) {
    let vcx = host(cx, true);
    let pics = gallery(4);
    open_at(vcx, &pics, 1);
    let at = b(vcx, "lightbox-next").center();
    vcx.simulate_click(at, Modifiers::none());
    settle(vcx);
    assert_eq!(snap(vcx).map(|s| s.idx), Some(2));
    // The part of the neighbour that shows, at the window's left edge.
    let peek = b(vcx, "lightbox-peek-prev");
    assert!(peek.right() > px(40.), "it peeks in: {peek:?}");
    vcx.simulate_click(point(peek.right() - px(20.), peek.center().y), Modifiers::none());
    settle(vcx);
    assert_eq!(snap(vcx).map(|s| s.idx), Some(1), "a neighbour is a way there");
    // Outside: the scrim at the top middle.
    vcx.simulate_click(point(px(WIN.0 / 2.), px(10.)), Modifiers::none());
    settle(vcx);
    assert_eq!(snap(vcx), None, "a click outside closes");
    open_at(vcx, &pics, 0);
    let at = b(vcx, "lightbox-close").center();
    vcx.simulate_click(at, Modifiers::none());
    settle(vcx);
    assert_eq!(snap(vcx), None, "× closes");
}

/// A click on the picture toggles 100% at the pointer, a drag pans it (and is no click), the wheel zooms, never below the fit.
#[gpui::test]
fn click_drag_and_wheel_zoom(cx: &mut TestAppContext) {
    let vcx = host(cx, true);
    let pics = Rc::new(vec![pic(2560, 1600, "export.png")]);
    open_at(vcx, &pics, 0);
    let c = b(vcx, "lightbox-image").center();
    let at = point(c.x + px(200.), c.y);
    vcx.simulate_click(at, Modifiers::none());
    settle(vcx);
    let s = snap(vcx).expect("open");
    assert_eq!(s.scale, Some(1.), "100%");
    assert!(s.pan.0 < 0., "zoomed at the pointer, right of the centre");
    // Drag left by 100 px: the picture follows; the release is not a click (it stays at 100%).
    let pan0 = s.pan;
    vcx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(point(at.x - px(100.), at.y), Some(MouseButton::Left), Modifiers::none());
    vcx.simulate_mouse_up(point(at.x - px(100.), at.y), MouseButton::Left, Modifiers::none());
    settle(vcx);
    let s = snap(vcx).expect("open");
    assert_eq!(s.scale, Some(1.), "a drag is no click");
    assert!((s.pan.0 - (pan0.0 - 100.)).abs() < 0.5, "panned: {:?} → {:?}", pan0, s.pan);
    // Back to fit, then the wheel zooms in at the pointer and out to the fit, never past it.
    vcx.simulate_keystrokes("secondary-0");
    draw(vcx);
    let wheel = |vcx: &mut VisualTestContext, dy: f32| {
        vcx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(dy))), modifiers: Modifiers::none(), touch_phase: gpui::TouchPhase::Moved, source: gpui::ScrollSource::Pointer });
        draw(vcx);
    };
    wheel(vcx, 120.);
    let s = snap(vcx).expect("open");
    assert!(s.scale.is_some_and(|k| k > 0.41), "zoomed in: {:?}", s.scale);
    for _ in 0..20 {
        wheel(vcx, -400.);
    }
    assert!(snap(vcx).is_some_and(|s| s.fit), "never below the fit");
}

/// Only the picture and its two neighbours are held and decoded; moving on drops the far one.
#[gpui::test]
fn preloads_only_the_neighbours(cx: &mut TestAppContext) {
    let vcx = host(cx, true);
    let pics = gallery(7);
    open_at(vcx, &pics, 3);
    let s = snap(vcx).expect("open");
    assert_eq!(s.textures, [2, 3, 4]);
    assert_eq!(s.decoded, [2, 3, 4], "the neighbours are decoded ahead");
    vcx.simulate_keystrokes("right");
    settle(vcx);
    let s = snap(vcx).expect("open");
    assert_eq!(s.textures, [3, 4, 5]);
    assert_eq!(s.decoded, [3, 4, 5]);
}

/// No decode on the UI thread: on the frame that opens a large picture, its full decode has not run (the thumbnail stands in); it lands
/// only when the background executor runs, and then replaces the placeholder.
#[gpui::test]
fn the_full_decode_runs_off_the_ui_thread(cx: &mut TestAppContext) {
    let vcx = host(cx, true);
    let pics = Rc::new(vec![pic(4000, 3000, "big.png")]);
    let req = request(&pics, 0);
    let t0 = crate::time::Instant::now();
    vcx.update(|w, cx| {
        open(w, cx, req);
        w.draw(cx).clear(cx);
    });
    let frame = t0.elapsed();
    assert!(vcx.debug_bounds("lightbox-loading").is_some(), "the thumbnail stands in");
    assert!(vcx.debug_bounds("lightbox-full").is_none(), "nothing was decoded on the UI thread");
    assert_eq!(snap(vcx).map(|s| s.decoded), Some(vec![]));
    settle(vcx);
    assert!(vcx.debug_bounds("lightbox-full").is_some(), "the decode landed and swapped in");
    assert!(vcx.debug_bounds("lightbox-loading").is_none());
    eprintln!("card 738: open + first frame with a 4000x3000 picture took {:.1} ms (no decode in it)", frame.as_secs_f64() * 1000.);
}

/// Before and after (card #738's numbers): the old dialog shows its picture only once the morph has landed (a frame to measure the
/// hidden dialog, then 280 ms); the viewer is on screen in the frame of the click.
#[gpui::test]
fn open_latency_before_and_after(cx: &mut TestAppContext) {
    // Before: the old dialog, through its own harness (Root and the morph layer).
    let vcx = crate::morph::testkit::host(cx, gpui::size(px(WIN.0), px(WIN.1)));
    let im = Img::new("image/png", png(2560, 1600));
    let tex = tex_of(&im);
    let t0 = crate::time::Instant::now();
    crate::morph::testkit::open(vcx, |w, cx| crate::iobox::open_image_dialog(w, cx, crate::morph::testkit::TRIGGER, tex, im.clone(), "t".into(), "o".into(), "d".into()));
    let mut frames = 0;
    let mut landed = false;
    // Bounded by time, not by polls: under a loaded gate a poll can take long (the morph itself runs on the wall clock).
    while t0.elapsed() < std::time::Duration::from_secs(5) {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        frames += 1;
        vcx.run_until_parked();
        if vcx.debug_bounds("morph-picture").is_some() && vcx.debug_bounds("dialog-0").is_some() {
            // The dialog is laid out from the first frame but hidden; it shows once the morph lands.
            let shown = vcx.update(|_, cx| {
                let l = crate::morph::layer(cx);
                l.downcast::<crate::morph::MorphLayer>().is_ok_and(|l| l.read(cx).landed_or_idle())
            });
            if shown {
                landed = true;
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let before = t0.elapsed();
    assert!(landed, "the old dialog landed");
    // Not `frames > 1`: the morph runs on the wall clock, and on a loaded gate the first draw can come after its 280 ms are over (the
    // number is only reported below).
    assert!(frames >= 1);
    eprintln!("card 738 before: the old dialog showed its picture after {frames} frames, {:.0} ms", before.as_secs_f64() * 1000.);
}

#[gpui::test]
fn open_latency_after(cx: &mut TestAppContext) {
    let vcx = host(cx, false);
    let pics = Rc::new(vec![pic(2560, 1600, "export.png")]);
    let req = request(&pics, 0);
    let t0 = crate::time::Instant::now();
    vcx.update(|w, cx| {
        open(w, cx, req);
        w.draw(cx).clear(cx);
    });
    let first = t0.elapsed();
    assert!(vcx.debug_bounds("lightbox-image").is_some(), "on screen in the first frame");
    eprintln!("card 738 after: the viewer was on screen after 1 frame, {:.1} ms (motion from the thumbnail: {} ms)", first.as_secs_f64() * 1000., OPEN.as_millis());
}
