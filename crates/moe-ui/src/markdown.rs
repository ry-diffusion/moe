//! Markdown of the chat (card #657): card references as links, the table layout, and the `TextView` the screens draw answers with.
//! The card codes it links against are plain data the `Ui` keeps (the shell fills them from the board); a click or a hover on a card
//! link goes through [`ShellActions`].

use gpui::component::text::TextView;
use gpui::{AnyView, Context, ElementId};

use crate::shell::ShellActions;
use crate::ui::Ui;

/// Rewrites references to existing board cards (`cards`: each id's code) as links, `[MOE-7](moe-card://7)` and `[#7](moe-card://7)`,
/// skipping fenced code blocks, inline code spans, existing markdown links, and URL fragments.
pub fn linkify_card_refs(md: &str, cards: &std::collections::HashMap<i64, String, impl std::hash::BuildHasher>) -> String {
    if cards.is_empty() {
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
            if (b == b'#' || b.is_ascii_uppercase())
                && !in_link_text
                && let Some((end, card)) = moe_core::code::ref_at(line, i)
                && let Some(code) = cards.get(&card.id)
                && card.code.is_none_or(|_| *code == line[i..end])
            {
                out.push_str(&format!("[{}](moe-card://{})", &line[i..end], card.id));
                i = end;
                continue;
            }
            let ch = line[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Longest unbreakable word (in chars) a wrapping table column is guaranteed to keep whole: gpui-base's scroll
/// layout never shrinks a column below 160 px, about this many characters.
const TABLE_WORD_MAX: usize = 16;

/// Whether some table cell of `md` holds a word longer than [`TABLE_WORD_MAX`] (a path, a hash, a command): then the
/// cells stay on one line, so no word is ever broken in the middle and the table scrolls sideways instead.
pub fn table_has_long_word(md: &str) -> bool {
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
pub fn table_style(nowrap: bool) -> gpui::component::text::TextViewStyle {
    let mut table = gpui::StyleRefinement::default();
    table.overflow.x = Some(gpui::Overflow::Scroll);
    let mut cell = gpui::StyleRefinement::default();
    if nowrap {
        cell.text.white_space = Some(gpui::WhiteSpace::Nowrap);
    }
    gpui::component::text::TextViewStyle::default().table(table).table_cell(cell)
}

impl Ui {
    /// One markdown view: card references linked, tables laid out, links clickable (a card link opens the card, its hover shows its popover).
    pub fn md_view<V: ShellActions>(&self, id: ElementId, text: &str, cx: &mut Context<V>) -> TextView {
        let linked = linkify_card_refs(text, &self.card_codes);
        let entity = cx.entity();
        let entity_tip = entity.clone();
        let style = table_style(table_has_long_word(&linked));
        TextView::markdown(id, linked)
            .style(style)
            .selectable(true)
            .link_tooltip(move |url, window, cx| {
                if let Some(cid) = url.strip_prefix("moe-card://").and_then(|s| s.parse::<i64>().ok())
                    && let Some(pop) = entity_tip.read(cx).card_tooltip(cid)
                {
                    let view: AnyView = pop(cx);
                    return view;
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
mod tests {
    use super::*;

    #[test]
    fn linkify_card_refs_rewrites_known_cards_and_skips_code_and_links() {
        let cards: std::collections::HashMap<i64, String> = [12, 16, 28].into_iter().map(|id| (id, format!("ZED-{id}"))).collect();
        assert_eq!(
            linkify_card_refs("A regra do #28 continua (#16) e **#12**.", &cards),
            "A regra do [#28](moe-card://28) continua ([#16](moe-card://16)) e **[#12](moe-card://12)**."
        );
        assert_eq!(
            linkify_card_refs("Ignore `#28`, #999, foo#16, https://a.b/#12 and [#16](https://x).", &cards),
            "Ignore `#28`, #999, foo#16, https://a.b/#12 and [#16](https://x)."
        );
        assert_eq!(
            linkify_card_refs("ZED-28 e **ZED-12**, não ZED-999, LAN-28, `ZED-28`, https://a.b/ZED-12 nem [ZED-16](https://x).", &cards),
            "[ZED-28](moe-card://28) e **[ZED-12](moe-card://12)**, não ZED-999, LAN-28, `ZED-28`, https://a.b/ZED-12 nem [ZED-16](https://x).",
            "another project's code and a card that does not exist stay text"
        );
        assert_eq!(
            linkify_card_refs("```\n#28\n```\nFora #28", &cards),
            "```\n#28\n```\nFora [#28](moe-card://28)"
        );
    }
}
