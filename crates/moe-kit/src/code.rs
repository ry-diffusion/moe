//! A file of a project as an editor shows it (MOE-1505): its numbers, its colours, and what happened to its lines beside them.

use rune::{Color, El, ScrollSpec, Span, TextEdit, Tx, col, el, row, text};
use rune_kit::diff::{DiffLabel, DiffState, DiffView};
use rune_kit::syntax::lang_for_path;
use rune_kit::{CodeEditor, FoldMap, FoldRange, GutterLineFill, Kit};

use crate::button::pressable;
use crate::motion::moves;
use crate::values::{
    ACT_LINE, CODE_WAY_W, DOT, FOUND_LINE, GUEST_INK, LINE, RAD_SM, SMALL_H, SP_1, SP_2, SP_3,
    SP_4, guest, roles,
};

/// What happened to a file, or to some lines of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    New,
    Changed,
    Gone,
}

impl Mark {
    pub fn ink(self, k: &Kit) -> Color {
        match self {
            Mark::New => k.c.success.fg,
            Mark::Changed => k.c.warning.fg,
            Mark::Gone => k.c.danger.fg,
        }
    }
}

/// Somebody at work in the code. Their colour comes from `n`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Somebody {
    pub key: String,
    pub n: u8,
    pub name: String,
}

/// Where in a file somebody is: the lines, from 1, the last one included, and whether they wrote them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct There {
    pub who: Somebody,
    pub lines: (usize, usize),
    pub wrote: bool,
    /// It is in another copy of this file, where these lines may be a few away.
    pub away: bool,
}

#[allow(
    clippy::cast_precision_loss,
    reason = "a file has a million letters at most"
)]
fn high(k: &Kit, lines: usize) -> f32 {
    k.ty.mono.line_px() * lines as f32
}

/// The lines somebody is at are on their colour, with the name at the end of the first. It glides to the next ones.
fn there(k: &Kit, t: &There) -> El {
    let ((from, to), colour) = (t.lines, guest(t.who.n));
    let name = text(t.who.name.clone()).font(k.ty.small);
    let name = row()
        .px(SP_2)
        .radius(RAD_SM)
        .fill(colour.alpha(if t.away { 0.6 } else { 1.0 }))
        .child(name.color(Color::srgb(GUEST_INK)).nowrap());
    // The letters under it are not read through it.
    let name = row()
        .pin(None, Some(0.0), Some(SP_2), None)
        .radius(RAD_SM)
        .fill(k.c.bg_base)
        .child(name);
    let bar = el().pin(Some(0.0), Some(0.0), None, Some(0.0));
    el().key(format!("code-there-{}", t.who.key))
        .pin(
            Some(0.0),
            Some(SP_2 + high(k, from.saturating_sub(1))),
            Some(0.0),
            None,
        )
        .h(high(k, to.saturating_sub(from) + 1))
        .fill(colour.alpha(match (t.away, t.wrote) {
            (true, _) => 0.05,
            (_, true) => 0.2,
            _ => 0.1,
        }))
        .motion(moves(k).slow())
        .child(bar.w(ACT_LINE).fill(colour))
        .child(name)
        .inert()
        .a11y_hidden()
}

/// A dot for each who is in a file.
pub fn dots(all: impl Iterator<Item = u8>) -> El {
    let dot = |n| el().size(DOT, DOT).radius(DOT / 2.0).fill(guest(n));
    row().gap(SP_1).a11y_hidden().children(all.map(dot))
}

/// Who is at work and where. `on`: the page goes where they go. Add `on_press` to what this returns.
pub fn person(k: &Kit, who: &Somebody, place: String, on: bool) -> El {
    let dot = el().size(DOT, DOT).radius(DOT / 2.0).fill(guest(who.n));
    let word = |said: String, ink| text(said).font(k.ty.small).color(ink).nowrap();
    let look = row()
        .h(SMALL_H)
        .px(SP_2)
        .gap(SP_1)
        .items_center()
        .radius(SMALL_H / 2.0)
        .role("button")
        .label(who.name.clone())
        .a11y_selected(on)
        .focusable(true)
        .press_on_return()
        .child(dot)
        .child(word(who.name.clone(), k.c.text_base))
        .child(word(place, k.c.text_faint));
    let look = if on {
        look.fill(roles(k).secondary_container)
    } else {
        look.hover_fill(k.c.hover)
    };
    pressable(&format!("code-who-{}", who.key), look)
}

/// All of them, in one line that scrolls to the side.
pub fn people(label: String, all: Vec<El>) -> El {
    row()
        .key("code-people")
        .role("group")
        .label(label)
        .min_w(0.0)
        .shrink()
        .scroll_x()
        .child(row().gap(SP_1).items_center().children(all))
}

