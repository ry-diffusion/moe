//! What the search of commands and the help are made of: the keys of a shortcut, a list driven by a line of text, and a described row.

use rune::{El, Tx, col, row, text};
use rune_kit::{Keybind, Kit, PopupItem, PopupList};

use crate::values::{PALETTE_H, ROW_TWO, SP_1, SP_2, SP_4};
use crate::{Width, width};

/// Nothing when there is no shortcut.
/// A phone has no keys to press.
pub fn keycaps(k: &Kit, keys: &[String]) -> Option<El> {
    let shows = !keys.is_empty() && width(k) != Width::Compact;
    shows.then(|| Keybind::new(keys).build(k))
}

/// One line of the list.
pub enum Line {
    /// The name of what follows.
    Header(String),
    Command(Command),
}

pub struct Command {
    pub key: String,
    pub title: String,
    /// What it does, or why it cannot be done now.
    pub detail: String,
    pub keys: Vec<String>,
    /// It cannot be done now: dimmed, and skipped by the pointer and the keyboard.
    pub off: bool,
}

/// The commands, with the line `active` lit and kept in sight. The keyboard stays in the line above it, so the caller moves `active`. A row is keyed
/// `<key>-option-<command>`; both callbacks get the command's key.
pub fn command_list<S: 'static>(
    k: &Kit,
    key: &str,
    none: String,
    lines: Vec<Line>,
    active: Option<usize>,
    on_active: impl Fn(&mut S, &str) + 'static,
    on_choose: impl Fn(&mut S, &str, &mut Tx) + 'static,
) -> El {
    let keys: Vec<_> = lines
        .iter()
        .map(|l| match l {
            Line::Header(_) => String::new(),
            Line::Command(c) => c.key.clone(),
        })
        .collect();
    let items = lines.into_iter().enumerate().map(|(i, line)| {
        let c = match line {
            Line::Header(name) => return PopupItem::section_header(i.to_string(), name),
            Line::Command(c) => c,
        };
        // The whole row is dimmed, and why it is off still has to be read.
        let ink = if c.off { k.c.text_base } else { k.c.text_muted };
        let words = words(k, c.title.clone(), c.detail.clone(), ink, false);
        let item = PopupItem::new(c.key, c.title)
            .label_with(words.label(c.detail))
            .height(ROW_TWO)
            .disabled(c.off);
        match keycaps(k, &c.keys) {
            Some(caps) => item.trailing(caps),
            None => item,
        }
    });
    PopupList::new(key, "")
        .items(items)
        .active(active)
        .max_height(PALETTE_H)
        .empty_message(none)
        .on_active(move |s: &mut S, i| {
            if let Some(key) = keys.get(i) {
                on_active(s, key);
            }
        })
        .on_choose(on_choose)
        .build_list(k)
}

fn words(k: &Kit, title: String, detail: String, ink: rune::Color, whole: bool) -> El {
    let detail = text(detail).font(k.ty.small).color(ink);
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            text(title)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .w_full(),
        )
        .child(
            if whole {
                detail.wrap()
            } else {
                detail.truncate()
            }
            .w_full(),
        )
}

/// One thing the help explains.
pub fn described(k: &Kit, key: &str, title: String, detail: String, keys: &[String]) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .gap(SP_4)
        .items_center()
        .child(words(k, title, detail, k.c.text_muted, true))
        .children(keycaps(k, keys))
}

/// A name and what belongs to it.
pub fn section(k: &Kit, title: String, rows: impl IntoIterator<Item = El>) -> El {
    let name = text(title).font(k.ty.small_medium).color(k.c.text_faint);
    col()
        .w_full()
        .gap(SP_2)
        .child(name.pb(SP_1).w_full())
        .children(rows)
}
