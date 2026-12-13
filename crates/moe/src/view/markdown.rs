
use gpui::{Context, ElementId};
use gpui::component::text::TextView;

use crate::app::Moe;
use super::*;

/// Rewrites `#<id>` references to existing board cards as `[#<id>](moe-card://<id>)` links,
/// skipping fenced code blocks, inline code spans, existing markdown links, and URL fragments.
fn linkify_card_refs(md: &str, cards: &std::collections::HashMap<i64, moe_db::Card>) -> String {
    if cards.is_empty() || !md.contains('#') {
        return md.to_string();
    }
    let mut out = String::with_capacity(md.len() + 32);
    let mut in_fence: Option<char> = None;

    for (line_idx, line) in md.split_inclusive('\n').enumerate() {
        let _ = line_idx;
        let trimmed = line.trim_start();
        if let Some(fc) = in_fence {
            out.push_str(line);
            if trimmed.starts_with(fc) && trimmed.chars().take_while(|&c| c == fc).count() >= 3 {
                in_fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            in_fence = Some('`');
            out.push_str(line);
            continue;
        }
        if trimmed.starts_with("~~~") {
            in_fence = Some('~');
            out.push_str(line);
            continue;
        }

        let bytes = line.as_bytes();
        let mut i = 0;
        let mut code_ticks: usize = 0;
        let mut in_link_text = false;
        let mut in_link_dest = false;

        while i < bytes.len() {
            let b = bytes[i];
            // Inline code span toggle
            if b == b'`' && !in_link_dest {
                let start = i;
                while i < bytes.len() && bytes[i] == b'`' {
                    i += 1;
                }
                let count = i - start;
                if code_ticks == 0 {
                    code_ticks = count;
                } else if code_ticks == count {
                    code_ticks = 0;
                }
                out.push_str(&line[start..i]);
                continue;
            }
            if code_ticks > 0 {
                let ch = line[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
                continue;
            }
            if in_link_dest {
                let ch = line[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
                if ch == ')' {
                    in_link_dest = false;
                }
                continue;
            }
            if b == b'[' {
                // Only treat as markdown link if there's a closing `](` ahead on this line.
                if line[i..].contains("](") {
                    in_link_text = true;
                }
                out.push('[');
                i += 1;
                continue;
            }
            if b == b']' && in_link_text {
                in_link_text = false;
                out.push(']');
                i += 1;
                if i < bytes.len() && bytes[i] == b'(' {
                    in_link_dest = true;
                    out.push('(');
                    i += 1;
                }
                continue;
            }
            if b == b'#' && !in_link_text {
                let prev_ok = if i == 0 {
                    true
                } else {
                    let prev = line[..i].chars().next_back().unwrap();
                    !(prev.is_alphanumeric() || matches!(prev, '_' | '#' | '/' | '&' | '\\'))
                };
                if prev_ok {
                    let mut j = i + 1;
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        j += 1;
                    }
                    let digit_len = j - (i + 1);
                    let next_ok = j == bytes.len() || !line[j..].chars().next().unwrap().is_alphanumeric();
                    if (1..=6).contains(&digit_len)
                        && next_ok
                        && let Ok(id) = line[i + 1..j].parse::<i64>()
                        && cards.contains_key(&id)
                    {
                        out.push_str(&format!("[#{id}](moe-card://{id})"));
                        i = j;
                        continue;
                    }
                }
            }
            let ch = line[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

pub(super) fn leading_card_id(s: &dyn SessionRead) -> Option<i64> {
    if let Some(id) = s.card_id() {
        return Some(id);
    }
    let rest = s.display_title().trim_start().strip_prefix('#')?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() { None } else { digits.parse().ok() }
}

/// Longest unbreakable word (in chars) a wrapping table column is guaranteed to keep whole: gpui-base's scroll
/// layout never shrinks a column below 160 px, about this many characters.
const TABLE_WORD_MAX: usize = 16;

/// Whether some table cell of `md` holds a word longer than [`TABLE_WORD_MAX`] (a path, a hash, a command): then the
/// cells stay on one line, so no word is ever broken in the middle and the table scrolls sideways instead.
pub(super) fn table_has_long_word(md: &str) -> bool {
    // Only a text that holds a table (its `|---|---|` delimiter row) is looked at: a pipe in running text is not a cell (card #592).
    let delimiter = |l: &str| l.contains('|') && l.contains('-') && l.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'));
    if !md.lines().any(delimiter) {
        return false;
    }
    md.lines()
        .filter(|l| l.contains('|'))
        .flat_map(|l| l.split('|'))
        .flat_map(str::split_whitespace)
        .any(|w| w.trim_matches('`').chars().count() > TABLE_WORD_MAX)
}

/// How a table lays out (card #574): never narrower than its words, and sideways scroll when it does not fit,
/// instead of the default that clips and lets a narrow header break letter by letter.
pub(super) fn table_style(nowrap: bool) -> gpui::component::text::TextViewStyle {
    let mut table = gpui::StyleRefinement::default();
    table.overflow.x = Some(gpui::Overflow::Scroll);
    let mut cell = gpui::StyleRefinement::default();
    if nowrap {
        cell.text.white_space = Some(gpui::WhiteSpace::Nowrap);
    }
    gpui::component::text::TextViewStyle::default().table(table).table_cell(cell)
}

impl Moe {
    pub(super) fn md_view(&self, id: ElementId, text: &str, cx: &mut Context<Self>) -> TextView {
        let linked = linkify_card_refs(text, &self.door_cards_by_id());
        let entity = cx.entity();
        let entity_tip = entity.clone();
        let style = table_style(table_has_long_word(&linked));
        TextView::markdown(id, linked)
            .style(style)
            .selectable(true)
            .link_tooltip(move |url, window, cx| {
                if let Some(cid) = url.strip_prefix("moe-card://").and_then(|s| s.parse::<i64>().ok())
                    && let Some(pop) = entity_tip.read(cx).card_popover_for(cid)
                {
                    return cx.new(|_| pop).into();
                }
                gpui::component::tooltip::Tooltip::new(url.clone()).build(window, cx)
            })
            .on_link_click(move |url, _, _, cx| {
                if let Some(cid) = url.strip_prefix("moe-card://").and_then(|s| s.parse::<i64>().ok()) {
                    entity.update(cx, |m, cx| m.open_card_ref(cid, cx));
                } else {
                    cx.open_url(url);
                }
            })
    }
}

#[cfg(test)]
mod note_tests {

    #[test]
    fn linkify_card_refs_rewrites_known_cards_and_skips_code_and_links() {
        let mut cards = std::collections::HashMap::new();
        for id in [12, 16, 28] {
            cards.insert(
                id,
                moe_db::Card {
                    id,
                    project: "/tmp/moe".into(),
                    title: format!("Card {id}"),
                    spec: String::new(),
                    lane: "done".into(),
                    urgent: false,
                    session_key: None,
                    branch: None,
                    worktree: None,
                    lease_epoch: 0,
                    lease_until: None,
                    heartbeat_at: None,
                    attempts: 0,
                    heal_attempts: 0,
                    budget_tokens: None,
                    spent_tokens: 0,
                    agent_secs: 0,
                    external_id: None,
                    note: None,
                    created_at: 0,
                    updated_at: 0,
                },
            );
        }
        assert_eq!(
            super::linkify_card_refs("A regra do #28 continua (#16) e **#12**.", &cards),
            "A regra do [#28](moe-card://28) continua ([#16](moe-card://16)) e **[#12](moe-card://12)**."
        );
        assert_eq!(
            super::linkify_card_refs("Ignore `#28`, #999, foo#16, https://a.b/#12 and [#16](https://x).", &cards),
            "Ignore `#28`, #999, foo#16, https://a.b/#12 and [#16](https://x)."
        );
        assert_eq!(
            super::linkify_card_refs("```\n#28\n```\nFora #28", &cards),
            "```\n#28\n```\nFora [#28](moe-card://28)"
        );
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
            use gpui::{InteractiveElement as _, Styled as _};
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
