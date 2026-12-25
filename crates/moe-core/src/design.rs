//! What the Design pane draws, as plain data and arithmetic (card #704): the documents, pages, frames, layer boxes and comments
//! `FigCraft` answers with, and the zoom, pan and hit-test the lightbox does over them. No I/O and no `gpui`: it compiles for
//! `wasm32-unknown-unknown`, so the remote client draws the same pane. `moe-figcraft` (the socket and the CLI) re-exports all of it.

use std::path::PathBuf;

// ---- Zoom and pan of the lightbox image. `size` is the fitted (zoom 1) size in logical px, `pan` the image's offset inside the viewport (<= 0 once zoomed). ----

/// The most the image is shown at, as a multiple of its real size (800%).
pub const ZOOM_MAX_REAL: f32 = 8.;

/// Keeps a zoomed image covering its viewport.
pub fn clamp_pan(pan: (f32, f32), (w, h): (f32, f32), zoom: f32) -> (f32, f32) {
    (pan.0.clamp(-(w * zoom - w).max(0.), 0.), pan.1.clamp(-(h * zoom - h).max(0.), 0.))
}

/// `zoom` within fit (1) and `max` (never below fit, even for a tiny max).
pub fn clamp_zoom(z: f32, max: f32) -> f32 {
    if z.is_finite() { z.clamp(1., max.max(1.)) } else { 1. }
}

/// The new pan after zooming `old` → `new` so the image point under `at` (viewport px) stays put.
pub fn zoom_at(pan: (f32, f32), size: (f32, f32), old: f32, new: f32, at: (f32, f32)) -> (f32, f32) {
    let k = new / old;
    clamp_pan((at.0 - (at.0 - pan.0) * k, at.1 - (at.1 - pan.1) * k), size, new)
}

/// Where a point at fractions `frac` of the frame sits in the viewport.
pub fn to_view(frac: (f32, f32), pan: (f32, f32), size: (f32, f32), zoom: f32) -> (f32, f32) {
    (pan.0 + frac.0 * size.0 * zoom, pan.1 + frac.1 * size.1 * zoom)
}

// ---- A frame's layer boxes, hit-tested in memory (no I/O while the mouse moves). ----

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub id: i64,
    pub name: String,
    pub kind: String,
    /// Page coordinates (`absoluteBounds`).
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Layer {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// The layer under a page point: the last box in paint order that holds it, which is the deepest
/// layer of the front-most branch.
pub fn hit(layers: &[Layer], x: f64, y: f64) -> Option<usize> {
    layers.iter().rposition(|l| l.contains(x, y))
}

/// A point inside the drawn image (`local`, in the image's own pixels, `shown` its size) to page
/// coordinates, given the frame's absolute origin and size.
pub fn to_page(origin: (f64, f64), frame: (f64, f64), shown: (f64, f64), local: (f64, f64)) -> (f64, f64) {
    if shown.0 <= 0. || shown.1 <= 0. {
        return origin;
    }
    (origin.0 + local.0 * frame.0 / shown.0, origin.1 + local.1 * frame.1 / shown.1)
}

/// A layer's box as fractions (0..1) of the frame's box `root`: left, top, width, height.
pub fn fractions(root: &Layer, l: &Layer) -> (f64, f64, f64, f64) {
    if root.w <= 0. || root.h <= 0. {
        return (0., 0., 0., 0.);
    }
    ((l.x - root.x) / root.w, (l.y - root.y) / root.h, l.w / root.w, l.h / root.h)
}

/// A layer's box on the frame `root` drawn this large: left, top, width, height.
pub fn placed(root: &Layer, l: &Layer, (w, h): (f32, f32)) -> [f32; 4] {
    let (x, y, lw, lh) = fractions(root, l);
    [x as f32 * w, y as f32 * h, lw as f32 * w, lh as f32 * h]
}

/// The same for a page point.
pub fn placed_point(root: &Layer, (x, y): (f64, f64), drawn: (f32, f32)) -> (f32, f32) {
    let [x, y, ..] = placed(root, &Layer { x, y, w: 0., h: 0., ..root.clone() }, drawn);
    (x, y)
}

// ---- What the document looks like. ----

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub id: i64,
    pub name: String,
    pub frames: Vec<Frame>,
}

