//! The window tells `snapshot_ui` what it shows (card #817): the screen, the size, the scale and the theme, and nothing else (no titles,
//! paths, tokens or settings; see `moe_host::window_state`). Written only when the value changes, so a frame costs a comparison.

use std::sync::Mutex;

use gpui::{Context, Window};
use moe_snapshot::scene::{Screen as Shot, Spec, Theme};
use moe_ui::nav::Screen;

use super::Moe;

/// What the last frame published; a frame writes only when this differs.
static LAST: Mutex<Option<Spec>> = Mutex::new(None);

impl Moe {
    /// The state a snapshot of this window should draw.
    fn window_spec(&self, window: &Window, cx: &Context<Self>) -> Spec {
        let settings_open = self.settings_view.as_ref().is_some_and(|w| w.upgrade().is_some());
        let screen = match self.current_screen() {
            _ if settings_open => Shot::Settings(moe_snapshot::scene::SettingsPage::General),
            Screen::Session(_) => Shot::Chat,
            Screen::Board(_) => Shot::Board,
            Screen::Create | Screen::NewChat => Shot::Sidebar,
        };
        let size = window.viewport_size();
        let clamp = |v: f32| (v.round() as u32).clamp(320, 4096);
        Spec {
            screen,
            width: clamp(f32::from(size.width)),
            height: clamp(f32::from(size.height)),
            scale: if window.scale_factor() > 1.5 { 2 } else { 1 },
            theme: if crate::theme::Pal::of(cx).dark { Theme::Dark } else { Theme::Light },
        }
    }

    /// Publishes the window's state when it changed since the last frame (tests never write the file).
    pub(crate) fn publish_window_state(&self, window: &Window, cx: &Context<Self>) {
        if cfg!(test) {
            return;
        }
        let spec = self.window_spec(window, cx);
        let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if *last != Some(spec) {
            moe_host::window_state::publish(&spec);
            *last = Some(spec);
        }
    }
}
