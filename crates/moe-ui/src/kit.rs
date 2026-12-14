//! The small drawing helpers every screen shares (card #659): a phosphor icon, a named element id, a stable per-row key. They used to sit in
//! the shell's `view` module; the screens that moved to `moe-ui` need them there.

use gpui::{ElementId, Hsla, Styled as _, svg};

use crate::theme::z;

/// An icon (a path from `moe_core::ph!`) at `size` logical pixels, zoomed with the app's scale.
pub fn icon(path: &'static str, size: f32, color: Hsla) -> gpui::Svg {
    svg().path(path).size(z(size)).flex_none().text_color(color)
}

/// An element id from a name and a number.
pub fn eid(name: &'static str, n: u64) -> ElementId {
    ElementId::NamedInteger(name.into(), n)
}

/// Stable per-row key across sessions.
pub fn key(sid: u64, idx: usize) -> u64 {
    sid * 1_000_000 + idx as u64
}
