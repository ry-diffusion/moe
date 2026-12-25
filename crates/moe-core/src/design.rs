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
}
