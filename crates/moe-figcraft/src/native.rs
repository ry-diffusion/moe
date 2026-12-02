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
            .filter(|c| d.node(*c).is_some_and(figcraft_doc::Node::is_frame_like))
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
