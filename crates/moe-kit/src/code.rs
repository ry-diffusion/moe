//! A file of a project as an editor shows it (MOE-1505): its numbers, its colours, and what happened to its lines beside them.

use rune::{Color, El, ScrollSpec, TextEdit, col, el, row, text};
use rune_kit::syntax::lang_for_path;
use rune_kit::{CodeEditor, GutterLineFill, Kit};

use crate::values::{ACT_LINE, LINE, SP_1, SP_2, SP_3, SP_4};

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

/// The text of a file, which is read and not written. `marks` are lines of it, from 1, the last one included. It scrolls by `scroll`, and the
/// line of the caret has the key `at`.
pub fn file<S: 'static>(
    k: &Kit,
    (key, scroll, at): (&str, &str, &str),
    (name, path): (String, &str),
    edit: &TextEdit,
    marks: impl Iterator<Item = (usize, usize, Mark)>,
    to: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static,
) -> El {
    let marks = marks.map(|(from, last, mark)| {
        GutterLineFill::new(from.saturating_sub(1), last.saturating_sub(1))
            .left_bar(ACT_LINE, mark.ink(k))
    });
    // The numbers are on the page: a ground of their own would end where the text ends.
    let mut k = k.clone();
    (k.c.layer_01, k.c.border_muted) = (k.c.bg_base, k.c.bg_base);
    let k = &k;
    let code = CodeEditor::new(edit)
        .key(key)
        .label(name)
        .language_opt(lang_for_path(path).map(String::from))
        .read_only(true)
        .plain()
        .rows(1)
        .pad_y(SP_2)
        .gutter_line_fills(marks)
        .on_edit(to)
        .build(k);
    let high = k.ty.mono.line_px();
    let line = edit.text[..edit.focus].matches('\n').count();
    #[allow(
        clippy::cast_precision_loss,
        reason = "a file has a million letters at most"
    )]
    let down = SP_2 + high * line as f32;
    let place = el()
        .key(at.to_string())
        .pin(Some(0.0), Some(down), None, None)
        .size(LINE, high)
        .a11y_hidden();
    // A text has its own height, and what is left under it is the page.
    let inside = col().w_full().child(code).child(place);
    col()
        .key(scroll.to_string())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(inside)
}

/// A line of the files, this many folders in.
pub fn inside(line: El, folders: u8) -> El {
    line.pl(SP_3 + SP_4 * f32::from(folders))
}

/// What is beside the file, with a line between them.
pub fn beside(k: &Kit, all: El) -> El {
    all.border_sides([0.0, 0.0, 0.0, LINE], k.c.border_muted)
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

/// Some words of it, or the way to the file over its text.
pub fn small(k: &Kit, said: String) -> El {
    text(said).font(k.ty.small).color(k.c.text_faint).truncate()
}
