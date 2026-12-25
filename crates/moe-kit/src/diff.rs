//! The changes of a folder (`moe-ui`, `changes.rs`): the branch, a changed file, the lines of its diff and what is written about one of them.

use rune::{Color, El, col, el, icon, row, text};
use rune_kit::Kit;

use crate::button::pressable;
use crate::icons;
use crate::talk::ink_icon;
use crate::values::{
    ACT_LINE, GLYPH_MD, HIT_MIN, IC_SM, IC_XS, LEAD_SM, LINE, RAD_MD, RAD_SM, ROW_LIST, SP_1, SP_2,
    SP_3, SP_4, SP_5, TINT,
};

/// The branch, how many commits it is ahead and behind.
pub fn branch(k: &Kit, name: String, ahead: u64, behind: u64) -> El {
    let count = |sign: &str, n: u64, ink| {
        (n > 0).then(|| text(format!("{sign}{n}")).font(k.ty.small).color(ink))
    };
    row()
        .min_w(0.0)
        .shrink()
        .px(SP_2)
        .py(SP_1)
        .gap(SP_1)
        .items_center()
        .radius(RAD_SM)
        .fill(k.c.layer_03)
        .child(ink_icon(&icons::GIT_BRANCH, k.c.text_faint))
        .child(
            text(name.clone())
                .font(k.ty.small)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        )
        .children(count("↑", ahead, k.c.success.fg))
        .children(count("↓", behind, k.c.warning.fg))
        .help(name)
}

/// The box that says whether a file goes in the next commit. Add `on_press` to what this returns.
pub fn check(k: &Kit, key: &str, name: String, on: bool) -> El {
    let mark = on.then(|| {
        icon(&icons::CHECK, IC_XS)
            .color(k.c.text_contrast)
            .a11y_hidden()
    });
    let square = row()
        .size(SP_4, SP_4)
        .center()
        .radius(RAD_SM / 2.0)
        .children(mark);
    let square = if on {
        square.fill(k.c.bg_accent)
    } else {
        square.border(LINE, k.c.border_strong)
    };
    let look = row()
        .size(GLYPH_MD, GLYPH_MD)
        .center()
        .radius(RAD_SM)
        .role("checkbox")
        .label(name)
        .checked(on)
        .focusable(true)
        .press_on_return()
        .child(square);
    pressable(key, look)
}

/// `+12 −3`.
pub fn counts(k: &Kit, added: u64, removed: u64) -> El {
    let one = |said: String, ink| text(said).font(k.ty.small).color(ink);
    row()
        .gap(SP_1)
        .items_center()
        .child(one(format!("+{added}"), k.c.success.fg))
        .child(one(format!("−{removed}"), k.c.danger.fg))
}

/// A changed file: `check` before its path and `end` after it. Add `on_press` to what this returns.
pub fn file(k: &Kit, key: &str, path: String, on: bool, check: Option<El>, end: El) -> El {
    let look = row()
        .w_full()
        .min_h(ROW_LIST)
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_SM)
        .role("button")
        .label(path.clone())
        .expanded(on)
        .focusable(true)
        .press_on_return()
        .children(check)
        .child(
            text(path.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .shrink(),
        )
        .child(end)
        .help(path);
    let look = if on {
        look.fill(k.c.layer_03)
    } else {
        look.hover_fill(k.c.hover)
    };
    pressable(key, look)
}

/// A word at the end of a file's row: git does not follow it yet.
pub fn untracked(k: &Kit, help: String) -> El {
    text("U")
        .font(k.ty.small)
        .color(k.c.warning.fg)
        .label(help.clone())
        .help(help)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Added,
    Removed,
    /// Where the lines that follow are in the file.
    Place,
    Other,
}

/// One line of a diff. `side` is what can be done to it, which is there while the pointer or the keyboard is on the line.
pub fn line(k: &Kit, key: String, is: Sort, said: &str, side: Option<El>) -> El {
    let (ink, fill) = match is {
        Sort::Added => (k.c.success.fg, Some(k.c.success.fg.alpha(ACT_LINE))),
        Sort::Removed => (k.c.danger.fg, Some(k.c.danger.fg.alpha(ACT_LINE))),
        Sort::Place => (k.c.text_faint, None),
        Sort::Other => (k.c.text_muted, None),
    };
    // An empty line is as high as the others.
    let words = if said.is_empty() { " " } else { said };
    // As high as the button, so a line that has one is not higher than the others.
    let side = side.map(|b| b.size(GLYPH_MD, GLYPH_MD));
    let slot = row().size(GLYPH_MD, GLYPH_MD).children(side);
    row()
        .key(key)
        .w_full()
        .px(SP_2)
        .gap(SP_1)
        .items_start()
        .fill(fill.unwrap_or(Color::TRANSPARENT))
        .hover_group()
        .child(slot)
        .child(
            text(words.to_string())
                .font(crate::talk::mono_small(k))
                .color(ink)
                .wrap()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .py((GLYPH_MD - LEAD_SM) / 2.0)
                .selectable(true),
        )
}

