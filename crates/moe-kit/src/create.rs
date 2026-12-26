//! "What do you want to create?" (`moe-ui`: `create.rs`): one column in the middle, the idea, the plan, and the steps left to the person.

use rune::{El, TextStyle, col, icon, row, text};
use rune_kit::Kit;

use crate::icons;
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

/// The box of the idea, with what is done with it at its foot.
pub fn boxed(k: &Kit, area: El, foot: Vec<El>) -> El {
    col()
        .key("idea-box")
        .w_full()
        .padding(SP_3)
        .gap(SP_2)
        .radius(ROW_MAIN / 2.0)
        .fill(roles(k).container_high)
        .child(area)
        .child(line(foot).justify_between())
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

/// The place of a step in its order.
fn mark(k: &Kit, n: usize) -> El {
    let r = roles(k);
    let number = text(n.to_string()).font(k.ty.ui_medium);
    row()
        .size(GLYPH_LG, GLYPH_LG)
        .radius(GLYPH_LG / 2.0)
        .items_center()
        .justify_center()
        .fill(r.secondary_container)
        .child(number.color(r.on_secondary_container).nowrap())
}

/// One step of the plan.
pub fn numbered(k: &Kit, n: usize, words: String) -> El {
    row()
        .w_full()
        .gap(SP_3)
        .items_center()
        .child(mark(k, n))
        .child(said(k, words).color(k.c.text_base).grow(1.0).shrink())
}

/// One thing left to the person: its number, or a mark once it is done, its name, and what there is to do about it.
pub fn step(k: &Kit, key: String, (n, title): (usize, String), done: bool, parts: Vec<El>) -> El {
    let lead = if done {
        row()
            .size(GLYPH_LG, GLYPH_LG)
            .items_center()
            .justify_center()
            .child(icon(&icons::CHECK_CIRCLE, GLYPH_MD).color(k.c.success.fg))
            .a11y_hidden()
    } else {
        mark(k, n)
    };
    let ink = if done { k.c.text_muted } else { k.c.text_base };
    let name = said(k, title).font(k.ty.ui_medium).color(ink);
    let head = row()
        .w_full()
        .gap(SP_3)
        .items_center()
        .child(lead)
        .child(name.grow(1.0).shrink());
    let inside =
        (!parts.is_empty()).then(|| col().w_full().pl(GLYPH_LG + SP_3).gap(SP_2).children(parts));
    col()
        .key(key)
        .w_full()
        .padding(SP_3)
        .gap(SP_2)
        .radius(RAD_LG)
        .fill(roles(k).container)
        .child(head)
        .children(inside)
}
