//! Shared-element "morph" transitions (card #311).
//!
//! A trigger (a button, an image thumbnail) grows into the dialog it opens, and shrinks back on
//! close. `gpui_component`'s `Dialog` has only its own entrance (`DialogEntrance`) and does not
//! expose its progress, so we wrap it instead of driving it:
//!
//! * **Open**: the real dialog opens at once (so focus, Esc and the focus trap are the real
//!   ones) but hidden (`Visibility::Hidden`, no backdrop: it is still laid out, so we can measure
//!   it). A [`MorphLayer`] on top draws the moving element from the trigger's rect to the
//!   dialog's rect, plus a fading backdrop. When it lands the dialog becomes visible with its own
//!   backdrop and the layer clears in the same step: exactly one of the two is ever visible.
//!   (`Dialog::opacity` cannot hide it: the library's surface applies its own opacity after ours.)
//! * **Close**: the dialog is removed in one frame (`DialogEntrance::None`). A drop guard on the
//!   dialog's builder tells the layer, which reverses the morph from wherever it was (so closing
//!   mid-open does not jump). Esc, ×, click-outside all go through the library, unchanged.
//! * **Reduce motion** (`cx.reduce_motion()` or [`crate::motion::Motion`], read once per open): no morph, the real dialog
//!   opens immediately.
//! * If the trigger no longer exists or is off screen at close, the panel fades out in place.
//!
//! Known limit: a trigger's rect is remembered from its last paint; an element that was removed
//! without ever being painted again is detected only if its last rect is off screen.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use crate::time::Instant;

use gpui::{
    AnyElement, AnyView, App, AppContext as _, AsyncApp, Bounds, Context, Entity, Global, Hsla, IntoElement, Pixels, Render,
    SharedString, Window, canvas, deferred, div, img, point, prelude::*, px, size,
};
use gpui::component::{ActiveTheme as _, WindowExt as _, dialog::{Dialog, DialogEntrance}};

pub const OPEN_MS: u64 = 280;
pub const CLOSE_MS: u64 = 220;
/// Corner radius of a trigger (buttons, thumbnails) and of a dialog frame.
const FROM_RADIUS: f32 = 8.;
const TO_RADIUS: f32 = 10.;
/// The dialog surface's own padding above the title and below the body (`gpui_component`'s
/// default) and its 1 px border: the only things between what we measure and the surface edge.
const DIALOG_PAD: f32 = 16.;
const DIALOG_BORDER: f32 = 1.;
/// The body's box reaches this far into the padding below it (the library's focus-ring bleed:
/// negative margin on the body wrapper).
const BODY_BLEED: f32 = 3.;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The moving element's rect and corner radius at progress `t` (clamped to 0..=1; linear: easing
/// is the [`Timeline`]'s job so this stays monotonic and testable).
pub fn morph_frame(from: Bounds<Pixels>, to: Bounds<Pixels>, t: f32) -> (Bounds<Pixels>, Pixels) {
    let t = if t.is_nan() { 0. } else { t.clamp(0., 1.) };
    let l = |a: Pixels, b: Pixels| px(lerp(f32::from(a), f32::from(b), t));
    let b = Bounds::new(point(l(from.origin.x, to.origin.x), l(from.origin.y, to.origin.y)), size(l(from.size.width, to.size.width), l(from.size.height, to.size.height)));
    let max_r = f32::from(b.size.width.min(b.size.height)) / 2.;
    (b, px(lerp(FROM_RADIUS, TO_RADIUS, t).min(max_r.max(0.))))
}

/// Eased progress between two values over a duration. A reversal starts at the current value,
/// so the element never jumps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timeline {
    from: f32,
    to: f32,
    secs: f32,
}