/// A document the source can read: the app's open file (`id`) or the headless file.
#[derive(Clone, Debug, PartialEq)]
pub struct DocInfo {
    pub id: String,
    pub name: String,
    pub path: Option<PathBuf>,
    /// The tab in front in the app.
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    pub pages: Vec<Page>,
    pub current_page: Option<i64>,
    /// Changes when the document does (best effort: `FigCraft` has no revision number).
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub id: i64,
    pub text: String,
    pub author: String,
    /// Seconds since 1970 (`FigCraft`'s `created`), 0 when absent.
    pub created: i64,
    pub resolved: bool,
    /// The top-level frame it sits in.
    pub frame: Option<i64>,
    /// Page coordinates of the pin, when `FigCraft` reports them.
    pub pos: Option<(f64, f64)>,
    pub replies: Vec<Reply>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub author: String,
    pub text: String,
    pub created: i64,
}

/// Thumbnail/frame image cache key: a frame is re-rendered only when its document, node,
/// revision or scale (in 1/100) changes.
pub fn cache_key(doc: &str, node: i64, revision: u64, scale: f32) -> (String, i64, u64, u32) {
    (doc.to_string(), node, revision, (scale * 100.).round() as u32)
}

/// The scale a cache key names.
pub fn keyed_scale(hundredths: u32) -> f32 {
    hundredths as f32 / 100.
}

/// Thumbnails render in steps of this many logical px of height, so resizing re-renders once per
/// step instead of on every wheel tick.
const THUMB_STEP: f32 = 32.;

/// Render scale of a thumbnail `thumb_h` tall (rounded up to a step): about 1.6 device px per logical px.
pub fn thumb_scale(w: f64, h: f64, thumb_h: f32) -> f32 {
    let side = w.max(h);
    let th = (thumb_h / THUMB_STEP).ceil() * THUMB_STEP;
    if side <= 0. { 0.2 } else { (f64::from(th) * 1.6 / side).clamp(0.02, 2.) as f32 }
}

/// The longest side of a render, in px: keeps a tall page under the GPU texture limit (16384) and
/// a PNG of a few hundred MB at most.
pub const MAX_RENDER_SIDE: f64 = 8192.;

/// The most a frame of `w`×`h` is rendered at.
pub fn render_cap(w: f64, h: f64) -> f32 {
    let side = w.max(h);
    if side <= 0. { 4. } else { (MAX_RENDER_SIDE / side).min(4.) as f32 }
}

/// The lightbox render: the fit scale times the zoom rounded up (so it re-renders in steps, not
/// on every wheel tick), never past 4x or `MAX_RENDER_SIDE`.
pub fn lb_scale(w: f64, h: f64, zoom: f32) -> f32 {
    (large_scale(w, h) * zoom.ceil().max(1.)).min(render_cap(w, h))
}

/// Fit to width: about 1400 px wide, never magnified past 2x, and within `MAX_RENDER_SIDE`.
pub fn large_scale(w: f64, h: f64) -> f32 {
    let fit = if w <= 0. { 1. } else { (1400. / w).clamp(0.05, 2.) as f32 };
    fit.min(render_cap(w, h))
}

/// How much of the document a large frame shows: the whole of it, that made larger so many times, or one point for each of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    Fit(u8),
    Real,
}

const ZOOM_STEP: f32 = 1.25;

/// How large a frame is drawn in this room.
pub fn drawn((w, h): (f64, f64), room: (f32, f32), zoom: Zoom) -> (f32, f32) {
    let (w, h) = if w > 0. && h > 0. { (w as f32, h as f32) } else { (16., 9.) };
    let fit = (room.0 / w).min(room.1 / h);
    let at = match zoom {
        Zoom::Real => 1.,
        Zoom::Fit(n) => (fit * ZOOM_STEP.powi(n.into())).min(ZOOM_MAX_REAL.max(fit)),
    };
    (w * at, h * at)
}