/// What is under a line: the comment, or the box where it is written.
pub fn under(inside: El) -> El {
    row()
        .w_full()
        .pl(SP_5 + SP_2)
        .pr(SP_2)
        .py(SP_1)
        .child(inside.grow(1.0).min_w(0.0))
}

/// A comment that was written and not sent.
pub fn comment(k: &Kit, said: String, edit: impl FnOnce(El) -> El, remove: El) -> El {
    let words = text(said)
        .font(k.ty.small)
        .color(k.c.text_base)
        .wrap()
        .min_w(0.0)
        .shrink();
    let words = row()
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .min_h(HIT_MIN)
        .items_center()
        .child(words);
    row()
        .w_full()
        .px(SP_2)
        .py(SP_1)
        .gap(SP_2)
        .items_center()
        .radius(RAD_MD)
        .fill(k.c.info.bg)
        .child(edit(words))
        .child(remove)
}

/// Something in a box of its own in a pane.
pub fn boxed(k: &Kit, inside: Vec<El>) -> El {
    col()
        .w_full()
        .padding(SP_3)
        .gap(SP_2)
        .radius(RAD_MD)
        .border(LINE, k.c.border_base)
        .fill(k.c.layer_01)
        .children(inside)
}

/// Words between things of a pane: a hint, or with `bad` what is missing.
pub fn hint(k: &Kit, said: String, bad: bool) -> El {
    let ink = if bad { k.c.danger.fg } else { k.c.text_muted };
    let look = text(said).font(k.ty.small).color(ink).wrap().w_full();
    if bad {
        row()
            .w_full()
            .px(SP_2)
            .py(SP_1)
            .radius(RAD_SM)
            .role("alert")
            .fill(k.c.danger.fg.alpha(TINT))
            .child(look)
    } else {
        look
    }
}

/// The body of a pane, which scrolls: what is in it from the top.
pub fn body(key: String, inside: Vec<El>) -> El {
    col()
        .key(key)
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(SP_2)
        .py(SP_2)
        .gap(SP_2)
        .scroll(rune::ScrollSpec::default())
        .children(inside)
}

/// Things in a line that goes on below when there is no room: buttons, the branch, marks.
pub fn line_of(inside: Vec<El>) -> El {
    row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .flex_wrap()
        .children(inside)
}

/// Pushes what comes after it to the end of the line.
pub fn gap() -> El {
    el().grow(1.0)
}

/// The name of a part of a pane, with what is at its end.
pub fn part(k: &Kit, said: String, ends: Vec<El>) -> El {
    row()
        .w_full()
        .min_h(ROW_LIST)
        .px(SP_1)
        .gap(SP_2)
        .items_center()
        .child(
            text(said)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .shrink(),
        )
        .children(ends)
}

/// A line between two parts.
pub fn rule(k: &Kit) -> El {
    el().w_full().h(LINE).fill(k.c.border_muted)
}

/// A fact: an icon and its words.
pub fn fact(k: &Kit, i: &'static rune::Icon, said: String) -> El {
    row()
        .w_full()
        .min_h(ROW_LIST)
        .px(SP_1)
        .gap(SP_2)
        .items_center()
        .child(icon(i, IC_SM).color(k.c.icon_muted).a11y_hidden())
        .child(
            text(said.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .help(said)
}

/// A few fixed-width words at the end of a row, cut when there is no room.
pub fn hint_end(k: &Kit, said: String) -> El {
    row()
        .min_w(0.0)
        .shrink()
        .trace_name(crate::check::CUT)
        .child(
            text(said)
                .font(crate::talk::mono_small(k))
                .color(k.c.text_faint)
                .truncate(),
        )
}

/// Something with a name and what is at its end, that only says so.
pub fn said(k: &Kit, name: String, end: El) -> El {
    row()
        .w_full()
        .min_h(LEAD_SM)
        .px(SP_1)
        .gap(SP_2)
        .items_center()
        .child(
            text(name.clone())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .shrink(),
        )
        .child(end)
        .help(name)
}