impl Timeline {
    pub fn open() -> Self {
        Self { from: 0., to: 1., secs: OPEN_MS as f32 / 1000. }
    }
    /// A close starting at `from` (1.0 for a landed dialog, less when interrupted mid-open).
    pub fn close_from(from: f32) -> Self {
        let from = from.clamp(0., 1.);
        Self { from, to: 0., secs: CLOSE_MS as f32 / 1000. * from.max(0.3) }
    }
    pub fn at(&self, elapsed: f32) -> f32 {
        let u = (elapsed / self.secs).clamp(0., 1.);
        lerp(self.from, self.to, crate::motion::ease_move(u))
    }
    pub fn done(&self, elapsed: f32) -> bool {
        elapsed >= self.secs
    }
}

/// Where the dialog surface lands, from what the hidden dialog measured of itself: the body's
/// visible box `body` (its width spans the surface's inner width, its bottom is the surface's
/// bottom less padding) and the title's top `title_top`. Nothing is predicted from the viewport:
/// the library's margin, offsets, snapping and window padding are already in those numbers.
fn panel_rect(body: Bounds<Pixels>, title_top: Pixels) -> Bounds<Pixels> {
    let inset = px(DIALOG_BORDER);
    let top = title_top - px(DIALOG_PAD) - inset;
    let bottom = body.bottom() + px(DIALOG_PAD) + inset - px(BODY_BLEED);
    Bounds::new(point(body.origin.x - inset, top), size(body.size.width + inset * 2., (bottom - top).max(px(0.))))
}

/// The size a picture of `natural` pixels takes in a box of at most `max` (w, h): aspect kept,
/// never enlarged past its natural size (object-fit: contain, scale-down).
pub fn fit_size(natural: (f32, f32), max: (f32, f32)) -> (f32, f32) {
    let (w, h) = natural;
    if w <= 0. || h <= 0. || max.0 <= 0. || max.1 <= 0. {
        return (w.max(0.), h.max(0.));
    }
    let k = (max.0 / w).min(max.1 / h).min(1.);
    (w * k, h * k)
}

/// The largest rect of aspect `(w, h)` centred in `container` (what `ObjectFit::Contain` paints).
fn contain_rect(container: Bounds<Pixels>, aspect: Option<(f32, f32)>) -> Bounds<Pixels> {
    let Some((w, h)) = aspect.filter(|(w, h)| *w > 0. && *h > 0.) else { return container };
    let (cw, ch) = (f32::from(container.size.width), f32::from(container.size.height));
    let k = (cw / w).min(ch / h);
    let (nw, nh) = (w * k, h * k);
    Bounds::new(
        point(container.origin.x + px((cw - nw) / 2.), container.origin.y + px((ch - nh) / 2.)),
        size(px(nw), px(nh)),
    )
}

// ---- trigger rects -----------------------------------------------------------------------

thread_local! {
    static RECTS: RefCell<HashMap<SharedString, Bounds<Pixels>>> = RefCell::new(HashMap::new());
}

