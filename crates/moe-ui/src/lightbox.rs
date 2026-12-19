//! The image viewer (card #738): a lightbox over the whole window, like the ones of the reference chat apps.
//!
//! * **Instant.** A click sets the state and the layer draws on the very next frame: the scrim, the picture (the thumbnail's own texture,
//!   so it is already decoded) and the chrome. Nothing is read from disk, decoded or measured on the click; a picture that was never on
//!   screen decodes in gpui's asset loader on a background thread while a placeholder box keeps its place.
//! * **Painting order.** Scrim first, the picture last, at full opacity: nothing is ever painted over the picture, so its colours are
//!   its own (the old dialog washed them out).
//! * **Whole window.** The layer is mounted at the frame's root (`Ui::frame`) as a deferred element, so it covers the sidebar and the
//!   title bar too, on the desktop and in moe-web-app.
//! * **Fit and zoom.** The picture fits the window less a margin for the neighbours and the chrome, never enlarged past its own size.
//!   A click (or secondary-0) toggles fit and 100%, at the pointer; the wheel and the pinch zoom at the pointer; a drag pans a picture
//!   larger than the window.
//! * **Gallery.** Every picture of the open conversation, in order (attachments, pictures the agent read, presented files that are
//!   pictures), with the neighbours peeking at the sides, the file name, "3 of 7" with ‹ ›, ←/→, Esc, click outside and a round ×.
//!   Only the previous and the next picture are preloaded; the textures the viewer made for others are dropped.
//! * **Motion.** It grows from the thumbnail and shrinks back into it ([`crate::motion::ease_move`]); with Reduce motion it simply
//!   appears and goes.
//! * **Rollback.** `MOE_LIGHTBOX=0` brings back the old dialog ([`crate::iobox::open_image_dialog`]).

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::component::h_flex;
use gpui::prelude::*;
use gpui::{
    AnyView, App, Bounds, ClipboardItem, Context, Entity, FocusHandle, Global, Hsla, KeyBinding, MouseButton, Pixels, Point, SharedString,
    Window, deferred, div, img, point, px, size,
};
use moe_core::{Img, Item, ph};

use crate::present::Presented;
use crate::theme::z;
use crate::theme::{RAD_SM, SP_1, SP_2, TXT_BASE};
use crate::time::Instant;

gpui::actions!(lightbox, [Close, Prev, Next, ToggleZoom]);

/// The key context of the viewer: its bindings win over the frame's (Escape is "clear selection" there).
pub const CONTEXT: &str = "Lightbox";
/// Rollback switch: `MOE_LIGHTBOX=0` opens pictures in the old dialog.
pub const ROLLBACK_ENV: &str = "MOE_LIGHTBOX";

/// Open and close durations (the morph's family, a little quicker: the picture is already there).
pub const OPEN: Duration = crate::motion::STEP_IN;
pub const CLOSE: Duration = crate::motion::EXIT_DURATION;
/// The scrim: black at this alpha, under everything the viewer draws.
pub const SCRIM_ALPHA: f32 = 0.8;
/// A neighbour is darkened by this much (drawn at the rest of its opacity over an opaque black backing).
const PEEK_DIM: f32 = 0.65;
/// Margin left and right of the picture slot, as a share of the window's width, and its bounds (logical px, before zoom). With no
/// neighbours the slot takes the narrow margin.
const SIDE_SHARE: f32 = 0.125;
const SIDE_MIN: f32 = 48.;
const SIDE_MAX: f32 = 176.;
const SIDE_ALONE: f32 = 24.;
/// Room above and below the picture slot for the close button and the bottom row.
const V_PAD: f32 = 72.;
/// Space between the slot and a neighbour.
const PEEK_GAP: f32 = 36.;
/// The close button: a circle this wide, this far from the top and right edges (inside the band above the picture slot).
const CLOSE_D: f32 = 34.;
const CLOSE_TOP: f32 = 20.;
const EDGE: f32 = 14.;
/// The bottom row (name, counter): its distance from the bottom edge and from the left.
const ROW_BOTTOM: f32 = 34.;
const ROW_LEFT: f32 = 27.;
/// Zoom bounds: never below the fitted size, never past 8×.
pub const MAX_SCALE: f32 = 8.;
/// A press that moves less than this is a click, not a drag.
const DRAG_SLOP: f32 = 3.;

pub fn enabled() -> bool {
    enabled_from(std::env::var(ROLLBACK_ENV).ok().as_deref())
}

/// Only an explicit `0`/`false`/`off` turns the viewer off.
pub fn enabled_from(v: Option<&str>) -> bool {
    !matches!(v.map(str::trim), Some("0" | "false" | "off"))
}

// ---- the gallery -------------------------------------------------------------------------

/// One picture of the conversation.
#[derive(Clone)]
pub struct Pic {
    pub img: Img,
    /// The file name when one is known (a picture the agent read or presented), else the generic "Image".
    pub name: SharedString,
    /// The chat's texture of it, when the chat had one (shares the decode with the thumbnail).
    pub tex: Option<Arc<gpui::Image>>,
}

