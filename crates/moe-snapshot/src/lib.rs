//! Moe draws its own picture (card #816). [`scene`] says what a picture shows and is plain data (the MCP tool, which has no gpui, writes
//! the renderer's command line with it); [`render`] draws it offscreen with gpui's headless renderer and writes the PNG to a temp folder.
//! There is no screen capture anywhere: the pixels are the ones gpui painted for this process's own offscreen window, from fictitious
//! data ([`fake`]). The `snapshot` feature (or the tests) turns the renderer on; the app and the daemon never link this crate.

pub mod scene;

#[cfg(any(test, feature = "snapshot"))]
pub mod fake;
#[cfg(any(test, feature = "snapshot"))]
pub mod render;

/// The renderer's binary name, looked up by the `snapshot_ui` MCP tool.
pub const BIN: &str = "moe-snapshot";
