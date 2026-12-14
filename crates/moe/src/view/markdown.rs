use gpui::Context;
use moe_proto::SessionRead;

use crate::app::Moe;

#[cfg(test)]
use moe_ui::markdown::{table_has_long_word, table_style};

pub(super) fn leading_card_id(s: &dyn SessionRead) -> Option<i64> {
    if let Some(id) = s.card_id() {
        return Some(id);
    }
    let rest = s.display_title().trim_start().strip_prefix('#')?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() { None } else { digits.parse().ok() }
}

impl Moe {
    /// One markdown view of the chat; the `Ui` draws it, the shell answers its card links (card #657).
    pub(super) fn md_view(&self, id: gpui::ElementId, text: &str, cx: &mut Context<Self>) -> gpui::component::text::TextView {
        self.ui.md_view(id, text, cx)
    }
}

#[cfg(test)]
mod table_tests {
    use super::*;
    use gpui::component::text::TextView;
    use moe_core::Item;

    /// One markdown table in a column `width` wide, the way the chat draws it.
    struct Harness {
        md: String,
        width: f32,
        fixed: bool,
    }

    impl gpui::Render for Harness {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            use gpui::{InteractiveElement as _, ParentElement as _, Styled as _};
            let view = TextView::markdown("t", self.md.clone());
            let view = if self.fixed { view.style(table_style(table_has_long_word(&self.md))) } else { view };
            gpui::div().w(gpui::px(self.width)).child(gpui::div().debug_selector(|| "tbl".into()).child(view))
        }
    }

    fn table_height(md: &str, width: f32, fixed: bool, cx: &mut gpui::TestAppContext) -> f32 {
        cx.update(gpui::component::init);
        let md = md.to_string();
        let (_, vcx) = cx.add_window_view(move |_, _| Harness { md, width, fixed });
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        f32::from(vcx.debug_bounds("tbl").expect("the table was laid out").size.height)
    }

    const NARROW: &str = "| Tamanho | Pasta apagada |\n|---|---|\n| 29 GB | build |\n";
    const LONG_WORD: &str = "| Pasta | O que era |\n|---|---|\n| `/tmp/fcmeasure/cl-target/debug` | build |\n";

    #[test]
    fn long_words_are_found_in_cells_only() {
        assert!(!table_has_long_word(NARROW));
        assert!(table_has_long_word(LONG_WORD));
        assert!(!table_has_long_word("goes through create_session/send_user | and the_daemon_already_has_its_own\n"));
        assert!(!table_has_long_word("a very long sentence without any pipes at all, extraordinarily"));
    }

    /// The default draws a narrow header letter by letter in a narrow column ("Tamanh" / "o"); ours keeps
    /// every row on one line, so the table is as tall as its three rows.
    #[gpui::test]
    fn a_narrow_header_is_never_broken(cx: &mut gpui::TestAppContext) {
        let before = table_height(NARROW, 120., false, cx);
        let after = table_height(NARROW, 120., true, cx);
        let wide = table_height(NARROW, 900., true, cx);
        eprintln!("narrow header: default {before}px, now {after}px, wide {wide}px");
        assert!((after - wide).abs() < 1., "rows wrapped: {after} vs {wide}");
        assert!(before > after, "the default should be the taller (broken) one: {before} vs {after}");
    }

    /// A word longer than the column floor keeps its line and the table scrolls sideways.
    #[gpui::test]
    fn the_longest_word_sets_the_column_floor(cx: &mut gpui::TestAppContext) {
        let before = table_height(LONG_WORD, 160., false, cx);
        let after = table_height(LONG_WORD, 160., true, cx);
        let wide = table_height(LONG_WORD, 900., true, cx);
        eprintln!("long word: default {before}px, now {after}px, wide {wide}px");
        assert!((after - wide).abs() < 1., "a word was broken: {after} vs {wide}");
    }

    /// No word is cut: with every cell one word or one short phrase, a row that wrapped would be taller than the
    /// same row alone, so the table is exactly its rows (header + body) tall, at any width, for the joined
    /// split table and the narrow header alike.
    #[gpui::test]
    fn no_word_of_the_tables_is_broken_at_any_width(cx: &mut gpui::TestAppContext) {
        let split = "| Pasta apagada | O que era | Tamanho |\n|---|---|---|\n| `/tmp/fcmeasure/target` | build | 29 GB |\n";
        for md in [NARROW, LONG_WORD, split] {
            let reference = table_height(md, 2000., true, cx);
            for width in [100., 160., 240., 400., 700.] {
                let h = table_height(md, width, true, cx);
                assert!((h - reference).abs() < 1., "a word wrapped at {width}px: {h} vs {reference} in {md:?}");
            }
        }
    }

    /// The reported answer, stored as two `Item::Agent`s around a turn end, is one table once joined.
    #[gpui::test]
    fn a_table_split_between_two_items_renders_as_one(cx: &mut gpui::TestAppContext) {
        let items: moe_core::Items = vec![
            Item::Agent { text: "Apaguei.\n\n| Pasta apagada | O que era | Tamanho |\n|---|---|---|\n|".into(), images: vec![] },
            Item::TurnEnd { secs: 58, stop: "end_turn".into() },
            Item::Agent { text: " `/tmp/fcmeasure/target` | build | 29 GB |\n".into(), images: vec![] },
        ]
        .into();
        assert_eq!(crate::view::transcript_rows(&items), vec![(0, 3)]);
        let Item::Agent { text: joined, .. } = super::super::chat::joined_agent(&items, 0, 3) else { unreachable!() };
        let one = table_height(&joined, 700., true, cx);
        let header_only = table_height("| Pasta apagada | O que era | Tamanho |\n|---|---|---|\n", 700., true, cx);
        eprintln!("split table: joined {one}px, header alone {header_only}px");
        // Joined, the body row is part of the table; cut, it was loose text under a header alone.
        assert!(one > header_only + 10., "the body row is part of the table: {one} vs {header_only}");
    }

    /// Running text wraps inside its container, styled or not (card #592): a paragraph, a quote, a message between
    /// sessions with pipes and a long word, and a long word without a table all grow in height as the column
    /// narrows, and are never wider than it.
    #[gpui::test]
    fn running_text_wraps_in_the_available_width(cx: &mut gpui::TestAppContext) {
        let para = "The worker sends this message to the orchestrator and it goes through the window and requires a prompt; the daemon already has its own.";
        let quote = format!("> {para}\n");
        let between = "goes through the window's create_session/send_user and requires a prompt | the daemon already has its own in daemon/mc, so it is not repeated here\n";
        let longword = "see /Users/someone/projects/moe/crates/moe/src/view/markdown.rs for details and more words after it to wrap\n";
        for md in [para, quote.as_str(), between, longword] {
            let wide = table_height(md, 900., true, cx);
            let narrow = table_height(md, 200., true, cx);
            let before = table_height(md, 200., false, cx);
            eprintln!("{md:.30?}: wide {wide}px, narrow {narrow}px, before #574 {before}px");
            assert!(narrow > wide + 5., "did not wrap at 200px: {narrow} vs {wide} in {md:?}");
            assert!((narrow - before).abs() < 1., "styled differs from default: {narrow} vs {before} in {md:?}");
        }
    }
}