/// The gallery of the open conversation, rebuilt only when its transcript changes.
#[derive(Default)]
pub struct GalleryCache {
    pub key: Option<(u64, bool, u64, usize, usize)>,
    pub pics: Rc<Vec<Pic>>,
}

/// The file name a tool's title ends with ("Read /w/pares.png" → "pares.png"), if it looks like one.
fn file_name_of(title: &str) -> Option<String> {
    let last = title.split_whitespace().last()?;
    let name = last.rsplit(['/', '\\']).next()?.trim_matches(|c| matches!(c, '`' | '"' | '\''));
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty() && ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric())).then(|| name.to_string())
}

/// Every picture of `items`, in the order the conversation shows them: a message's attachments, an answer's pictures, the pictures a
/// tool read, and the presented files that are pictures the shell already read (through `moe_core::present`'s path rule: the viewer
/// never reads a path itself).
pub fn collect<'a, S: std::hash::BuildHasher>(items: impl IntoIterator<Item = &'a Item>, presented: &HashMap<String, Presented, S>, untitled: &str) -> Vec<Pic> {
    let pic = |img: &Img, name: Option<String>| Pic { img: img.clone(), name: name.unwrap_or_else(|| untitled.to_string()).into(), tex: None };
    let mut out = vec![];
    for it in items {
        match it {
            Item::User { images, .. } | Item::Agent { images, .. } => out.extend(images.iter().map(|im| pic(im, None))),
            Item::Tool(t) => {
                let name = file_name_of(&t.title);
                out.extend(t.images.iter().map(|im| pic(im, name.clone())));
            }
            Item::Files { files, .. } => {
                for f in files {
                    if let Some(Presented::Image(im)) = presented.get(&f.path).filter(|_| moe_core::present::is_image(&f.name)) {
                        out.push(pic(im, Some(f.name.clone())));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Where `img` sits in `pics`: the same bytes (by pointer first, then by content).
pub fn index_of(pics: &[Pic], img: &Img) -> Option<usize> {
    pics.iter().position(|p| Arc::ptr_eq(&p.img.bytes, &img.bytes)).or_else(|| pics.iter().position(|p| p.img.bytes == img.bytes))
}

// ---- geometry ----------------------------------------------------------------------------

/// Natural size of a picture from its header (`None` when unreadable).
pub fn natural(img: &Img) -> Option<(f32, f32)> {
    imagesize::blob_size(&img.bytes).ok().filter(|s| s.width > 0 && s.height > 0).map(|s| (s.width as f32, s.height as f32))
}

/// The slot the picture fits in for a window of `view`: the margins at the sides (wider when there are neighbours) and above/below.
pub fn slot(view: (f32, f32), neighbours: bool) -> (f32, f32) {
    let side = side_margin(view.0, neighbours);
    ((view.0 - 2. * side).max(1.), (view.1 - 2. * f32::from(z(V_PAD))).max(1.))
}

fn side_margin(w: f32, neighbours: bool) -> f32 {
    if neighbours { (w * SIDE_SHARE).clamp(f32::from(z(SIDE_MIN)), f32::from(z(SIDE_MAX))) } else { f32::from(z(SIDE_ALONE)) }
}

/// The scale that fits `nat` in `slot`, never above 1 (a small picture keeps its size).
pub fn fit_scale(nat: (f32, f32), slot: (f32, f32)) -> f32 {
    if nat.0 <= 0. || nat.1 <= 0. {
        return 1.;
    }
    (slot.0 / nat.0).min(slot.1 / nat.1).min(1.)
}

/// What a toggle goes to from `fit`: 100% when the picture was shrunk to fit, else twice the fit (a small picture still zooms in).
pub fn toggle_target(fit: f32) -> f32 {
    if fit < 0.999 { 1. } else { (fit * 2.).min(MAX_SCALE) }
}

/// The pan that keeps a picture of `img` size inside a window of `view` size: centred on an axis where it is smaller, otherwise never
/// leaving an empty band at an edge.
pub fn clamp_pan(pan: (f32, f32), img: (f32, f32), view: (f32, f32)) -> (f32, f32) {
    let axis = |p: f32, i: f32, v: f32| if i <= v { 0. } else { p.clamp(-(i - v) / 2., (i - v) / 2.) };
    (axis(pan.0, img.0, view.0), axis(pan.1, img.1, view.1))
}

/// Zooming from `s` to `s2` keeps the picture's point under `at` where it is (window coordinates; `pan` moves the picture's centre off
/// the window's centre). Returns the new pan, unclamped.
pub fn zoom_pan(at: (f32, f32), view: (f32, f32), pan: (f32, f32), s: f32, s2: f32) -> (f32, f32) {
    let c = (view.0 / 2. + pan.0, view.1 / 2. + pan.1);
    let u = ((at.0 - c.0) / s, (at.1 - c.1) / s);
    (at.0 - u.0 * s2 - view.0 / 2., at.1 - u.1 * s2 - view.1 / 2.)
}

/// The full-size decode of a picture: gpui's asset loader runs it on its background executor, so the UI thread never decodes. Until it
/// lands the chat's thumbnail texture (the same picture, already on screen) or an empty box stands in.
enum FullDecode {}

impl gpui::Asset for FullDecode {
    type Source = Arc<gpui::Image>;
    type Output = Option<Arc<gpui::RenderImage>>;

    fn load(source: Self::Source, cx: &mut App) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            match source.to_image_data(renderer) {
                Ok(r) => Some(r),
                Err(e) => {
                    tracing::warn!(error = %e, "lightbox: picture not decoded");
                    None
                }
            }
        }
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

fn lerp_rect(a: Bounds<Pixels>, b: Bounds<Pixels>, t: f32) -> Bounds<Pixels> {
    crate::morph::morph_frame(a, b, t).0
}

// ---- state -------------------------------------------------------------------------------

/// The strings the viewer shows, read once per open (the layer has no `I18n`).
#[derive(Clone, Default)]
pub struct Labels {
    /// "of" in "3 of 7".
    pub of: String,
    pub close: String,
    pub prev: String,
    pub next: String,
    pub copy: String,
    pub download: String,
    pub open: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Opening,
    Shown,
    Closing,
}

struct Press {
    at: Point<Pixels>,
    pan: (f32, f32),
    on_image: bool,
    moved: bool,
}

struct Open {
    pics: Rc<Vec<Pic>>,
    idx: usize,
    /// Sources by gallery index, with whether it is the chat's own texture (then it is drawn as the placeholder too).
    texes: HashMap<usize, (Arc<gpui::Image>, bool)>,
    /// Full-size decodes that landed, by gallery index (dropped from the GPU atlas when out of reach).
    full: HashMap<usize, Arc<gpui::RenderImage>>,
    /// `None` is "fit"; otherwise the scale in logical px per picture px.
    scale: Option<f32>,
    pan: (f32, f32),
    press: Option<Press>,
    /// The thumbnail it grew from (window coordinates) and its trigger key, to shrink back into on close.
    from: Option<Bounds<Pixels>>,
    trigger: SharedString,
    opened_idx: usize,
    phase: Phase,
    started: Option<Instant>,
    reduced: bool,
    labels: Labels,
    prev_focus: Option<FocusHandle>,
    /// When `open` ran, to log the latency of the first frame.
    asked: Instant,
    first_frame: Option<Duration>,
    /// The last rect the picture was drawn at (for the click hit test and the close).
    drawn: Cell<Option<Bounds<Pixels>>>,
}

pub struct Lightbox {
    open: Option<Open>,
    focus: FocusHandle,
}

struct LayerGlobal(Entity<Lightbox>);
impl Global for LayerGlobal {}

/// The layer entity (created on first use, which also binds the viewer's keys); `Ui::frame` mounts it.
pub fn layer(cx: &mut App) -> AnyView {
    entity(cx).into()
}

fn entity(cx: &mut App) -> Entity<Lightbox> {
    if let Some(g) = cx.try_global::<LayerGlobal>() {
        return g.0.clone();
    }
    let ctx = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("escape", Close, ctx),
        KeyBinding::new("left", Prev, ctx),
        KeyBinding::new("right", Next, ctx),
        // ⌘0 on macOS, Ctrl+0 elsewhere (`KeyBinding::new` does not resolve "secondary-").
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-0" } else { "ctrl-0" }, ToggleZoom, ctx),
    ]);
    let e = cx.new(|cx| Lightbox { open: None, focus: cx.focus_handle() });
    cx.set_global(LayerGlobal(e.clone()));
    e
}

/// What the click hands over.
pub struct Request {
    pub pics: Rc<Vec<Pic>>,
    /// The clicked picture: its index in `pics` is looked up; when it is not there (a composer tile), it is the gallery alone.
    pub img: Img,
    /// Its texture (the thumbnail's, already decoded).
    pub tex: Arc<gpui::Image>,
    pub name: SharedString,
    /// The thumbnail's tracker key ([`crate::morph::tracker`]).
    pub trigger: String,
    pub labels: Labels,
}

/// Opens the viewer on `req`'s picture. Everything here is bookkeeping: no read, no decode, no layout.
pub fn open(window: &mut Window, cx: &mut App, req: Request) {
    let asked = Instant::now();
    let e = entity(cx);
    let (pics, idx) = match index_of(&req.pics, &req.img) {
        Some(i) => (req.pics.clone(), i),
        None => (Rc::new(vec![Pic { img: req.img.clone(), name: req.name.clone(), tex: Some(req.tex.clone()) }]), 0),
    };
    let from = crate::morph::tracked(&req.trigger).filter(|b| b.size.width > px(0.) && Bounds::new(point(px(0.), px(0.)), window.viewport_size()).intersects(b));
    let reduced = cx.reduce_motion() || crate::motion::Motion::reduce(cx);
    let prev_focus = window.focused(cx);
    let mut texes = HashMap::new();
    texes.insert(idx, (req.tex.clone(), true));
    e.update(cx, |l, cx| {
        l.open = Some(Open {
            pics,
            idx,
            texes,
            full: HashMap::new(),
            scale: None,
            pan: (0., 0.),
            press: None,
            from,
            trigger: req.trigger.into(),
            opened_idx: idx,
            phase: if reduced || from.is_none() { Phase::Shown } else { Phase::Opening },
            started: None,
            reduced,
            labels: req.labels,
            prev_focus,
            asked,
            first_frame: None,
            drawn: Cell::new(None),
        });
        l.prepare(cx);
        cx.notify();
    });
    let focus = e.read(cx).focus.clone();
    window.focus(&focus, cx);
    tracing::info!(idx, reduced, "lightbox open");
}

/// "3 of 7" for the picture at `idx` (0-based).
pub fn counter(idx: usize, total: usize, of: &str) -> String {
    format!("{} {of} {total}", idx + 1)
}

/// What a test (or a log) can see of the viewer.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub idx: usize,
    pub total: usize,
    pub name: String,
    pub fit: bool,
    pub scale: Option<f32>,
    pub pan: (f32, f32),
    pub closing: bool,
    pub first_frame: Option<Duration>,
    /// Gallery indices the viewer holds a source for (the current one and its neighbours).
    pub textures: Vec<usize>,
    /// Gallery indices whose full-size decode has landed.
    pub decoded: Vec<usize>,
}

/// The viewer's state, `None` when closed.
pub fn snapshot(cx: &App) -> Option<Snapshot> {
    let g = cx.try_global::<LayerGlobal>()?;
    let o = g.0.read(cx).open.as_ref()?;
    let mut textures: Vec<usize> = o.texes.keys().copied().collect();
    textures.sort_unstable();
    let mut decoded: Vec<usize> = o.full.keys().copied().collect();
    decoded.sort_unstable();
    Some(Snapshot {
        idx: o.idx,
        total: o.pics.len(),
        name: o.pics[o.idx].name.to_string(),
        fit: o.scale.is_none(),
        scale: o.scale,
        pan: o.pan,
        closing: o.phase == Phase::Closing,
        first_frame: o.first_frame,
        textures,
        decoded,
    })
}

impl Lightbox {
    /// Textures for the current picture and its two neighbours (the preload); the viewer's own textures for anything farther go.
    fn prepare(&mut self, cx: &mut Context<Self>) {
        let Some(o) = self.open.as_mut() else { return };
        let want: Vec<usize> = [o.idx.checked_sub(1), Some(o.idx), (o.idx + 1 < o.pics.len()).then_some(o.idx + 1)].into_iter().flatten().collect();
        let gone: Vec<usize> = o.texes.keys().copied().filter(|k| !want.contains(k)).collect();
        for k in gone {
            if let Some((t, _)) = o.texes.remove(&k) {
                forget(&t, o.full.remove(&k), cx);
            }
        }
        for k in want {
            o.texes.entry(k).or_insert_with(|| {
                let p = &o.pics[k];
                if let Some(t) = &p.tex {
                    (t.clone(), true)
                } else {
                    // Only the encoded bytes move here; the decode runs in gpui's asset loader, off this thread.
                    let fmt = gpui::ImageFormat::from_mime_type(&p.img.mime).unwrap_or(gpui::ImageFormat::Png);
                    (Arc::new(gpui::Image::from_bytes(fmt, p.img.bytes.to_vec())), false)
                }
            });
        }
    }

    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(o) = self.open.as_mut().filter(|o| o.phase != Phase::Closing) else { return };
        let n = o.idx as isize + by;
        if n < 0 || n >= o.pics.len() as isize {
            return;
        }
        o.idx = n as usize;
        o.scale = None;
        o.pan = (0., 0.);
        o.press = None;
        self.prepare(cx);
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(o) = self.open.as_mut() else { return };
        if o.phase == Phase::Closing {
            return;
        }
        // Shrinks back into the thumbnail only from the picture it opened on, while that thumbnail still shows.
        let back = (o.idx == o.opened_idx).then(|| crate::morph::tracked(&o.trigger)).flatten().filter(|b| {
            b.size.width > px(0.) && Bounds::new(point(px(0.), px(0.)), window.viewport_size()).intersects(b)
        });
        if o.reduced {
            self.finish(window, cx);
            return;
        }
        o.from = back;
        o.phase = Phase::Closing;
        o.started = Some(Instant::now());
        o.press = None;
        if let Some(f) = o.prev_focus.clone() {
            window.focus(&f, cx);
        }
        cx.notify();
    }

    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut o) = self.open.take() {
            for (k, (t, _)) in o.texes.drain() {
                forget(&t, o.full.remove(&k), cx);
            }
            if let Some(f) = o.prev_focus.take() {
                window.focus(&f, cx);
            }
        }
        cx.notify();
    }

    /// Geometry of the open picture for a window of `view`: (fit scale, current scale, natural size).
    fn scales(o: &Open, view: (f32, f32)) -> (f32, f32, (f32, f32)) {
        let nat = natural(&o.pics[o.idx].img).unwrap_or((view.0 / 2., view.1 / 2.));
        let fit = fit_scale(nat, slot(view, o.pics.len() > 1));
        (fit, o.scale.unwrap_or(fit), nat)
    }

    /// Fit ↔ 100% at `at` (window coordinates; the centre for the keyboard).
    pub fn toggle_zoom(&mut self, at: Option<(f32, f32)>, window: &Window, cx: &mut Context<Self>) {
        let view = view_of(window);
        let Some(o) = self.open.as_mut() else { return };
        let (fit, s, nat) = Self::scales(o, view);
        let at = at.unwrap_or((view.0 / 2. + o.pan.0, view.1 / 2. + o.pan.1));
        if o.scale.is_some() {
            o.scale = None;
            o.pan = (0., 0.);
        } else {
            let s2 = toggle_target(fit);
            let pan = zoom_pan(at, view, o.pan, s, s2);
            o.scale = Some(s2);
            o.pan = clamp_pan(pan, (nat.0 * s2, nat.1 * s2), view);
        }
        cx.notify();
    }

    /// Multiplies the zoom by `factor` at `at`, between the fitted size and [`MAX_SCALE`].
    pub fn zoom_by(&mut self, factor: f32, at: (f32, f32), window: &Window, cx: &mut Context<Self>) {
        let view = view_of(window);
        let Some(o) = self.open.as_mut() else { return };
        let (fit, s, nat) = Self::scales(o, view);
        let s2 = (s * factor).clamp(fit, MAX_SCALE.max(fit));
        if (s2 - s).abs() < 1e-4 {
            return;
        }
        if (s2 - fit).abs() < 1e-4 {
            o.scale = None;
            o.pan = (0., 0.);
        } else {
            o.pan = clamp_pan(zoom_pan(at, view, o.pan, s, s2), (nat.0 * s2, nat.1 * s2), view);
            o.scale = Some(s2);
        }
        cx.notify();
    }
}

