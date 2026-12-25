//! The screen of a shell (`moe-ui`, `terminal.rs`): rows of cells of one size, drawn as one part. A row is built once and handed back while it is
//! the same, so a program that writes without end costs only the rows it changes.

use std::rc::Rc;

use rune::{Color, El, GridRow, Span, TextStyle, col, grid, row, text};
use rune_kit::Kit;
use unicode_width::UnicodeWidthChar;

use crate::values::{
    LINE, OFF_INK, SP_1, SP_2, SP_3, TERM_CURSOR, TERM_FAINT, TERM_FILL, TERM_INK, TERM_LEAST,
    TERM_LINE, TERM_MOST, TERM_PICKED, TERM_TAB_W, TERM_TEXT,
};

/// Neighbouring cells that look the same. A colour is `0xRRGGBB`; none is the terminal's own.
#[derive(Clone, Copy, Debug, Default)]
pub struct Run<'a> {
    pub text: &'a str,
    pub fg: Option<u32>,
    pub bg: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
}

/// How many characters the ruler has: the width of one is measured on many.
const RULER: u16 = 100;

fn letter() -> TextStyle {
    TextStyle::new(TERM_TEXT, 400.0).lh(TERM_LINE).mono()
}

/// One row. `picked` is what is selected of it, from a column to before another.
pub fn line<'a>(
    runs: impl IntoIterator<Item = Run<'a>>,
    picked: Option<(u16, u16)>,
) -> Rc<GridRow> {
    let (mut words, mut spans) = (String::new(), Vec::new());
    let (mut fills, mut alone) = (Vec::new(), Vec::new());
    let mut at = 0_u16;
    for run in runs {
        let (mut ink, mut under) = (run.fg.unwrap_or(TERM_INK), run.bg);
        if run.inverse {
            (ink, under) = (under.unwrap_or(TERM_FILL), Some(ink));
        }
        let ink = Color::srgb(ink);
        let (from, start) = (words.len(), at);
        let mut chars = run.text.chars().peekable();
        while let Some(c) = chars.next() {
            if c.is_ascii() {
                words.push(if c.is_ascii_control() { ' ' } else { c });
                at = at.saturating_add(1);
                continue;
            }
            // From another font, so it may have another width: it is put on its column by itself. A wide one comes with a blank after it.
            let wide = c.width().is_some_and(|w| w > 1) && chars.next_if_eq(&' ').is_some();
            let cells = if wide { 2 } else { 1 };
            alone.push((at, cells, c.to_string(), ink));
            words.extend((0..cells).map(|_| ' '));
            at = at.saturating_add(cells);
        }
        let mut span = Span::new(from, words.len()).color(ink);
        if run.bold {
            span = span.bold();
        }
        if run.italic {
            span = span.italic();
        }
        if run.underline {
            span = span.underline(ink);
        }
        spans.push(span);
        fills.extend(under.map(|c| (start, at, Color::srgb(c))));
    }
    let mut line = GridRow::new(words, spans, letter()).byte_order(true);
    for (from, to, ink) in fills {
        line = line.fill(from, to, ink);
    }
    if let Some((from, to)) = picked {
        line = line.fill(from, to, Color::srgb(TERM_PICKED));
    }
    for (at, cells, c, ink) in alone {
        line = line.cell(at, cells, c, letter(), ink);
    }
    Rc::new(line)
}

/// The width of one cell, from the rect of the [`ruler`].
pub fn cell(ruler: [f32; 4]) -> f32 {
    ruler[2] / f32::from(RULER)
}

/// Out of sight, to be measured: how wide a cell is depends on the font of the system. Add `on_layout` to what this returns.
pub fn ruler() -> El {
    text("0".repeat(usize::from(RULER)))
        .font(letter())
        .absolute(0.0, 0.0)
        .opacity(0.0)
        .a11y_hidden()
}

