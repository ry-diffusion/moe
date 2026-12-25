//! "What do you want to create?" (`moe-ui`: `create.rs`): one column in the middle, the idea, the plan, and the steps left to the person.

use rune::{El, TextStyle, col, row, text};
use rune_kit::Kit;

use crate::values::*;

/// The screen: a column that scrolls, under the window's bar.
pub fn page(k: &Kit, title: String, parts: Vec<El>) -> El {
    let title = text(title)
        .font(TextStyle::new(TXT_HEAD, 600.0).lh(LEAD_TITLE))
        .color(k.c.text_base)
        .wrap()
        .w_full();
    let column = col()
        .w_full()
        .max_w(CREATE_W)
        .px(SP_5)
        .py(CREATE_PY)
        .gap(SP_4)
        .child(title)
        .children(parts);
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .child(column)
}

pub fn said(k: &Kit, words: String) -> El {
    text(words)
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .wrap()
        .w_full()
}

/// The box of the idea.
pub fn boxed(k: &Kit, area: El) -> El {
    col()
        .key("idea-box")
        .w_full()
        .padding(SP_3)
        .radius(RAD_LG)
        .fill(k.c.layer_01)
        .border(LINE, k.c.border_base)
        .child(area)
}

/// Buttons side by side, going to the next line when they do not fit.
pub fn line(parts: Vec<El>) -> El {
    row()
        .w_full()
        .gap(SP_2)
        .flex_wrap()
        .items_center()
        .children(parts)
}

/// One step of the plan.
pub fn numbered(k: &Kit, n: usize, words: String) -> El {
    let number = text(format!("{n}."))
        .font(k.ty.ui_medium)
        .color(k.c.text_accent)
        .nowrap();
    row()
        .w_full()
        .gap(SP_3)
        .items_start()
        .child(row().w(SP_5).child(number))
        .child(said(k, words).color(k.c.text_base).grow(1.0).shrink())
}

/// One thing left to the person: its name, with a mark, and what there is to do about it.
pub fn step(k: &Kit, key: String, title: String, done: bool, parts: Vec<El>) -> El {
    let edge = if done {
        k.c.success.fg
    } else {
        k.c.border_base
    };
    let mark = if done { "✓" } else { "•" };
    col()
        .key(key)
        .w_full()
        .padding(SP_3)
        .gap(SP_2)
        .radius(RAD_MD)
        .fill(k.c.layer_01)
        .border(LINE, edge)
        .child(said(k, format!("{mark} {title}")).color(k.c.text_base))
        .children(parts)
}