/// Drops the viewer's decode of a picture: its asset entry and its texture in the GPU atlas. The chat's own decode is not touched.
fn forget(src: &Arc<gpui::Image>, full: Option<Arc<gpui::RenderImage>>, cx: &mut App) {
    cx.remove_asset::<FullDecode>(src);
    if let Some(r) = full {
        cx.drop_image(r, None);
    }
}

/// The full decode of `src` when it landed (starting it otherwise), remembered in `full` under `k`.
fn full_of(o: &mut Open, k: usize, window: &mut Window, cx: &mut App) -> Option<Arc<gpui::RenderImage>> {
    let (src, _) = o.texes.get(&k)?.clone();
    let r = window.use_asset::<FullDecode>(&src, cx).flatten()?;
    o.full.insert(k, r.clone());
    Some(r)
}

/// What stands in a picture's box: the full decode, else the chat's thumbnail texture (already decoded), else an empty box.
fn picture_fill(o: &mut Open, k: usize, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    if let Some(r) = full_of(o, k, window, cx) {
        return img(gpui::ImageSource::Render(r)).debug_selector(|| "lightbox-full".into()).size_full().into_any_element();
    }
    match o.texes.get(&k) {
        Some((t, true)) => img(t.clone()).debug_selector(|| "lightbox-loading".into()).size_full().into_any_element(),
        _ => div().debug_selector(|| "lightbox-loading".into()).size_full().bg(white(0.06)).into_any_element(),
    }
}

