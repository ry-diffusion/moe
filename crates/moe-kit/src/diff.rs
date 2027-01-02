//! The changes of a folder (`moe-ui`, `changes.rs`): the branch, a changed file, the lines of its diff and what is written about one of them.

use std::rc::Rc;

use rune::{Color, El, Span, col, el, icon, rich, row, text};
use rune_kit::Kit;
use rune_kit::syntax::{Highlight, Highlighter, SyntaxTheme, lang_for_path};

use crate::button::pressable;
use crate::icons;
use crate::talk::ink_icon;
use crate::values::{
    ACT_LINE, FOLDER_GIVES, GLYPH_MD, HIT_MIN, IC_SM, IC_XS, LEAD_SM, LINE, LINE_NO_W, LIST_W,
    RAD_BASE, RAD_LG, RAD_MD, RAD_SM, ROW_LIST, ROW_MAIN, SMALL_H, SP_1, SP_2, SP_3, SP_4, SP_5,
    TINT, roles,
};

/// The branch, how many commits it is ahead and behind.
pub fn branch(k: &Kit, name: String, ahead: u64, behind: u64) -> El {
    let count = |sign: &str, n: u64, ink| {
        (n > 0).then(|| text(format!("{sign}{n}")).font(k.ty.small).color(ink))
    };
    row()
        .min_w(0.0)
        .shrink()
        .h(SMALL_H)
        .px(SP_3)
        .gap(SP_1)
        .items_center()
        .radius(SMALL_H / 2.0)
        .fill(roles(k).container_high)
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

/// One thing of a list: `mark` before its name and `end` after it. Add `on_press` to what this returns.
pub fn file(k: &Kit, key: &str, name: String, on: bool, mark: Option<El>, end: El) -> El {
    let words = text(name.clone()).font(k.ty.ui).color(ink_of(k, on));
    let words = words.truncate().grow(1.0).min_w(0.0).shrink();
    line_in(k, key, name, on, mark, words, end)
}

/// A changed file: its name, and the folder it is in after it, which gives way first.
pub fn changed(k: &Kit, key: &str, path: String, on: bool, check: Option<El>, end: El) -> El {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
    let name = text(name.to_string()).font(k.ty.ui).color(ink_of(k, on));
    let folder = text(folder.to_string()).font(k.ty.small);
    let folder = folder.color(k.c.text_faint).truncate();
    let words = row()
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .gap(SP_2)
        .items_center()
        .child(name.truncate().min_w(0.0))
        .child(folder.shrink_by(FOLDER_GIVES).min_w(0.0));
    line_in(k, key, path, on, check, words, end)
}

fn ink_of(k: &Kit, on: bool) -> Color {
    if on {
        roles(k).on_secondary_container
    } else {
        k.c.text_base
    }
}

fn line_in(k: &Kit, key: &str, said: String, on: bool, mark: Option<El>, words: El, end: El) -> El {
    let look = row()
        .w_full()
        .min_h(ROW_MAIN)
        .px(SP_3)
        .gap(SP_2)
        .items_center()
        .radius(RAD_BASE)
        .role("button")
        .label(said.clone())
        .expanded(on)
        .focusable(true)
        .press_on_return()
        .children(mark)
        .child(words)
        .child(end)
        .help(said);
    let look = if on {
        look.fill(roles(k).secondary_container)
    } else {
        look.hover_fill(k.c.hover)
    };
    pressable(key, look)
}

/// The list of what changed at the left, and the lines of the open one in a sheet of their own, which starts `under` the bar.
pub fn list_and_detail(k: &Kit, list: El, detail: El, under: f32) -> El {
    let detail = col()
        .key("detail")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .radius(RAD_LG)
        .clip_rounded(RAD_LG)
        .fill(roles(k).container_low)
        .child(detail);
    let detail = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .pt(under)
        .pb(SP_2)
        .child(detail);
    row()
        .w_full()
        .h_full()
        .min_h(0.0)
        .pr(SP_2)
        .child(list.w(LIST_W))
        .child(detail)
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

/// Lines of a file with the colours of its language (MOE-1468). A file of no known language has its words in one colour.
pub struct Inked {
    theme: SyntaxTheme,
    marks: Rc<[Highlight]>,
    /// Where each line begins, and where the last one ends.
    starts: Vec<usize>,
}

impl Inked {
    pub fn new<'a>(k: &Kit, path: &str, lines: impl Iterator<Item = &'a str>) -> Self {
        let (mut code, mut starts) = (String::new(), vec![0]);
        for l in lines {
            code.push_str(l);
            code.push('\n');
            starts.push(code.len());
        }
        Self {
            theme: SyntaxTheme::from_kit(k),
            marks: Highlighter::builtin().highlight(lang_for_path(path), &code),
            starts,
        }
    }

    /// The colours of line `n` when it is drawn after a sign of `lead` bytes, which is in `ink`.
    pub fn spans(&self, n: usize, lead: usize, ink: Color) -> Vec<Span> {
        let (from, to) = (self.starts[n], self.starts[n + 1] - 1);
        let mut spans = vec![Span::new(0, lead).color(ink)];
        for (at, paint) in self.marks.iter() {
            if at.start < to && at.end > from {
                let (start, end) = (at.start.max(from) - from, at.end.min(to) - from);
                spans.push(Span::new(lead + start, lead + end).color(self.theme.paint(*paint)));
            }
        }
        spans
    }
}

/// One line of a diff. `inked` has the colours of its code and which of its lines this is; `side` is what can be done to it, which is
/// there while the pointer or the keyboard is on the line.
pub fn line(
    k: &Kit,
    key: String,
    is: Sort,
    said: &str,
    inked: Option<(&Inked, usize)>,
    side: Option<El>,
) -> El {
    numbered(k, key, is, said, inked, side, None)
}

/// [`line`] with the number it has in its file before it, where that is shown.
pub fn numbered(
    k: &Kit,
    key: String,
    is: Sort,
    said: &str,
    inked: Option<(&Inked, usize)>,
    side: Option<El>,
    no: Option<u32>,
) -> El {
    let (ink, fill) = match is {
        Sort::Added => (k.c.success.fg, Some(k.c.success.fg.alpha(ACT_LINE))),
        Sort::Removed => (k.c.danger.fg, Some(k.c.danger.fg.alpha(ACT_LINE))),
        Sort::Place => (k.c.text_faint, None),
        Sort::Other => (k.c.text_muted, None),
    };
    let spans = inked.map(|(all, n)| all.spans(n, 1, ink));
    let ink = if spans.is_some() { k.c.text_base } else { ink };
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
        .children(no.map(|n| {
            let said = if n == 0 { String::new() } else { n.to_string() };
            text(said)
                .font(crate::talk::mono_small(k))
                .color(k.c.text_faint)
                .w(LINE_NO_W)
                .py((GLYPH_MD - LEAD_SM) / 2.0)
                .a11y_hidden()
        }))
        .child(
            rich(words.to_string(), spans.unwrap_or_default())
                .font(crate::talk::mono_small(k))
                .color(ink)
                .wrap()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .py((GLYPH_MD - LEAD_SM) / 2.0)
                .selectable(true)
                .selection_color(k.selection()),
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
        .radius(RAD_LG)
        .fill(roles(k).container_high)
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
        .px(SP_3)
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

/// A part of a pane: its name, as [`part`] draws it, and what it has in a card. The card tells one part from the other, not a line.
pub fn group(k: &Kit, title: El, inside: impl IntoIterator<Item = El>) -> El {
    let card = col()
        .w_full()
        .padding(SP_2)
        .gap(SP_1 / 2.0)
        .radius(RAD_LG)
        .fill(roles(k).container_high)
        .children(inside);
    col().w_full().gap(SP_1).child(title).child(card)
}

/// A fact: an icon and its words.
pub fn fact(k: &Kit, i: &'static rune::Icon, said: String) -> El {
    row()
        .w_full()
        .min_h(ROW_LIST)
        .px(SP_3)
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
        .px(SP_3)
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

#[cfg(test)]
mod tests {
    use rune_kit::syntax::Syntax;

    use super::*;

    /// MOE-1468: each line has the colours of its language after its sign, and a comment of two lines is one in both.
    #[test]
    fn the_lines_of_a_diff_have_the_colours_of_their_language() {
        let k = crate::kit(true, crate::motion::Moves::default());
        let (sign, theme) = (k.c.success.fg, SyntaxTheme::from_kit(&k));
        let lines = ["/* são", "dois */ let x = \"oi\";", ""];
        let has = |path: &str, n: usize| -> Vec<(String, Color)> {
            let inked = Inked::new(&k, path, lines.into_iter());
            let drawn = format!("+{}", lines[n]);
            let part = |s: &Span| {
                let said = drawn[s.start as usize..s.end as usize].trim();
                (said.to_string(), s.color.unwrap())
            };
            inked.spans(n, 1, sign).iter().map(part).collect()
        };
        assert_eq!(has("a.rs", 0)[0], ("+".to_string(), sign));
        let comment = theme.color(Syntax::Comment);
        assert!(has("a.rs", 0).contains(&("/* são".to_string(), comment)));
        let second = has("a.rs", 1);
        assert!(
            second.contains(&("dois */".to_string(), comment)),
            "{second:?}"
        );
        assert!(
            second.contains(&("let".to_string(), theme.color(Syntax::Keyword))),
            "{second:?}"
        );
        assert_eq!(has("a.rs", 2).len(), 1);
        assert_eq!(has("a.txt", 1).len(), 1, "a file of no known language");
    }
}
