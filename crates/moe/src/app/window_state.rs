//! The window tells `snapshot_ui` what it shows (card #817): the screen (with the Settings page), the tab, the size, the scale and the
//! theme, and nothing else (no titles, paths, tokens or settings; see `moe_host::window_state`). Written only when the value changes, so a
//! frame costs a comparison. The session open is the `chat` screen: the renderer's sessions are fictitious, so no key or id is sent.

use std::sync::Mutex;

use gpui::{Context, Window};
use moe_snapshot::scene::{Screen as Shot, SettingsPage, Spec, Tab, Theme};
use moe_ui::nav::Screen;

use super::Moe;

/// What the last frame published; a frame writes only when this differs.
static LAST: Mutex<Option<Spec>> = Mutex::new(None);

/// What a frame knows about the window, before it becomes a [`Spec`].
pub(crate) struct Seen<'a> {
    pub screen: &'a Screen,
    /// The page index of the open Settings panel, if it is open.
    pub settings_page: Option<usize>,
    pub chat_tab: bool,
    /// The window's logical size.
    pub size: (f32, f32),
    pub scale_factor: f32,
    pub dark: bool,
}

/// The pure part: the window's state as the renderer's spec.
pub(crate) fn spec_of(seen: &Seen) -> Spec {
    let screen = match (seen.settings_page, seen.screen) {
        (Some(ix), _) => Shot::Settings(SettingsPage::ALL.get(ix).copied().unwrap_or_default()),
        (None, Screen::Session(_)) => Shot::Chat,
        (None, Screen::Board(_)) => Shot::Board,
        (None, Screen::Create | Screen::NewChat) => Shot::Sidebar,
    };
    let clamp = |v: f32| (v.round() as u32).clamp(320, 4096);
    Spec {
        screen,
        width: clamp(seen.size.0),
        height: clamp(seen.size.1),
        scale: if seen.scale_factor > 1.5 { 2 } else { 1 },
        theme: if seen.dark { Theme::Dark } else { Theme::Light },
        tab: if seen.chat_tab { Tab::Chat } else { Tab::Code },
    }
}

impl Moe {
    /// Publishes the window's state when it changed since the last frame (tests never write the file).
    pub(crate) fn publish_window_state(&self, window: &Window, cx: &Context<Self>) {
        if cfg!(test) {
            return;
        }
        let settings_page = self.settings_view.as_ref().and_then(gpui::WeakEntity::upgrade).map(|v| v.read(cx).state.read(cx).selected_index().page_ix);
        let size = window.viewport_size();
        let spec = spec_of(&Seen {
            screen: &self.current_screen(),
            settings_page,
            chat_tab: self.tab() == moe_ui::tab::MainTab::Chat,
            size: (f32::from(size.width), f32::from(size.height)),
            scale_factor: window.scale_factor(),
            dark: crate::theme::Pal::of(cx).dark,
        });
        let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if *last != Some(spec) {
            moe_host::window_state::publish(&spec);
            *last = Some(spec);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen<'a>(screen: &'a Screen) -> Seen<'a> {
        Seen { screen, settings_page: None, chat_tab: false, size: (1400., 900.), scale_factor: 1., dark: false }
    }

    #[test]
    fn the_screen_maps_to_the_scene_and_settings_wins_with_its_page() {
        let s = |sc: &Screen| spec_of(&seen(sc)).screen;
        assert_eq!(s(&Screen::Session("k".into())), Shot::Chat);
        assert_eq!(s(&Screen::Board("/p".into())), Shot::Board);
        assert_eq!((s(&Screen::NewChat), s(&Screen::Create)), (Shot::Sidebar, Shot::Sidebar));
        let sc = Screen::Session("k".into());
        for (ix, page) in SettingsPage::ALL.into_iter().enumerate() {
            assert_eq!(spec_of(&Seen { settings_page: Some(ix), ..seen(&sc) }).screen, Shot::Settings(page));
        }
        assert_eq!(spec_of(&Seen { settings_page: Some(99), ..seen(&sc) }).screen, Shot::Settings(SettingsPage::General), "an unknown page falls back");
    }

    #[test]
    fn size_scale_theme_and_tab_follow_the_window_and_the_size_is_clamped() {
        let sc = Screen::NewChat;
        let big = spec_of(&Seen { size: (9000.4, 100.), scale_factor: 2., dark: true, chat_tab: true, ..seen(&sc) });
        assert_eq!((big.width, big.height, big.scale, big.theme, big.tab), (4096, 320, 2, Theme::Dark, Tab::Chat));
        let odd = spec_of(&Seen { size: (1279.6, 800.2), scale_factor: 1.25, ..seen(&sc) });
        assert_eq!((odd.width, odd.height, odd.scale, odd.theme, odd.tab), (1280, 800, 1, Theme::Light, Tab::Code));
    }
}
