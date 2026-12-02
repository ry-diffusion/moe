//! Spike (card #162): open a `.figcraft` and draw it in-process with FigCraft's own crates, no
//! app and no socket. Behind the `native` feature; nothing in the app calls it.

use std::path::Path;

use figcraft_doc::{Document, NodeId};
use figcraft_geom::Point;

#[derive(Debug, thiserror::Error)]
pub enum NativeError {
    #[error("figcraft file: {0}")]
    Load(String),
    #[error("no layer {0}")]
    NoLayer(i64),
    #[error("layer {0} draws nothing")]
    Empty(i64),
}

/// A loaded document.
pub struct Doc(pub Document);

/// Straight (not premultiplied) RGBA8, row-major.
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub fn open(path: &Path) -> Result<Doc, NativeError> {
    figcraft_text::scan_system_fonts();
    let (doc, issues) = figcraft_format::load_file(path).map_err(|e| NativeError::Load(e.to_string()))?;
    if !issues.is_empty() {
        tracing::warn!(count = issues.len(), "figcraft file loaded with issues");
    }
    Ok(Doc(doc))
}

impl Doc {
    /// Top-level frame-like layers of every page, as (id, width, height) in page units.
    pub fn frames(&self) -> Vec<(i64, f64, f64)> {
        let d = &self.0;
        d.pages
            .iter()
            .filter_map(|p| d.node(*p))
            .flat_map(|p| p.children.iter().copied())
            .filter(|c| d.node(*c).is_some_and(|n| n.kind.is_frame_like()))
            .filter_map(|c| d.world_bounds(c).map(|b| (c.0 as i64, b.width(), b.height())))
            .collect()
    }
}

/// Draw one layer at `scale`, as `ui.render` does for a node id.
pub fn render_frame(doc: &Doc, frame: i64, scale: f64) -> Result<Rgba, NativeError> {
    let id = NodeId(u64::try_from(frame).map_err(|_| NativeError::NoLayer(frame))?);
    doc.0.node(id).ok_or(NativeError::NoLayer(frame))?;
    let pix = figcraft_render::render_node(&doc.0, id, scale).ok_or(NativeError::Empty(frame))?;
    Ok(Rgba { width: pix.width(), height: pix.height(), data: figcraft_render::to_rgba8(&pix) })
}

/// The deepest visible, unlocked layer under a page point inside `frame` (a deep pick).
pub fn hit_test(doc: &Doc, frame: i64, x: f64, y: f64) -> Option<i64> {
    let root = NodeId(u64::try_from(frame).ok()?);
    let opts = figcraft_doc::geometry::HitOpts { deep: true, ..Default::default() };
    figcraft_doc::geometry::hit_in_opts(&doc.0, root, Point::new(x, y), 0.0, None, opts, None).map(|n| n.0 as i64)
}

#[cfg(test)]
mod tests {
    use figcraft_doc::{Document, NodeKind};

    use super::{Doc, hit_test, render_frame};

    #[test]
    fn renders_frame_and_hit_tests_deepest_child() {
        let mut raw = Document::new("test");
        let page = raw.first_page().expect("page");
        let frame = raw.create(page, NodeKind::Frame, "Frame", 10.0, 20.0, 100.0, 80.0).expect("frame");
        let child = raw.create(frame, NodeKind::Rectangle, "Box", 15.0, 10.0, 30.0, 20.0).expect("child");
        let doc = Doc(raw);

        assert_eq!(doc.frames(), vec![(frame.0 as i64, 100.0, 80.0)]);
        let img = render_frame(&doc, frame.0 as i64, 2.0).expect("render");
        assert_eq!((img.width, img.height), (200, 160));
        assert_eq!(img.data.len(), 200 * 160 * 4);

        // Inside child (page coords: x in 25..55, y in 30..50) hits child; outside child hits frame; outside frame misses.
        assert_eq!(hit_test(&doc, frame.0 as i64, 35.0, 40.0), Some(child.0 as i64));
        assert_eq!(hit_test(&doc, frame.0 as i64, 90.0, 80.0), Some(frame.0 as i64));
        assert_eq!(hit_test(&doc, frame.0 as i64, 0.0, 0.0), None);
    }
}
