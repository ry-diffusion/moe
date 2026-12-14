//! The "/" popup of the composer, shell side: the pure parts live in `moe_ui::slash`; this wires them to the composer entity.

use gpui::{Context, Window};
use moe_core::Cmd;

use crate::app::Moe;
pub use moe_ui::slash::*;

impl Moe {
    /// What the popup lists now; empty when it is closed.
    pub fn slash_items(&self, cx: &gpui::App) -> Vec<Cmd> {
        if !self.ui.slash_open {
            return vec![];
        }
        let text = self.composer.read(cx).value().to_string();
        let Some((mark, q, at)) = self.popup_of(&text) else { return vec![] };
        if mark == '@' && at.is_some() {
            // A group chat (card #647): "@" lists the participants you can call, the projects and the Fujoshi.
            return self.group_items(q);
        }
        if mark == '@' {
            // The bots come first and need no listing; the files wait for theirs (card #616).
            let bots: Vec<&str> = moe_host::bots::matching(self.door_bots(), q).into_iter().map(|b| b.name.as_str()).collect();
            return moe_ui::mention::items(&bots, self.ui.mention_files(&self.mention_dir()), q, &self.i18n.t("bot-badge"));
        }
        commands(&text, q, self.cur().map_or(&[][..], |s| &s.t.commands), &self.i18n)
    }

    /// Runs `f` and swallows the key when the popup is showing; otherwise the composer gets it.
    pub fn slash_key(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Self, &mut Context<Self>)) {
        if self.slash_items(cx).is_empty() {
            return;
        }
        f(self, cx);
        cx.stop_propagation();
    }

    /// Moves the highlighted row by `d`, wrapping.
    pub fn slash_move(&mut self, d: isize, cx: &mut Context<Self>) {
        let n = self.slash_items(cx).len();
        if self.ui.slash_move(d, n) {
            cx.notify();
        }
    }

    /// Inserts the chosen row like any command; /clear needs its own Enter (it ends the session for good).
    pub fn slash_pick(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.slash_items(cx).into_iter().nth(idx) else { return };
        let text = self.composer.read(cx).value().to_string();
        let (mark, at) = self.popup_of(&text).map_or(('/', None), |(m, _, at)| (m, at));
        let value = match at {
            Some(at) => format!("{}@{} ", &text[..at], c.name),
            None => complete(&text, mark, &c.name),
        };
        self.ui.slash_close();
        self.composer.update(cx, |s, cx| {
            crate::app::fill_composer(s, value, window, cx);
        });
        cx.notify();
    }
}
