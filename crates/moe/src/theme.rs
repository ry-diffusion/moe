//! The theme lives in `moe-ui`; this adds the one thing the UI crate must not do: read the saved
//! Appearance setting.

use gpui::{App, Window};

pub use moe_ui::theme::*;

/// Follows the Appearance setting (system, light or dark).
pub fn apply_theme(window: Option<&mut Window>, cx: &mut App) {
    apply_theme_with(moe_host::settings::Settings::load().appearance.as_deref(), window, cx);
}