/// The text of a file, to read and to write in: `typed` hears of each change. `marks` are lines of it, from 1, the last one included. It scrolls by `scroll`, and the
/// line of the caret has the key `at`. `folds`: its blocks, which `turn` closes and opens. `found`: where the words that are looked for
/// start and end, and whether the person is at this one.
pub fn file<S: 'static>(
    k: &Kit,
    (key, scroll, at): (&str, &str, &str),
    (name, path): (String, &str),
    (edit, folds, found): (
        &TextEdit,
        &[FoldRange],
        impl Iterator<Item = (usize, usize, bool)>,
    ),
    marks: impl Iterator<Item = (usize, usize, Mark)>,
    who: &[There],
    (to, turn, typed): (
        impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static,
        impl Fn(&mut S, usize) + 'static,
        impl Fn(&mut S, &mut Tx) + 'static,
    ),
) -> El {
    let marks = marks.map(|(from, last, mark)| {
        GutterLineFill::new(from.saturating_sub(1), last.saturating_sub(1))
            .left_bar(ACT_LINE, mark.ink(k))
    });
    // The numbers are on the page: a ground of their own would end where the text ends.
    let mut k = k.clone();
    (k.c.layer_01, k.c.border_muted) = (k.c.bg_base, k.c.bg_base);
    let k = &k;
    // The keyboard is in the search meanwhile, and a selection is not drawn then.
    let ink = k.c.warning.fg;
    let found =
        found.map(|(a, b, on)| Span::new(a, b).bg(ink.alpha(FOUND_LINE[usize::from(!on)]), LINE));
    let found: Vec<Span> = found.collect();
    let code = CodeEditor::new(edit)
        .key(key)
        .label(name)
        .language_opt(lang_for_path(path).map(String::from))
        .on_change(typed)
        .plain()
        .rows(1)
        .pad_y(SP_2)
        .gutter_line_fills(marks)
        .spans(found)
        .folds(folds)
        .on_fold_toggle(move |s: &mut S, line, _| turn(s, line))
        .on_edit(to)
        .build(k);
    // Lines in a closed block take no room: what is over the text goes by the ones in sight.
    let folds = FoldMap::new(edit.text.matches('\n').count() + 1, folds);
    let line = edit.text[..edit.focus].matches('\n').count();
    let line = folds.source_to_visible_line(line);
    // One that is past the end was there before the file got shorter.
    let last = edit.text.matches('\n').count() + 1;
    let who = who.iter().filter(|t| t.lines.0 <= last).cloned();
    let seen = |line: usize| folds.source_to_visible_line(line.saturating_sub(1)) + 1;
    let who = who.map(|t| There {
        lines: (seen(t.lines.0), seen(t.lines.1.clamp(t.lines.0, last))),
        ..t
    });
    let place = el()
        .key(at.to_string())
        .pin(Some(0.0), Some(SP_2 + high(k, line)), None, None)
        .size(LINE, high(k, 1))
        .a11y_hidden();
    // A text has its own height, and what is left under it is the page.
    let inside = col().w_full().child(code).child(place);
    let inside = inside.children(who.map(|t| there(k, &t)));
    col()
        .key(scroll.to_string())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(inside)
}

/// What changed of a file: beside what it was, or in one column, as the state says. What is the same is folded.
pub fn compare<S: 'static>(
    k: &Kit,
    s: &S,
    words: impl Fn(DiffLabel<'_>) -> Option<String> + 'static,
    of: impl Fn(&S) -> &DiffState + 'static,
    to: impl Fn(&mut S) -> &mut DiffState + 'static,
) -> El {
    // The page says the name of the file already.
    let view = DiffView::new(of, to)
        .key("code-diff")
        .labels(words)
        .sticky_headers(false)
        .header_height(LINE)
        .file_header(|_, _, _| el())
        .scroll_bar(true)
        .build(s, k);
    col().w_full().grow(1.0).min_h(0.0).child(view)
}

/// A line of the files, this many folders in.
pub fn inside(line: El, folders: u8) -> El {
    line.pl(SP_3 + SP_4 * f32::from(folders))
}

/// What is beside the file, with a line between them.
pub fn beside(k: &Kit, all: El) -> El {
    all.border_sides([0.0, 0.0, 0.0, LINE], k.c.border_muted)
}

/// The search in the file, in a line of its own over the text: what is searched is not under it.
pub fn find_line(k: &Kit, field: El, count: String, ends: Vec<El>) -> El {
    let count = text(count).font(k.ty.small).color(k.c.text_faint).nowrap();
    row()
        .key("code-find-bar")
        .role("search")
        .w_full()
        .px(SP_3)
        .py(SP_1)
        .gap(SP_1)
        .items_center()
        .fill(k.c.layer_01)
        .child(field.grow(1.0).min_w(0.0).shrink())
        .child(count)
        .children(ends)
}

/// The line under the page: what is true of all of it.
pub fn foot(label: String, all: Vec<El>) -> El {
    row()
        .key("code-foot")
        .role("status")
        .label(label)
        .w_full()
        .px(SP_3)
        .py(SP_1)
        .gap(SP_3)
        .items_center()
        .children(all)
}

/// The way to the file, over its text. What is beside it goes away before the end of its name does.
pub fn way(k: &Kit, said: String) -> El {
    small(k, said).grow(1.0).shrink().min_w(CODE_WAY_W)
}

/// Some words of it.
pub fn small(k: &Kit, said: String) -> El {
    text(said).font(k.ty.small).color(k.c.text_faint).truncate()
}