/// An invisible child that records its parent's window bounds under `key` on every paint. The
/// parent must be `.relative()` (the probe is absolute and fills it).
pub fn tracker(key: impl Into<SharedString>) -> impl IntoElement {
    let key: SharedString = key.into();
    canvas(
        move |b, _, _| {
            RECTS.with(|r| {
                let mut r = r.borrow_mut();
                if r.len() > 512 {
                    r.clear();
                }
                r.insert(key.clone(), b);
            });
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

pub(crate) fn tracked(key: &str) -> Option<Bounds<Pixels>> {
    RECTS.with(|r| r.borrow().get(key).copied())
}

fn on_screen(b: Bounds<Pixels>, window: &Window) -> bool {
    let v = Bounds::new(point(px(0.), px(0.)), window.viewport_size());
    b.size.width > px(0.) && b.size.height > px(0.) && v.intersects(&b)
}

// ---- the layer ---------------------------------------------------------------------------

/// What moves.
#[derive(Clone)]
pub enum Kind {
    /// A dialog frame filled with `bg`, sized by what the dialog measures (see [`Probe::title`]).
    Panel { bg: Hsla },
    /// The picture itself; `aspect` is its natural size, used to fit it in the lightbox.
    Image { texture: Arc<gpui::Image>, aspect: Option<(f32, f32)> },
}

/// State shared between the layer and the dialog's builder.
#[derive(Default)]
struct Shared {
    /// True while the morph runs: the dialog stays hidden and backdrop-less.
    animating: Cell<bool>,
    /// Width the dialog's content area measured at its last layout (0 = not yet).
    avail_w: Cell<f32>,
    /// The body's visible box (panel) or the picture box (image), window coordinates.
    probe: Cell<Option<Bounds<Pixels>>>,
    /// Top of the dialog's title (panel), window coordinates.
    title_top: Cell<Option<Pixels>>,
}

/// Passed to the dialog builder so an image lightbox can mark its picture box.
pub struct Probe(Rc<Shared>);

impl Probe {
    /// The content width measured at the last layout, or `fallback` before the first one.
    pub fn avail_w(&self, fallback: f32) -> f32 {
        let w = self.0.avail_w.get();
        if w > 0. { w } else { fallback }
    }

    /// An absolute child that records its parent's width: the room the picture can take.
    pub fn mark_avail(&self) -> impl IntoElement + use<> {
        let s = self.0.clone();
        canvas(move |b, _, _| s.avail_w.set(f32::from(b.size.width)), |_, (), _, _| {}).absolute().top_0().left_0().size_full()
    }

    /// Wraps the dialog's title so its top is measured (panel kind: the surface starts a padding
    /// above it). The wrapper adds nothing visible.
    pub fn title<T: IntoElement>(&self, title: T) -> impl IntoElement + use<T> {
        let s = self.0.clone();
        let mark = canvas(move |b, _, _| s.title_top.set(Some(b.origin.y)), |_, (), _, _| {}).absolute().top_0().left_0().size_full();
        div().relative().child(title).child(mark)
    }

    /// Like [`Self::mark_box`], clipped to what the dialog shows of it: a body taller than the
    /// window is cut by the surface (`max_h`), and only the visible part is the surface's.
    fn mark_body(&self) -> impl IntoElement + use<> {
        let s = self.0.clone();
        canvas(move |b, window, _| s.probe.set(Some(b.intersect(&window.content_mask().bounds))), |_, (), _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    }

    /// An absolute child that records its parent's bounds as the morph target (image kind).
    pub fn mark_box(&self) -> impl IntoElement + use<> {
        let s = self.0.clone();
        canvas(move |b, _, _| s.probe.set(Some(b)), |_, (), _, _| {}).absolute().top_0().left_0().size_full()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Opening,
    /// The open finished: the real dialog is showing, the layer is idle but remembers the
    /// rects so a close can reverse from the landed state.
    Landed,
    Closing,
    /// Everything finished and the layer was cleared: nothing is drawn.
    Done,
}

impl Phase {
    /// The moving element is drawn.
    fn overlay_visible(self) -> bool {
        matches!(self, Phase::Opening | Phase::Closing)
    }
    /// The real dialog is shown (hidden while the morph opens; gone as soon as a close starts).
    fn dialog_visible(self) -> bool {
        self == Phase::Landed
    }
    /// The phase after the running motion finished.
    fn finished(self) -> Phase {
        match self {
            Phase::Opening => Phase::Landed,
            Phase::Landed | Phase::Closing | Phase::Done => Phase::Done,
        }
    }
}

struct Active {
    kind: Kind,
    shared: Rc<Shared>,
    trigger_key: SharedString,
    from: Bounds<Pixels>,
    to: Option<Bounds<Pixels>>,
    phase: Phase,
    timeline: Timeline,
    started: Option<Instant>,
    /// The trigger is gone: fade in place instead of travelling.
    fade_only: bool,
    /// The close-time trigger check has run.
    checked: bool,
}

pub struct MorphLayer {
    active: Option<Active>,
}

struct LayerGlobal(Entity<MorphLayer>);
impl Global for LayerGlobal {}

/// The layer entity (created on first use); `Moe::render` mounts it.
pub fn layer(cx: &mut App) -> AnyView {
    if let Some(g) = cx.try_global::<LayerGlobal>() {
        return g.0.clone().into();
    }
    let e = cx.new(|_| MorphLayer { active: None });
    cx.set_global(LayerGlobal(e.clone()));
    e.into()
}

/// Tells the layer the dialog is gone, from the builder's drop (no `App` there: deferred).
struct CloseGuard {
    app: AsyncApp,
    layer: Entity<MorphLayer>,
    id: u64,
}

impl Drop for CloseGuard {
    fn drop(&mut self) {
        let (layer, id) = (self.layer.clone(), self.id);
        self.app
            .spawn(async move |cx| {
                layer.update(cx, |l, cx| l.dialog_closed(id, cx));
            })
            .detach();
    }
}

thread_local! {
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
    static CURRENT_ID: Cell<u64> = const { Cell::new(0) };
}

/// Opens a dialog that morphs out of the element tracked under `trigger` (see [`tracker`]).
/// `build` is the same builder `open_dialog` takes, plus the [`Probe`]. Falls back to a plain
/// `open_dialog` with Reduce motion on or when the trigger's rect is unknown.
pub fn open<F>(window: &mut Window, cx: &mut App, trigger: &str, kind: Kind, build: F)
where
    F: Fn(Dialog, &mut Window, &mut App, &Probe) -> Dialog + 'static,
{
    let from = tracked(trigger).filter(|b| on_screen(*b, window));
    // Moe's own switch counts too (the mirrored system setting, `MOE_REDUCE_MOTION=1`, the tests): the morph runs on the wall clock.
    let reduced = cx.reduce_motion() || crate::motion::Motion::reduce(cx);
    let Some(from) = from.filter(|_| !reduced) else {
        tracing::debug!(trigger, reduced, "morph skipped, plain dialog");
        let probe = Probe(Rc::new(Shared::default()));
        crate::iobox::open_dialog_with(window, cx, move |d, w, cx| build(d, w, cx, &probe));
        return;
    };
    let Ok(layer_e) = layer(cx).downcast::<MorphLayer>() else { return };
    let id = NEXT_ID.with(|n| {
        let v = n.get();
        n.set(v + 1);
        v
    });
    CURRENT_ID.with(|c| c.set(id));
    let shared = Rc::new(Shared::default());
    shared.animating.set(true);
    let panel = matches!(kind, Kind::Panel { .. });
    layer_e.update(cx, |l, cx| {
        l.active = Some(Active {
            kind,
            shared: shared.clone(),
            trigger_key: trigger.to_string().into(),
            from,
            to: None,
            phase: Phase::Opening,
            timeline: Timeline::open(),
            started: None,
            fade_only: false,
            checked: false,
        });
        cx.notify();
    });
    tracing::info!(trigger, panel, "morph open");
    let guard = Rc::new(CloseGuard { app: cx.to_async(), layer: layer_e, id });
    let probe = Probe(shared.clone());
    window.open_dialog(cx, move |d, w, cx| {
        let _keep = &guard;
        let mut d = build(d, w, cx, &probe).entrance(DialogEntrance::None);
        if panel {
            // Fills the body's visible box (absolute, so it takes no room): where the dialog
            // really laid its content, whatever the library did to the viewport.
            d = d.child(probe.mark_body());
        }
        if probe.0.animating.get() {
            d = d.overlay(false);
            d.style().visibility = Some(gpui::Visibility::Hidden);
        }
        d
    });
}

/// Progress a close starts from, or `None` when there is nothing to reverse: mid-open it is the
/// open's current frame (so no jump), landed it is 1.0, and it needs a measured target.
fn close_start(phase: Phase, timeline: Timeline, elapsed: f32, has_target: bool) -> Option<f32> {
    if !has_target {
        return None;
    }
    match phase {
        Phase::Opening => Some(timeline.at(elapsed)),
        Phase::Landed => Some(1.),
        Phase::Closing | Phase::Done => None,
    }
}

impl MorphLayer {
    /// The morph has landed (the real dialog shows) or nothing runs: what a latency measure waits for (card #738).
    #[cfg(test)]
    pub fn landed_or_idle(&self) -> bool {
        self.active.as_ref().is_none_or(|a| a.phase == Phase::Landed)
    }

    fn dialog_closed(&mut self, id: u64, cx: &mut Context<Self>) {
        // A newer dialog replaced the one that just closed: nothing to reverse.
        if CURRENT_ID.with(Cell::get) != id {
            return;
        }
        let Some(a) = self.active.as_mut() else {
            return;
        };
        let now = Instant::now();
        let elapsed = a.started.map_or(0., |s| now.duration_since(s).as_secs_f32());
        let Some(p) = close_start(a.phase, a.timeline, elapsed, a.to.is_some()) else {
            // Closed before the target was ever measured, or twice: drop it.
            self.active = None;
            cx.notify();
            return;
        };
        let Some(to) = a.to else { return };
        a.phase = Phase::Closing;
        a.timeline = Timeline::close_from(p);
        a.started = Some(now);
        a.shared.animating.set(false);
        a.to = Some(to);
        tracing::info!(from_progress = p, "morph close");
        cx.notify();
    }
}

impl Render for MorphLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(a) = self.active.as_mut() else {
            return div().into_any_element();
        };
        if !a.phase.overlay_visible() {
            return div().into_any_element();
        }
        // The target follows the hidden dialog's last layout (content measured late, the picture
        // resized once the content width is known) until the morph lands.
        if a.to.is_none() || a.phase == Phase::Opening {
            let measured = a.shared.probe.get().and_then(|p| match &a.kind {
                Kind::Panel { .. } => a.shared.title_top.get().map(|t| panel_rect(p, t)),
                Kind::Image { aspect, .. } => Some(contain_rect(p, *aspect)),
            });
            if measured.is_some() {
                a.to = measured;
            }
        }
        let Some(to) = a.to else {
            // Waiting for the first layout of the hidden dialog.
            window.on_next_frame(|w, _| w.refresh());
            return div().into_any_element();
        };
        let started = *a.started.get_or_insert_with(Instant::now);
        let elapsed = Instant::now().duration_since(started).as_secs_f32();
        let t = a.timeline.at(elapsed);
        let finished = a.timeline.done(elapsed);

        if a.phase == Phase::Closing && !a.checked {
            a.checked = true;
            // Does the trigger still exist and show? If not, fade in place.
            a.fade_only = !tracked(&a.trigger_key).is_some_and(|b| on_screen(b, window));
            if let Some(b) = tracked(&a.trigger_key).filter(|b| on_screen(*b, window)) {
                a.from = b;
            }
        }

        let (rect, radius) = if a.fade_only { (to, px(TO_RADIUS)) } else { morph_frame(a.from, to, t) };
        let rect = if a.phase == Phase::Opening && a.fade_only { to } else { rect };
        let backdrop = cx.theme().overlay;
        let theme_border = cx.theme().border;
        // The moving element is opaque; it only fades when the trigger is gone (close in place).
        let moving_alpha = if a.phase == Phase::Closing && a.fade_only { t } else { 1. };
        let moving: AnyElement = match &a.kind {
            Kind::Panel { bg, .. } => div().absolute().left(rect.origin.x).top(rect.origin.y).w(rect.size.width).h(rect.size.height).rounded(radius).bg(*bg).border_1().border_color(theme_border).opacity(moving_alpha).into_any_element(),
            Kind::Image { texture, .. } => img(texture.clone()).absolute().left(rect.origin.x).top(rect.origin.y).w(rect.size.width).h(rect.size.height).rounded(radius).object_fit(gpui::ObjectFit::Cover).opacity(moving_alpha).into_any_element(),
        };
        let blocking = a.phase == Phase::Opening;
        let phase = a.phase;

        if finished {
            let next = phase.finished();
            if next.dialog_visible() {
                a.shared.animating.set(false);
            }
            if next == Phase::Done {
                self.active = None;
            } else {
                a.phase = next;
            }
            window.refresh();
        } else {
            window.on_next_frame(|w, _| w.refresh());
        }
        deferred(
            div()
                .absolute()
                .size_full()
                .when(blocking, gpui::InteractiveElement::occlude)
                .child(div().absolute().top_0().left_0().size_full().bg(backdrop.opacity(t)))
                .child(moving),
        )
        .with_priority(100)
        .into_any_element()
    }
}

/// Headless harness shared by the morph tests (here and in the dialogs that use it).
#[cfg(test)]
pub mod testkit {
    use super::*;
    use gpui::{Context, TestAppContext, VisualTestContext};
    use gpui::component::Root;

    pub const TRIGGER: &str = "testkit-trigger";

    pub struct Host;

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(div().absolute().left(px(10.)).top(px(10.)).w(px(100.)).h(px(30.)).relative().child(tracker(TRIGGER)))
                .child(layer(cx))
        }
    }

    /// A window of `win` size with Root (dialogs), the morph layer and a tracked trigger, drawn once.
    pub fn host(cx: &mut TestAppContext, win: gpui::Size<Pixels>) -> &mut VisualTestContext {
        cx.update(gpui::component::init);
        let (_, vcx) = cx.add_window_view(|w, cx| {
            let v = cx.new(|_| Host);
            Root::new(v, w, cx)
        });
        vcx.simulate_resize(win);
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx
    }

    pub fn open(vcx: &mut VisualTestContext, f: impl FnOnce(&mut Window, &mut App)) {
        vcx.update(|w, cx| f(w, cx));
    }

    /// Draws until the morph has landed (it runs on wall-clock time) and returns its target rect.
    pub fn land(vcx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        for _ in 0..80 {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            vcx.run_until_parked();
            if target(vcx).is_some() && landed(vcx) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        target(vcx)
    }

    fn state(vcx: &mut VisualTestContext) -> Option<(Option<Bounds<Pixels>>, Phase)> {
        vcx.update(|_, cx| {
            let l = layer(cx).downcast::<MorphLayer>().ok()?;
            l.read(cx).active.as_ref().map(|a| (a.to, a.phase))
        })
    }
    pub fn target(vcx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        state(vcx).and_then(|s| s.0)
    }
    fn landed(vcx: &mut VisualTestContext) -> bool {
        state(vcx).is_some_and(|s| s.1 == Phase::Landed)
    }

    /// Same rect within 1 px on every edge.
    pub fn assert_close(a: Bounds<Pixels>, b: Bounds<Pixels>, what: &str) {
        let d = |x: Pixels, y: Pixels| f32::from(x - y).abs();
        let ok = d(a.origin.x, b.origin.x) <= 1. && d(a.origin.y, b.origin.y) <= 1. && d(a.size.width, b.size.width) <= 1. && d(a.size.height, b.size.height) <= 1.;
        assert!(ok, "{what}: morph target {a:?} vs painted {b:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn frame_endpoints() {
        let (from, to) = (b(10., 20., 100., 30.), b(200., 80., 560., 400.));
        let (f0, r0) = morph_frame(from, to, 0.);
        let (f1, r1) = morph_frame(from, to, 1.);
        assert_eq!(f0, from);
        assert_eq!(f1, to);
        assert_eq!(r0, px(FROM_RADIUS));
        assert_eq!(r1, px(TO_RADIUS));
    }

    #[test]
    fn frame_is_clamped() {
        let (from, to) = (b(0., 0., 50., 50.), b(100., 100., 300., 300.));
        assert_eq!(morph_frame(from, to, -3.), morph_frame(from, to, 0.));
        assert_eq!(morph_frame(from, to, 7.), morph_frame(from, to, 1.));
        assert_eq!(morph_frame(from, to, f32::NAN), morph_frame(from, to, 0.));
    }

    #[test]
    fn frame_is_monotonic() {
        let (from, to) = (b(10., 20., 100., 30.), b(200., 80., 560., 400.));
        let mut last = morph_frame(from, to, 0.);
        for i in 1..=100 {
            let cur = morph_frame(from, to, i as f32 / 100.);
            assert!(cur.0.origin.x >= last.0.origin.x && cur.0.origin.y >= last.0.origin.y);
            assert!(cur.0.size.width >= last.0.size.width && cur.0.size.height >= last.0.size.height);
            assert!(cur.1 >= last.1);
            last = cur;
        }
    }

    #[test]
    fn radius_never_exceeds_half_the_short_side() {
        let (_, r) = morph_frame(b(0., 0., 10., 6.), b(0., 0., 10., 6.), 0.5);
        assert!(r <= px(3.));
    }

    #[test]
    fn timeline_runs_zero_to_one_and_is_monotonic() {
        let t = Timeline::open();
        assert_eq!(t.at(0.), 0.);
        assert_eq!(t.at(10.), 1.);
        assert!(t.done(10.) && !t.done(0.));
        let mut last = 0.;
        for i in 0..=100 {
            let v = t.at(i as f32 * 0.003);
            assert!(v >= last);
            last = v;
        }
    }

    #[test]
    fn reverse_from_the_middle_starts_where_the_open_was() {
        let open = Timeline::open();
        let mid = open.at(0.08);
        assert!(mid > 0. && mid < 1.);
        let close = Timeline::close_from(mid);
        // No jump: the first closing frame is the last opening frame.
        assert_eq!(close.at(0.), mid);
        assert_eq!(close.at(100.), 0.);
        let (from, to) = (b(10., 20., 100., 30.), b(200., 80., 560., 400.));
        assert_eq!(morph_frame(from, to, close.at(0.)), morph_frame(from, to, mid));
        // And it only goes down.
        let mut last = mid;
        for i in 0..=100 {
            let v = close.at(i as f32 * 0.003);
            assert!(v <= last);
            last = v;
        }
    }

    #[test]
    fn closing_a_landed_dialog_reverses_from_one() {
        let t = Timeline::open();
        assert_eq!(close_start(Phase::Landed, t, 99., true), Some(1.));
        let close = Timeline::close_from(1.);
        assert_eq!(close.at(0.), 1.);
        assert_eq!(close.at(1.), 0.);
    }

    #[test]
    fn close_start_covers_the_other_phases() {
        let t = Timeline::open();
        let mid = close_start(Phase::Opening, t, 0.08, true).unwrap();
        assert_eq!(mid, t.at(0.08));
        assert_eq!(close_start(Phase::Opening, t, 0.08, false), None);
        assert_eq!(close_start(Phase::Landed, t, 0., false), None);
        assert_eq!(close_start(Phase::Closing, t, 0., true), None);
    }

    #[test]
    fn landed_shows_only_the_dialog() {
        assert!(Phase::Opening.overlay_visible() && !Phase::Opening.dialog_visible());
        let landed = Phase::Opening.finished();
        assert_eq!(landed, Phase::Landed);
        assert!(!landed.overlay_visible() && landed.dialog_visible());
        for p in [Phase::Opening, Phase::Landed, Phase::Closing, Phase::Done] {
            assert!(!(p.overlay_visible() && p.dialog_visible()), "never both: {p:?}");
        }
    }

    #[test]
    fn closing_during_opening_reverses_and_ends_with_neither_visible() {
        let open = Timeline::open();
        let mid = close_start(Phase::Opening, open, 0.05, true).expect("reverses");
        assert!(mid > 0. && mid < 1.);
        // Closing: the moving element only, the dialog is already gone.
        let closing = Phase::Closing;
        assert!(closing.overlay_visible() && !closing.dialog_visible());
        let done = closing.finished();
        assert_eq!(done, Phase::Done);
        assert!(!done.overlay_visible() && !done.dialog_visible());
        assert_eq!(Phase::Done.finished(), Phase::Done);
    }

    #[test]
    fn morph_target_is_the_measured_image_rect() {
        // The dialog's laid-out image box is the target of the last frame, exactly.
        let thumb = b(900., 300., 120., 80.);
        let measured = b(120., 90., 600., 400.);
        let target = contain_rect(measured, Some((3., 2.)));
        assert_eq!(target, measured);
        assert_eq!(morph_frame(thumb, target, 1.).0, measured);
        assert_eq!(morph_frame(thumb, target, 0.).0, thumb);
    }

    #[test]
    fn fit_size_landscape_portrait_and_small() {
        // Landscape wider than the room: width-limited, aspect kept.
        let (w, h) = fit_size((2000., 1000.), (800., 560.));
        assert_eq!((w, h), (800., 400.));
        // Portrait taller than the room: height-limited.
        let (w, h) = fit_size((1000., 2000.), (800., 560.));
        assert_eq!((w, h), (280., 560.));
        // Small: natural size, never enlarged.
        assert_eq!(fit_size((120., 80.), (800., 560.)), (120., 80.));
        // Degenerate inputs do not panic or go negative.
        assert_eq!(fit_size((0., 10.), (800., 560.)), (0., 10.));
    }

    #[test]
    fn contain_rect_centres_portrait_and_small() {
        let r = contain_rect(b(0., 0., 400., 200.), Some((50., 100.)));
        assert_eq!((r.size.width, r.size.height, r.origin.x), (px(100.), px(200.), px(150.)));
        let r = contain_rect(b(10., 10., 300., 300.), Some((600., 300.)));
        assert_eq!((r.size.width, r.size.height, r.origin.y), (px(300.), px(150.), px(85.)));
    }

    #[test]
    fn panel_rect_wraps_the_measured_body_and_title() {
        let r = panel_rect(b(221., 120., 558., 300.), px(96.));
        assert_eq!(r, b(220., 79., 560., 355.));
    }

    #[test]
    fn contain_fits_the_aspect() {
        let r = contain_rect(b(0., 0., 400., 200.), Some((100., 100.)));
        assert_eq!((r.size.width, r.size.height, r.origin.x), (px(200.), px(200.), px(100.)));
        assert_eq!(contain_rect(b(0., 0., 4., 2.), None), b(0., 0., 4., 2.));
    }

    /// The Autopilot-shaped panel's morph ends on the surface the library lays out: centred x,
    /// its own top, the real height; also in other window sizes and a dialog taller than the window
    /// (snapped to the margin).
    #[gpui::test]
    fn panel_morph_lands_on_the_dialog_surface(cx: &mut gpui::TestAppContext) {
        for (win, body_h) in [
            (size(px(1200.), px(900.)), 300.),
            (size(px(1000.), px(700.)), 200.),
            (size(px(640.), px(480.)), 120.),
            (size(px(1000.), px(500.)), 2000.),
            (size(px(400.), px(600.)), 200.),
        ] {
            let vcx = testkit::host(cx, win);
            testkit::open(vcx, |w, cx| {
                open(w, cx, testkit::TRIGGER, Kind::Panel { bg: Hsla::white() }, move |d, _, _, probe| {
                    d.title(probe.title("Title")).w(px(560.)).child(div().h(px(body_h)))
                });
            });
            let to = testkit::land(vcx).expect("morph target");
            let surface = vcx.debug_bounds("dialog-0").expect("surface painted");
            testkit::assert_close(to, surface, &format!("{win:?} body {body_h}"));
        }
    }
}