fn view_of(window: &Window) -> (f32, f32) {
    let v = window.viewport_size();
    (f32::from(v.width), f32::from(v.height))
}

fn black(a: f32) -> Hsla {
    gpui::black().opacity(a)
}

fn white(a: f32) -> Hsla {
    gpui::white().opacity(a)
}

/// A round chrome button over the scrim.
fn round_button(id: &'static str, icon: &'static str, tip: String, on: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .occlude()
        .size(z(CLOSE_D))
        .flex_none()
        .rounded_full()
        .bg(black(0.6))
        .border_1()
        .border_color(white(0.14))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|d| d.bg(white(0.12)))
        .child(gpui::svg().path(icon).size(z(16.)).text_color(white(0.92)))
        .tooltip(move |w, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            on(w, cx);
        })
}

impl Render for Lightbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(o) = self.open.as_mut() else { return div().into_any_element() };
        if o.first_frame.is_none() {
            let d = Instant::now().duration_since(o.asked);
            o.first_frame = Some(d);
            tracing::info!(ms = d.as_secs_f64() * 1000., "lightbox first frame");
        }
        let view = view_of(window);
        // Motion progress: 1 is fully open.
        let t = match o.phase {
            Phase::Shown => 1.,
            Phase::Opening | Phase::Closing => {
                let started = *o.started.get_or_insert_with(Instant::now);
                let el = Instant::now().duration_since(started).as_secs_f32();
                let (dur, opening) = if o.phase == Phase::Opening { (OPEN, true) } else { (CLOSE, false) };
                let u = (el / dur.as_secs_f32()).clamp(0., 1.);
                if u >= 1. {
                    if opening {
                        o.phase = Phase::Shown;
                    } else {
                        self.finish(window, cx);
                        return div().into_any_element();
                    }
                } else {
                    window.on_next_frame(|w, _| w.refresh());
                }
                let e = crate::motion::ease_move(u);
                if opening { e } else { 1. - e }
            }
        };
        let o = self.open.as_mut().expect("open");
        let (fit, s, nat) = Self::scales(o, view);
        let (iw, ih) = (nat.0 * s, nat.1 * s);
        let target = rect(view.0 / 2. + o.pan.0 - iw / 2., view.1 / 2. + o.pan.1 - ih / 2., iw, ih);
        let pic_rect = match o.from {
            Some(f) if o.phase != Phase::Shown => lerp_rect(f, target, t),
            _ => target,
        };
        o.drawn.set(Some(pic_rect));
        // Fading in place only when there is no thumbnail to travel to.
        let pic_alpha = if o.from.is_none() && o.phase == Phase::Closing { t } else { 1. };
        let zoomed = s > fit + 1e-3;
        let idx = o.idx;
        let fill = picture_fill(o, idx, window, cx);
        let picture = div()
            .debug_selector(|| "lightbox-image".into())
            .absolute()
            .left(pic_rect.origin.x)
            .top(pic_rect.origin.y)
            .w(pic_rect.size.width)
            .h(pic_rect.size.height)
            .rounded(z(RAD_SM))
            .overflow_hidden()
            .opacity(pic_alpha)
            .cursor(if zoomed { gpui::CursorStyle::OpenHand } else { gpui::CursorStyle::PointingHand })
            .child(fill);

        // The neighbours, peeking at the sides (only at the fitted size: a zoomed picture takes the window).
        let side = side_margin(view.0, o.pics.len() > 1);
        let gap = f32::from(z(PEEK_GAP));
        let peeks: Vec<gpui::AnyElement> = if zoomed || o.phase == Phase::Closing {
            vec![]
        } else {
            [(o.idx.checked_sub(1), -1isize), ((o.idx + 1 < o.pics.len()).then_some(o.idx + 1), 1)]
                .into_iter()
                .filter_map(|(k, dir)| {
                    let k = k?;
                    let n = natural(&o.pics[k].img).unwrap_or((view.0, view.1));
                    let fs = fit_scale(n, slot(view, true));
                    let (w, h) = (n.0 * fs, n.1 * fs);
                    let x = if dir < 0 { side - gap - w } else { view.0 - side + gap };
                    let r = rect(x, view.1 / 2. - h / 2., w, h);
                    // Drawing the neighbour starts its decode: this is the preload.
                    let fill = picture_fill(o, k, window, cx);
                    let e = entity(cx);
                    let sel: &'static str = if dir < 0 { "lightbox-peek-prev" } else { "lightbox-peek-next" };
                    Some(
                        div()
                            .id(sel)
                            .debug_selector(move || sel.to_string())
                            .occlude()
                            .absolute()
                            .left(r.origin.x)
                            .top(r.origin.y)
                            .w(r.size.width)
                            .h(r.size.height)
                            .rounded(z(RAD_SM))
                            .overflow_hidden()
                            // An opaque black backing with the picture faded over it: darkened, and nothing behind shows through (a dark
                            // layer drawn on top would lose to the picture's sprite).
                            .bg(black(1.))
                            .opacity(t)
                            .cursor_pointer()
                            .child(div().size_full().opacity(1. - PEEK_DIM).child(fill))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                e.update(cx, |l, cx| l.step(dir, cx));
                            })
                            .into_any_element(),
                    )
                })
                .collect()
        };

        let pic = &o.pics[o.idx];
        let total = o.pics.len();
        let labels = o.labels.clone();
        let name = pic.name.clone();
        let counter = counter(o.idx, total, &labels.of);
        let (has_prev, has_next) = (o.idx > 0, o.idx + 1 < total);
        let img_for = pic.img.clone();
        let e = cx.entity();

        let arrow = |id: &'static str, icon: &'static str, enabled: bool, tip: String, dir: isize, e: Entity<Lightbox>| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .occlude()
                .size(z(28.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .when(enabled, |d| d.cursor_pointer().hover(|d| d.bg(white(0.12))))
                .child(gpui::svg().path(icon).size(z(16.)).text_color(white(if enabled { 0.94 } else { 0.3 })))
                .tooltip(move |w, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    e.update(cx, |l, cx| l.step(dir, cx));
                })
        };

        let bottom = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(z(ROW_BOTTOM))
            .h(z(28.))
            .opacity(t)
            .child(
                div()
                    .debug_selector(|| "lightbox-name".into())
                    .absolute()
                    .left(z(ROW_LEFT))
                    .top_0()
                    .h_full()
                    .max_w(px((view.0 / 2. - f32::from(z(110.))).max(40.)))
                    .flex()
                    .items_center()
                    .text_size(z(TXT_BASE + 2.))
                    .text_color(white(0.94))
                    .truncate()
                    .child(name),
            )
            .when(total > 1, |d| {
                d.child(
                    h_flex()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top_0()
                        .h_full()
                        .justify_center()
                        .items_center()
                        .gap(z(SP_2))
                        .child(arrow("lightbox-prev", ph!("caret-left"), has_prev, labels.prev.clone(), -1, e.clone()))
                        .child(
                            div()
                                .debug_selector(|| "lightbox-counter".into())
                                .occlude()
                                .min_w(z(52.))
                                .flex()
                                .justify_center()
                                .text_size(z(TXT_BASE + 2.))
                                .text_color(white(0.94))
                                .child(counter),
                        )
                        .child(arrow("lightbox-next", ph!("caret-right"), has_next, labels.next.clone(), 1, e.clone())),
                )
            });

        let (copy_img, dl_img, open_img) = (img_for.clone(), img_for.clone(), img_for);
        let dl_name = pic.name.to_string();
        let top = h_flex()
            .absolute()
            .top(z(CLOSE_TOP))
            .right(z(EDGE))
            .gap(z(SP_2))
            .opacity(t)
            .child(round_button("lightbox-copy", ph!("copy-simple"), labels.copy.clone(), move |_, cx| copy_image(&copy_img, cx)))
            .child(round_button("lightbox-download", ph!("download-simple"), labels.download.clone(), move |_, cx| download_image(&dl_img, &dl_name, cx)))
            .child(round_button("lightbox-open", ph!("arrow-square-out"), labels.open.clone(), move |_, cx| open_externally(&open_img, cx)))
            .child(div().w(z(SP_1)))
            .child(round_button("lightbox-close", ph!("x"), labels.close.clone(), {
                let e = e.clone();
                move |w, cx| e.update(cx, |l, cx| l.close(w, cx))
            }));

        let gradients = |top_edge: bool| {
            let (from_a, to_a) = if top_edge { (0.82, 0.) } else { (0., 0.82) };
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(z(if top_edge { 145. } else { 165. }))
                .map(|d| if top_edge { d.top_0() } else { d.bottom_0() })
                .bg(gpui::linear_gradient(180., gpui::linear_color_stop(black(from_a), 0.), gpui::linear_color_stop(black(to_a), 1.)))
                .opacity(t)
        };

        let (e_down, e_move, e_up, e_wheel, e_pinch) = (e.clone(), e.clone(), e.clone(), e.clone(), e.clone());
        let root = div()
            .id("lightbox")
            .debug_selector(|| "lightbox".into())
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_action(cx.listener(|l, _: &Close, w, cx| l.close(w, cx)))
            .on_action(cx.listener(|l, _: &Prev, _, cx| l.step(-1, cx)))
            .on_action(cx.listener(|l, _: &Next, _, cx| l.step(1, cx)))
            .on_action(cx.listener(|l, _: &ToggleZoom, w, cx| l.toggle_zoom(None, w, cx)))
            .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                e_down.update(cx, |l, _| {
                    if let Some(o) = l.open.as_mut() {
                        let on_image = o.drawn.get().is_some_and(|b| b.contains(&ev.position));
                        o.press = Some(Press { at: ev.position, pan: o.pan, on_image, moved: false });
                    }
                });
            })
            .on_mouse_move(move |ev, w, cx| {
                if ev.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let view = view_of(w);
                e_move.update(cx, |l, cx| {
                    let Some(o) = l.open.as_mut() else { return };
                    let Some(p) = o.press.as_mut() else { return };
                    let d = (f32::from(ev.position.x - p.at.x), f32::from(ev.position.y - p.at.y));
                    if !p.moved && d.0.hypot(d.1) < DRAG_SLOP {
                        return;
                    }
                    p.moved = true;
                    if !p.on_image || o.scale.is_none() {
                        return;
                    }
                    let (_, s, nat) = Lightbox::scales(o, view);
                    let p = o.press.as_ref().expect("pressed");
                    o.pan = clamp_pan((p.pan.0 + d.0, p.pan.1 + d.1), (nat.0 * s, nat.1 * s), view);
                    cx.notify();
                });
            })
            .on_mouse_up(MouseButton::Left, move |ev, w, cx| {
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                e_up.update(cx, |l, cx| {
                    let Some(p) = l.open.as_mut().and_then(|o| o.press.take()) else { return };
                    if p.moved {
                        return;
                    }
                    if p.on_image {
                        if ev.click_count <= 1 {
                            l.toggle_zoom(Some(at), w, cx);
                        }
                    } else {
                        l.close(w, cx);
                    }
                });
            })
            .on_scroll(move |ev, w, cx| {
                cx.stop_propagation();
                let dy = f32::from(ev.delta.pixel_delta(w.line_height()).y);
                if dy.abs() < 0.01 {
                    return;
                }
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                e_wheel.update(cx, |l, cx| l.zoom_by((dy * 0.0025).exp(), at, w, cx));
            })
            .on_pinch(move |ev, w, cx| {
                cx.stop_propagation();
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                e_pinch.update(cx, |l, cx| l.zoom_by(1. + ev.delta, at, w, cx));
            })
            // Painting order: the scrim, the shades for the chrome, the neighbours, the picture, then only chrome that never covers it.
            .child(div().debug_selector(|| "lightbox-scrim".into()).absolute().top_0().left_0().size_full().bg(black(SCRIM_ALPHA * t)))
            .child(gradients(true))
            .child(gradients(false))
            .children(peeks)
            .child(picture)
            .child(bottom)
            .child(top);
        deferred(root).with_priority(110).into_any_element()
    }
}

