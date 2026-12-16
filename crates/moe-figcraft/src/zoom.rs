//! Zoom and pan of the lightbox image: plain arithmetic, in `moe_core::design` since card #704 (the remote client draws the lightbox too).

pub use moe_core::design::{ZOOM_MAX_REAL, clamp_pan, clamp_zoom, to_view, zoom_at};