/// The columns and rows that a screen has room for in this rect.
pub fn room([_, _, w, h]: [f32; 4], cell: f32) -> (u16, u16) {
    let fit = |room: f32, one: f32, least: u16, most: u16| {
        // The room is a sum of measures, a hair less than whole.
        let n = ((room - SP_3 - SP_3) / one + 0.01).floor();
        n.clamp(f32::from(least), f32::from(most)) as u16
    };
    (
        fit(w, cell, TERM_LEAST.0, TERM_MOST.0),
        fit(h, TERM_LINE, TERM_LEAST.1, TERM_MOST.1),
    )
}

/// The cell under this point of a [`screen`], as column and row. The point may be past its edges.
pub fn cell_at((x, y): (f32, f32), cell: f32) -> (u16, u16) {
    let at = |n: f32, one: f32| (n / one).max(0.0) as u16;
    (at(x, cell), at(y, TERM_LINE))
}

/// The rows, and the cursor on a column and a row.
pub fn screen(cols: u16, cell: f32, rows: Vec<Rc<GridRow>>, cursor: Option<(u16, u16)>) -> El {
    let look = grid(cols, cell, TERM_LINE, rows).color(Color::srgb(TERM_INK));
    match cursor {
        Some((x, y)) => {
            // The programs draw for a dark screen, whatever the theme.
            let block = Color::srgb(TERM_INK).alpha(TERM_CURSOR);
            look.grid_caret(x, y).grid_caret_color(block).ime_cursor()
        }
        None => look,
    }
}

/// What is around the rows, which has the keyboard.
pub fn frame(k: &Kit, key: &str, name: String, inside: Vec<El>) -> El {
    col()
        .key(key.to_string())
        .role("group")
        .label(name)
        .w_full()
        .h_full()
        .min_h(0.0)
        .clip_rounded(0.0)
        .fill(Color::srgb(TERM_FILL))
        .focusable(true)
        .focus_ring(LINE, -LINE, k.c.border_focus)
        .child(padded(inside))
}

fn padded(inside: Vec<El>) -> El {
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(SP_3)
        .children(inside)
}

/// A line of ours under the ones of the shell.
pub fn remark(k: &Kit, said: String) -> El {
    text(said)
        .font(k.ty.small)
        .color(Color::srgb(TERM_FAINT))
        .wrap()
        .w_full()
        .pt(SP_2)
}

/// The tabs of the terminal, with what is done to them at the end.
pub fn strip(k: &Kit, tabs: El, ends: Vec<El>) -> El {
    row()
        .w_full()
        .px(SP_2)
        .py(SP_1)
        .gap(SP_1)
        .items_center()
        .fill(k.c.bg_deep)
        .child(tabs.grow(1.0).shrink().min_w(0.0))
        .children(ends)
}

/// One of them: a name of the shell's, crossed out once it ended.
pub fn tab(k: &Kit, key: &str, name: String, on: bool, ended: bool) -> El {
    let look = crate::panel::tab(k, key, None, name, on).max_w(TERM_TAB_W);
    if ended { look.opacity(OFF_INK) } else { look }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_from_another_font_keeps_the_columns_after_it() {
        let runs = [
            Run {
                text: "a漢 b",
                ..Run::default()
            },
            Run {
                text: "─c",
                bg: Some(0xFF),
                ..Run::default()
            },
        ];
        let line = line(runs, Some((0, 2)));
        assert_eq!(line.text(), "a  b c");
        assert_eq!((line.cell_count(), line.fill_count()), (2, 2));
    }

    #[test]
    fn a_screen_is_told_whole_cells_and_never_none() {
        let rect = [0.0, 0.0, 2.0 * SP_3 + 805.0, 2.0 * SP_3 + 30.0 * TERM_LINE];
        assert_eq!(room(rect, 8.0), (100, 30));
        assert_eq!(room([0.0; 4], 8.0), TERM_LEAST);
        assert_eq!(cell_at((17.0, -3.0), 8.0), (2, 0));
    }
}