/// Copies the picture to the clipboard.
fn copy_image(im: &Img, cx: &mut App) {
    let fmt = gpui::ImageFormat::from_mime_type(&im.mime).unwrap_or(gpui::ImageFormat::Png);
    cx.write_to_clipboard(ClipboardItem::new_image(&gpui::Image::from_bytes(fmt, im.bytes.to_vec())));
}

/// The name a download is offered under: the picture's own file name, else `moe-YYYYMMDD-HHMMSS.<ext>`.
fn download_name(im: &Img, name: &str) -> String {
    if file_name_of(name).is_some_and(|n| n == name) {
        return name.to_string();
    }
    let now = crate::time::SystemTime::now().duration_since(crate::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    crate::iobox::suggested_image_name(&im.mime, now)
}

/// Saves a copy: the browser's download (a blob) where there is one, else the native save panel.
fn download_image(im: &Img, name: &str, cx: &mut App) {
    let name = download_name(im, name);
    let platform = crate::platform::platform(cx);
    let web = platform.save_bytes(cx, &name, &im.mime, im.bytes.to_vec());
    let bytes = im.bytes.clone();
    cx.spawn(async move |cx| {
        if web.await {
            return;
        }
        let rx = cx.update(|cx| platform.pick_new_path(cx, &platform.downloads_dir(), Some(&name)));
        if let Some(dest) = rx.await
            && let Err(e) = std::fs::write(&dest, &*bytes)
        {
            tracing::warn!(path = %dest.display(), error = %e, "could not save image");
        }
    })
    .detach();
}

/// Opens the picture in the system's default app; in the browser, hands it over as a download (a blob), like the presented files.
fn open_externally(im: &Img, cx: &mut App) {
    if cfg!(target_arch = "wasm32") {
        let name = download_name(im, "");
        let platform = crate::platform::platform(cx);
        platform.save_bytes(cx, &name, &im.mime, im.bytes.to_vec()).detach();
    } else {
        crate::artifacts::open_image(im, cx);
    }
}

#[cfg(test)]
#[path = "lightbox_tests.rs"]
mod tests;

impl crate::ui::Ui {
    /// Rebuilds the gallery when the conversation, its transcript or the presented pictures changed (once per change, not per frame).
    pub fn refresh_gallery<'a>(&self, (sid, from_mirror, rev): (u64, bool, u64), items: impl IntoIterator<Item = &'a Item>, i: &moe_i18n::I18n) {
        let shown = self.presented.values().filter(|p| matches!(p, Presented::Image(_))).count();
        // The chat's textures count too: a picture warmed since keeps sharing its decode with the viewer.
        let key = Some((sid, from_mirror, rev, shown, self.textures.len()));
        if self.gallery.borrow().key == key {
            return;
        }
        let mut pics = collect(items, &self.presented, &i.t("img-dialog-title"));
        for p in &mut pics {
            p.tex = self.texture_cached(&p.img);
        }
        *self.gallery.borrow_mut() = GalleryCache { key, pics: Rc::new(pics) };
    }

    /// The gallery a click on a picture opens in.
    pub fn gallery_pics(&self) -> Rc<Vec<Pic>> {
        self.gallery.borrow().pics.clone()
    }
}

/// The viewer's strings in `i`'s language.
pub fn labels(i: &moe_i18n::I18n) -> Labels {
    Labels {
        of: i.t("lightbox-of"),
        close: i.t("lightbox-close"),
        prev: i.t("lightbox-prev"),
        next: i.t("lightbox-next"),
        copy: i.t("lightbox-copy"),
        download: i.t("img-download"),
        open: i.t("img-open"),
    }
}