/// The next step of `zoom`, one larger or one smaller. From the real size it goes to the nearest one.
pub fn zoom_step(frame: (f64, f64), room: (f32, f32), zoom: Zoom, larger: bool) -> Zoom {
    let wide = |z| drawn(frame, room, z).0;
    let at = match zoom {
        Zoom::Fit(n) => n,
        Zoom::Real => (0..u8::MAX).find(|n| wide(Zoom::Fit(*n)) >= wide(Zoom::Real) || wide(Zoom::Fit(*n)) == wide(Zoom::Fit(n + 1))).unwrap_or(0),
    };
    let next = if larger { at.saturating_add(1) } else { at.saturating_sub(1) };
    // At the most it stops counting, so the first step back is seen.
    Zoom::Fit(if wide(Zoom::Fit(next)) == wide(Zoom::Fit(at)) { at } else { next })
}

/// The render for a frame drawn `wide`, in the steps of [`lb_scale`].
pub fn drawn_scale(frame: (f64, f64), room: (f32, f32), wide: f32) -> f32 {
    let fit = drawn(frame, room, Zoom::Fit(0)).0;
    lb_scale(frame.0, frame.1, if fit > 0. { wide / fit } else { 1. })
}

/// "80%": how large it is drawn against its real size.
pub fn percent_of(frame: (f64, f64), wide: f32) -> String {
    format!("{:.0}%", f64::from(wide) / frame.0.max(1.) * 100.)
}

// ---- What crosses between the pane and whoever talks to `FigCraft` (the shell's socket client, later the daemon). ----

/// Why `FigCraft` could not answer. The pane words it ([`Display`](std::fmt::Display) is the plain English the log keeps).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesignFail {
    /// Not running and no `.figcraft` file in the project.
    NoFigcraft,
    /// `figcraft-cli` was not found.
    NoCli,
    /// Anything else, as the connection said it.
    Other(String),
}

impl std::fmt::Display for DesignFail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoFigcraft => f.write_str("FigCraft is not running and no .figcraft file was found in this project"),
            Self::NoCli => f.write_str("figcraft-cli was not found (looked on PATH and in ~/.local/bin)"),
            Self::Other(m) => f.write_str(m),
        }
    }
}

/// One refresh: the documents, the one on screen, its outline and comments, and whether the source is the running app (layers and
/// comments need it; a `.figcraft` file read through the CLI has neither).
#[derive(Clone, Debug, PartialEq)]
pub struct DesignRead {
    pub docs: Vec<DocInfo>,
    pub doc: String,
    pub outline: Outline,
    pub comments: Vec<Comment>,
    pub is_app: bool,
}

/// A change to the comments of a document, as the lightbox asks for it.
#[derive(Clone, Debug, PartialEq)]
pub enum CommentOp {
    Reply { id: i64, text: String },
    Resolve { id: i64, resolved: bool },
    Add { page: i64, frame: i64, x: f64, y: f64, text: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (400., 300.);

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let at = (100., 50.);
        let pan = zoom_at((0., 0.), SIZE, 1., 2., at);
        // The image point at (100,50) at zoom 1 is now at the same viewport spot.
        assert_eq!(to_view((0.25, 50. / 300.), pan, SIZE, 2.), at);
        let again = zoom_at(pan, SIZE, 2., 4., at);
        let (x, y) = to_view((0.25, 50. / 300.), again, SIZE, 4.);
        assert!((x - 100.).abs() < 1e-3 && (y - 50.).abs() < 1e-3);
    }

    #[test]
    fn pan_stays_inside_the_image_and_fit_resets_it() {
        assert_eq!(clamp_pan((50., 50.), SIZE, 2.), (0., 0.));
        assert_eq!(clamp_pan((-900., -900.), SIZE, 2.), (-400., -300.));
        assert_eq!(clamp_pan((-10., -10.), SIZE, 1.), (0., 0.));
        // Zooming out to fit pulls the pan back to the origin.
        assert_eq!(zoom_at((-400., -300.), SIZE, 2., 1., (200., 150.)), (0., 0.));
    }

    #[test]
    fn zoom_is_clamped() {
        assert_eq!((clamp_zoom(0.2, 8.), clamp_zoom(99., 8.), clamp_zoom(f32::NAN, 8.), clamp_zoom(3., 8.), clamp_zoom(3., 0.5)), (1., 8., 1., 3., 1.));
    }

