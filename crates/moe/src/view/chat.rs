use gpui::{
    AnyElement, Context, FontWeight, IntoElement, div,
    img};
use gpui::component::v_flex;
use moe_core::{Img, Item};

use crate::app::Moe;
use crate::spinner::ispinner;
use crate::theme::{Pal, z};
use crate::theme::{SP_4, TXT_MD, TXT_HEAD};
use super::*;
use moe_proto::client::ItemWindow;

/// Transcript rows as item ranges: a run of tool calls is one row ("Worked for …"), turn ends have none.
#[cfg(test)]
pub(crate) fn transcript_rows(items: &moe_core::Items) -> Vec<(usize, usize)> {
    rows_in(ItemWindow::whole(items))
}

/// [`transcript_rows`] over a window: the rows of the items it holds, with absolute indices. A window that does not start at 0
/// can begin with the tail of a row whose head is older; the caller decides what to do with that first row.
pub(crate) fn rows_in(items: ItemWindow<'_>) -> Vec<(usize, usize)> {
    moe_ui::chat::rows_in(items, |it| matches!(it, Item::Tool(t) if moe_host::moe_cards::is_card(t.server.as_deref(), t.name.as_deref())))
}

/// The text and images of the `Item::Agent`s of one row, as one item (a row of a single item is that item).
#[cfg(test)]
pub(super) fn joined_agent(items: &moe_core::Items, start: usize, end: usize) -> Item {
    joined_in(ItemWindow::whole(items), start, end)
}

#[cfg(test)]
pub(super) use moe_ui::chat::joined_in;
#[cfg(test)]
pub(crate) use moe_ui::chat::{arrivals, list_splice};

impl Moe {
    /// The chat of the open session (the `Ui` draws it; see [`moe_ui::Ui::chat`]).
    pub(super) fn chat(&mut self, p: &Pal, gutter: gpui::Pixels, cx: &mut Context<Self>) -> AnyElement {
        moe_ui::Ui::chat(self, p, gutter, cx)
    }

    /// The seed of the thinking verbs: the session and its latest user message (by absolute index, so paging does not change it).
    pub(crate) fn thinking_seed(&self, s: &dyn moe_proto::SessionRead) -> u64 {
        moe_ui::chat::thinking_seed(self.items_of(s), s.id())
    }

    /// The one image thumbnail (it is `impl Ui` now, card #659; this keeps the callers' spelling).
    pub(crate) fn thumb(&self, image: &Img, max: f32, p: &Pal) -> AnyElement {
        self.ui.thumb(&self.i18n, image, max, p)
    }

    /// Startup screen while plugins compile/load.
    pub(super) fn splash(&self, p: &Pal) -> AnyElement {
        let p = *p;
        let loading = self.door_plugins_loading();
        let text = match loading {
            Some(name) => self.i18n.ta("boot-plugin", &[("name", name.into())]),
            None => self.i18n.t("boot"),
        };
        v_flex()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .items_center()
            .justify_center()
            .gap(z(SP_4))
            .bg(p.content.opacity(1.))
            .child(img("moe/mark.png").size(z(96.)).with_animation("splash-mark", moe_ui::motion::timed(moe_ui::motion::SPLASH), |el, v| el.opacity(v).size(z(96.) * (0.875 + 0.125 * v))))
            .child(div().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).child("Moe"))
            .child(ispinner("splash-spinner", 20., p.muted))
            .child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(text))
            .into_any_element()
    }
}

#[cfg(test)]
mod list_tests {
    use super::*;
    use moe_core::{Tool, ToolStatus};

    pub(super) fn tool() -> Item {
        Item::Tool(Tool { id: String::new(), title: String::new(), kind: String::new(), status: ToolStatus::Pending, command: None, output: String::new(), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![] })
    }

    #[test]
    fn tool_runs_group_and_turn_end_has_no_row() {
        let items = vec![Item::Chapter { title: "a".into() }, tool(), tool(), Item::Chapter { title: "b".into() }, tool(), Item::TurnEnd { secs: 1, stop: String::new() }];
        assert_eq!(transcript_rows(&items.clone().into()), vec![(0, 1), (1, 3), (3, 4), (4, 5)]);
    }

