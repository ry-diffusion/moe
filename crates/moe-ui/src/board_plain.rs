//! The project's default view in plain words (card #624, moved here by card #701): what is being done, what is ready to test and what needs
//! the user, by card title. Lanes, gates, workers and branches stay behind "Details". `summary` is plain data; `plain_strip` draws it with
//! the "Details" switch, whose state comes through [`ShellReads::board_details`] and flips through [`ShellActions::toggle_board_details`].

use gpui::component::{h_flex, v_flex};
use gpui::{div, prelude::*, AnyElement, Context, Hsla};
use moe_i18n::I18n;
use moe_proto::{CardView, Lane};

use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal};
use crate::theme::{RAD_MD, SP_1, SP_3, TXT_BASE, TXT_MD};
use crate::ui::Ui;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub doing: Vec<String>,
    pub ready: Vec<String>,
    pub need_you: Vec<String>,
    pub done: usize,
}

pub fn summary(cards: &[CardView]) -> Summary {
    let mut s = Summary::default();
    for c in cards {
        let t = c.title.trim().to_string();
        match c.lane {
            Lane::Building | Lane::Validating => s.doing.push(t),
            Lane::Ready => s.ready.push(t),
            Lane::NeedsYou => s.need_you.push(t),
            Lane::Done => s.done += 1,
            Lane::Inbox | Lane::Paused => {}
        }
    }
    s
}

impl Ui {
    /// The plain-words strip of the board and its "Details" switch.
    pub fn plain_strip<V: ShellReads + ShellActions>(&self, shell: &V, i: &I18n, plain: &Summary, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let details = shell.board_details();
        let line = |key: &str, titles: &[String], color: Hsla| -> Option<AnyElement> {
            // Two lines at most, the count first: the lanes below have every card (card #1090).
            (!titles.is_empty()).then(|| div().w_full().text_size(z(TXT_BASE)).text_color(color).line_clamp(2).text_ellipsis().child(i.ta(key, &[("n", titles.len().into()), ("what", titles.join(" · ").into())])).into_any_element())
        };
        h_flex()
            .id("board-plain")
            .debug_selector(|| "board-plain".into())
            .w_full()
            .items_start()
            .gap(z(SP_3))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_1))
                    .children(line("plain-doing", &plain.doing, p.text))
                    .children(line("plain-ready", &plain.ready, p.green))
                    .children(line("plain-need-you", &plain.need_you, p.amber))
                    .when(plain.doing.is_empty() && plain.ready.is_empty() && plain.need_you.is_empty(), |d| d.child(div().text_size(z(TXT_BASE)).text_color(p.muted).child(i.t("plain-idle"))))
                    .when(plain.done > 0, |d| d.child(div().text_size(z(TXT_MD)).text_color(p.muted).child(i.ta("plain-done", &[("n", plain.done.into())])))),
            )
            .child(
                div()
                    .id("board-details-toggle")
                    .debug_selector(|| "board-details-toggle".into())
                    .flex_none()
                    .px(z(SP_3))
                    .py(z(SP_1))
                    .rounded(z(RAD_MD))
                    .cursor_pointer()
                    .text_size(z(TXT_MD))
                    .text_color(p.muted)
                    .hover(move |s| s.bg(p.hover))
                    .child(i.t(if details { "plain-hide-details" } else { "plain-details" }))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_board_details(cx))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str, lane: Lane) -> CardView {
        serde_json::from_value(serde_json::json!({"id": 1, "title": title, "lane": lane})).unwrap()
    }

    #[test]
    fn lanes_become_plain_groups() {
        let s = summary(&[card("a loja", Lane::Building), card("o placar", Lane::Validating), card("o menu", Lane::Ready), card("abrir o Studio", Lane::NeedsYou), card("x", Lane::Done), card("depois", Lane::Inbox)]);
        assert_eq!(s, Summary { doing: vec!["a loja".into(), "o placar".into()], ready: vec!["o menu".into()], need_you: vec!["abrir o Studio".into()], done: 1 });
    }
}