    #[test]
    fn pins_follow_zoom_and_pan() {
        assert_eq!(to_view((0.5, 0.5), (0., 0.), SIZE, 1.), (200., 150.));
        assert_eq!(to_view((0.5, 0.5), (-200., -150.), SIZE, 2.), (200., 150.));
        assert_eq!(to_view((0., 1.), (-10., -20.), SIZE, 3.), (-10., 880.));
    }

    fn boxed(id: i64, x: f64, y: f64, w: f64, h: f64) -> Layer {
        Layer { id, name: format!("n{id}"), kind: "FRAME".into(), x, y, w, h }
    }

    #[test]
    fn hit_picks_the_last_box_in_paint_order_that_holds_the_point() {
        let ls = [boxed(1, 0., 100., 400., 300.), boxed(2, 10., 110., 100., 100.), boxed(3, 20., 120., 10., 10.), boxed(6, 90., 190., 100., 100.)];
        let id = |x, y| hit(&ls, x, y).map(|i| ls[i].id);
        assert_eq!(id(25., 125.), Some(3));
        assert_eq!(id(60., 150.), Some(2));
        assert_eq!(id(95., 195.), Some(6));
        assert_eq!(id(300., 350.), Some(1));
        assert_eq!(id(500., 500.), None);
    }

    #[test]
    fn maps_the_image_to_page_with_the_frame_origin() {
        assert_eq!(to_page((0., 4990.), (1440., 900.), (720., 450.), (360., 225.)), (720., 5440.));
        assert_eq!(to_page((-50., 10.), (100., 100.), (200., 200.), (0., 0.)), (-50., 10.));
        assert_eq!(to_page((5., 5.), (100., 100.), (0., 0.), (3., 3.)), (5., 5.));
        let root = boxed(1, 0., 100., 200., 100.);
        let l = Layer { x: 50., y: 150., w: 100., h: 50., ..root.clone() };
        assert_eq!(fractions(&root, &l), (0.25, 0.5, 0.5, 0.5));
        assert_eq!(fractions(&boxed(1, 0., 0., 0., 0.), &l), (0., 0., 0., 0.));
    }

    #[test]
    fn the_cache_key_changes_with_the_scale_in_hundredths() {
        assert_eq!(cache_key("d", 1, 2, 0.404), ("d".to_string(), 1, 2, 40));
        assert_ne!(cache_key("d", 1, 2, 0.4), cache_key("d", 1, 3, 0.4));
    }

    #[test]
    fn a_layer_and_a_point_are_placed_on_the_frame_as_it_is_drawn() {
        let one = |id, x, y, w, h| Layer { id, name: String::new(), kind: String::new(), x, y, w, h };
        let root = one(1, 100., 200., 400., 800.);
        assert_eq!(placed(&root, &one(2, 200., 400., 100., 80.), (200., 400.)), [50., 100., 50., 40.]);
        assert_eq!(placed_point(&root, (300., 600.), (200., 400.)), (100., 200.));
    }

    #[test]
    fn a_large_frame_fits_grows_in_steps_and_stops_at_the_most() {
        let (frame, room) = ((400., 800.), (600., 400.));
        assert_eq!(drawn(frame, room, Zoom::Fit(0)), (200., 400.));
        assert_eq!(drawn(frame, room, Zoom::Real), (400., 800.));
        assert_eq!(drawn(frame, room, Zoom::Fit(200)).0, 400. * ZOOM_MAX_REAL);
        assert_eq!(zoom_step(frame, room, Zoom::Fit(0), false), Zoom::Fit(0));
        assert_eq!(zoom_step(frame, room, Zoom::Fit(1), true), Zoom::Fit(2));
        let mut most = Zoom::Fit(0);
        for _ in 0..100 {
            most = zoom_step(frame, room, most, true);
        }
        let back = zoom_step(frame, room, most, false);
        assert!(drawn(frame, room, back).0 < drawn(frame, room, most).0);
        assert!(drawn(frame, room, zoom_step(frame, room, Zoom::Real, true)).0 > 400.);
        assert_eq!(percent_of(frame, 200.), "50%");
    }
}
