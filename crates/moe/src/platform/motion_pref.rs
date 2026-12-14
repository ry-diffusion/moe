//! The macOS "Reduce motion" setting (System Settings → Accessibility → Display), mirrored into `moe_ui::motion::Motion`
//! (card #620). It is read when the window opens and every time the window becomes active, which is when the user
//! comes back from changing it: no polling, nothing runs while Moe sits idle.

use gpui::{App, Entity, Window};
use moe_ui::motion::Motion;

#[cfg(target_os = "macos")]
fn system_reduce_motion() -> bool {
    use objc2_app_kit::NSWorkspace;
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(not(target_os = "macos"))]
fn system_reduce_motion() -> bool {
    false
}

/// Reads the setting into the global. `MOE_REDUCE_MOTION=1` forces it on (for trying it without the OS setting).
pub fn refresh(cx: &mut App) {
    let reduce = std::env::var_os("MOE_REDUCE_MOTION").is_some_and(|v| v == "1") || system_reduce_motion();
    if Motion::reduce(cx) != reduce || cx.try_global::<Motion>().is_none() {
        tracing::info!(reduce, "reduce motion");
        Motion::set_reduce(cx, reduce);
    }
}

/// Reads it now and again each time `window` is activated.
pub fn install<T: 'static>(view: &Entity<T>, window: &mut Window, cx: &mut App) {
    refresh(cx);
    view.update(cx, |_, cx| cx.observe_window_activation(window, |_, _, cx| refresh(cx)).detach());
}