    pub(super) fn named(server: &str, name: &str) -> Item {
        let Item::Tool(mut t) = tool() else { unreachable!() };
        t.server = Some(server.into());
        t.name = Some(name.into());
        Item::Tool(t)
    }

    #[test]
    fn moe_cards_are_their_own_rows_and_split_groups() {
        let bash = || named("shell", "bash");
        let items = vec![bash(), bash(), named("moe", "board_add"), bash(), bash()];
        assert_eq!(transcript_rows(&items.clone().into()), vec![(0, 2), (2, 3), (3, 5)]);
        let items = vec![named("moe", "board_add"), named("moe", "board_move")];
        assert_eq!(transcript_rows(&items.clone().into()), vec![(0, 1), (1, 2)]);
        // Unmapped moe tools and other servers' tools keep grouping.
        let items = vec![named("moe", "nope"), named("other", "board_add"), named("moe", "board_add")];
        assert_eq!(transcript_rows(&items.clone().into()), vec![(0, 2), (2, 3)]);
    }

    fn agent(t: &str) -> Item {
        Item::Agent { text: t.into(), images: vec![] }
    }

    fn end() -> Item {
        Item::TurnEnd { secs: 1, stop: String::new() }
    }

    #[test]
    fn an_answer_stored_in_two_items_is_one_row() {
        // The shape seen in #574: the table's first lines, the turn end, then the rest of the same answer.
        let items = vec![agent("a\n\n| x |\n|---|\n|"), end(), agent(" 1 |"), end()];
        assert_eq!(transcript_rows(&items.clone().into()), vec![(0, 3)]);
        let joined = joined_agent(&items.clone().into(), 0, 3);
        assert!(matches!(&joined, Item::Agent { text, .. } if text == "a\n\n| x |\n|---|\n| 1 |"));
        // Silent Done decisions are as invisible as the turn end.
        let done = Item::Orchestrator { decision: moe_core::Decision::Done, sent: false };
        assert_eq!(transcript_rows(&vec![agent("a"), done, agent("b")].into()), vec![(0, 3)]);
    }

    #[test]
    fn what_the_user_sees_between_two_answers_keeps_them_apart() {
        let thought = Item::Thought { text: "hm".into() };
        assert_eq!(transcript_rows(&vec![agent("a"), tool(), agent("b")].into()), vec![(0, 1), (1, 2), (2, 3)]);
        assert_eq!(transcript_rows(&vec![agent("a"), thought, agent("b")].into()), vec![(0, 1), (1, 2), (2, 3)]);
        let user = Item::User { text: "q".into(), images: vec![], files: vec![], at: 0, system: None };
        assert_eq!(transcript_rows(&vec![agent("a"), end(), user, agent("b")].into()), vec![(0, 1), (2, 3), (3, 4)]);
        // A lone answer, with or without its turn end, is a single row as before.
        assert_eq!(transcript_rows(&vec![agent("a"), end()].into()), vec![(0, 1)]);
    }

    #[test]
    fn splice_replaces_footer_and_new_rows() {
        assert_eq!(list_splice(5, 5), None);
        assert_eq!(list_splice(5, 7), Some((4, 5, 3)));
        assert_eq!(list_splice(5, 3), Some((2, 5, 1)));
        assert_eq!(list_splice(0, 1), Some((0, 0, 1)));
    }

    #[test]
    fn only_a_live_arrival_at_the_tail_is_animated() {
        // 5 → 6: the old footer slot (row 4) became a row.
        assert_eq!(arrivals(5, 6), Some(4..5));
        assert_eq!(arrivals(5, 7), Some(4..6), "a message and the answer together");
        assert_eq!(arrivals(5, 5), None);
        assert_eq!(arrivals(5, 3), None, "a shrink");
        assert_eq!(arrivals(5, 30), None, "a catch-up is not a live message");
        assert_eq!(arrivals(0, 3), None);
    }
}
