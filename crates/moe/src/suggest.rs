//! The dimmed next-message suggestion of an empty composer, shell side: the choice and the accept rule live in `moe_ui::suggest`.

use gpui::{Context, Window};

use crate::app::Moe;
pub use moe_ui::suggest::*;

impl Moe {
    /// The suggestion for the current session (or the new-session screen).
    pub fn suggestion(&self) -> Option<String> {
        let example = self.i18n.t("suggest-example");
        let agent = self.cur().and_then(|s| s.t.suggestion.as_deref());
        let fresh = self.cur().is_none_or(|s| self.items_of(s).is_empty());
        choose(agent, fresh, &example).map(str::to_string)
    }

    /// Fills the composer with the suggestion (without sending) and swallows the key; otherwise the composer gets it.
    pub fn suggest_accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sug = self.suggestion();
        let typed = self.composer.read(cx).value().to_string();
        if !accepts(&typed, !self.slash_items(cx).is_empty(), sug.as_deref()) {
            return;
        }
        if let Some(s) = sug {
            self.composer.update(cx, |c, cx| {
                crate::app::fill_composer(c, s, window, cx);
            });
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Shows the suggestion as the composer's dimmed placeholder (only re-set when it changes).
    pub fn sync_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let want = if self.writing_in_group() { self.group_placeholder() } else { self.suggestion().unwrap_or_else(|| self.i18n.t("composer-placeholder")) };
        if want != self.placeholder {
            self.placeholder.clone_from(&want);
            self.composer.update(cx, |c, cx| c.set_placeholder(want, window, cx));
        }
    }
}
