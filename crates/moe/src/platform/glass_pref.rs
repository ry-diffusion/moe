//! The window's glass (card #732): the blurred material behind the sidebar on macOS, off under the system's "Reduce
//! transparency" setting (System Settings → Accessibility → Display) and on every other platform. Read when the window opens
//! and every time it becomes active, which is when the user comes back from changing the setting: no polling.

use gpui::{App, Entity, Window, WindowBackgroundAppearance};
use moe_ui::theme::Glass;

#[cfg(target_os = "macos")]
fn system_reduce_transparency() -> bool {
    use objc2_app_kit::NSWorkspace;
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}

#[cfg(not(target_os = "macos"))]
fn system_reduce_transparency() -> bool {
    false
}

/// Whether the window is glass: the platform has the material and neither the system setting nor `MOE_REDUCE_TRANSPARENCY=1`
/// (for trying the fallback without the OS setting) asks for solid surfaces.
pub fn wanted(platform_has_glass: bool, env_reduce: bool, system_reduce: bool) -> bool {
    platform_has_glass && !env_reduce && !system_reduce
}

/// The window background that goes with it.
pub fn background(glass: bool) -> WindowBackgroundAppearance {
    if glass { WindowBackgroundAppearance::Blurred } else { WindowBackgroundAppearance::Opaque }
}

fn read() -> bool {
    wanted(Glass::DEFAULT, std::env::var_os("MOE_REDUCE_TRANSPARENCY").is_some_and(|v| v == "1"), system_reduce_transparency())
}

/// What the window opens with (before there is a window to refresh).
pub fn initial(cx: &mut App) -> WindowBackgroundAppearance {
    let glass = read();
    Glass::set(cx, glass);
    background(glass)
}

/// Reads the setting into the global and the window; the theme is applied again when it changed, since the frame's backdrop
/// depends on it.
pub fn refresh(window: &mut Window, cx: &mut App) {
    let glass = read();
    if Glass::on(cx) != glass || cx.try_global::<Glass>().is_none() {
        tracing::info!(glass, "window glass");
        Glass::set(cx, glass);
        window.set_background_appearance(background(glass));
        crate::theme::apply_theme(Some(window), cx);
        window.refresh();
    }
}

/// Reads it now and again each time `window` is activated.
pub fn install<T: 'static>(view: &Entity<T>, window: &mut Window, cx: &mut App) {
    refresh(window, cx);
    view.update(cx, |_, cx| cx.observe_window_activation(window, |_, window, cx| refresh(window, cx)).detach());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_needs_the_platform_and_no_reduce_transparency() {
        assert!(wanted(true, false, false));
        assert!(!wanted(false, false, false), "Windows and Linux are opaque");
        assert!(!wanted(true, false, true), "Reduce transparency turns it off");
        assert!(!wanted(true, true, false), "and so does the environment switch");
        assert_eq!(background(true), WindowBackgroundAppearance::Blurred);
        assert_eq!(background(false), WindowBackgroundAppearance::Opaque);
    }
}
