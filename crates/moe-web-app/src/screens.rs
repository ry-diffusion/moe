//! Settings and the Task Manager as screens inside the one browser window (card #724, ADR 0049 sections 2 and 9).
//!
//! A browser tab has no second window to open, so on the web platform the two are drawn over the frame, below the same title and with a way
//! back. The desktop keeps its dialog and its pane: nothing here is in `moe-ui`, so nothing changes there. [`WebShell::set_single_window`] is the
//! switch the card asked for: off, the two stay what they were before this card on the web (not available), on, they open as screens.

use gpui::prelude::*;
use gpui::{Context, IntoElement, Window, div, px};
use moe_ui::settings::SettingsView;
use moe_ui::theme::{Pal, z};

use crate::WebShell;

/// What fills the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Chat,
    Settings,
    TaskManager,
}

impl WebShell {
    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// The switch: true (the default) opens Settings and the Task Manager as screens of this window; false leaves them unavailable.
    pub fn set_single_window(&mut self, on: bool, cx: &mut Context<Self>) {
        self.single_window = on;
        if !on {
            self.close_screen(cx);
        }
    }

    pub(crate) fn toggle_screen(&mut self, to: Screen, window: &mut Window, cx: &mut Context<Self>) {
        if !self.single_window {
            tracing::info!(?to, "screen refused: the single-window switch is off");
            return;
        }
        if self.screen == to {
            self.close_screen(cx);
            return;
        }
        if to == Screen::Settings {
            let main = cx.entity();
            let view = cx.new(|cx| SettingsView::new(main, window.window_handle(), window, cx));
            self.settings_view = Some(view);
        }
        self.screen = to;
        cx.notify();
    }

    pub fn close_screen(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::Chat;
        self.settings_view = None;
        cx.notify();
    }

    /// The screen over the frame, when one is open: a header with the title and a way back, then the body.
    pub(crate) fn screen_overlay(&mut self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let p = Pal::of(cx);
        let (title, id, body) = match self.screen {
            Screen::Chat => return None,
            Screen::Settings => {
                let view = self.settings_view.clone()?;
                (self.i18n.t("set-title"), "screen-settings", div().size_full().child(view).into_any_element())
            }
            Screen::TaskManager => (self.i18n.t("panel-resources"), "screen-taskmgr", moe_ui::Ui::taskmgr_panel(self, &p, cx)),
        };
        let back = self.i18n.t("web-close-screen");
        Some(
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_col()
                .bg(p.content)
                .text_color(p.text)
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .h(z(48.))
                        .px(px(16.))
                        .child(div().text_size(z(15.)).child(title))
                        .child(
                            div()
                                .id("screen-close")
                                .debug_selector(|| "screen-close".to_string())
                                .cursor_pointer()
                                .text_color(p.muted)
                                .child(format!("× {back}"))
                                .on_click(cx.listener(|this, _, _, cx| this.close_screen(cx))),
                        ),
                )
                .child(div().flex_1().min_h_0().child(body))
                .into_any_element(),
        )
    }
}
