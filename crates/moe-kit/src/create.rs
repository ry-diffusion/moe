//! "What do you want to create?" (`moe-ui`: `create.rs`): one column in the middle, the idea, the plan, and the steps left to the person.

use rune::{El, TextStyle, col, el, icon, row, text};
use rune_kit::Kit;

use crate::board::chip;
use crate::button::pressable;
use crate::controls::Tone;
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

/// One of a few to pick from: its name, who is in it, how it is, and whether it is the one. Add `on_press` to what this returns.
pub fn choice(
    k: &Kit,
    key: &str,
    name: String,
    who: Option<String>,
    (is, tone): (String, Tone),
    on: bool,
) -> El {
    let r = roles(k);
    let ring = if on { k.c.text_accent } else { k.c.icon_muted };
    let dot = on.then(|| el().size(DOT, DOT).radius(DOT / 2.0).fill(k.c.text_accent));
    let radio = row().size(IC_MD, IC_MD).radius(IC_MD / 2.0).center();
    let radio = radio.border(LINE * 2.0, ring).children(dot).a11y_hidden();
    let words = text(name.clone()).font(k.ty.ui_medium).color(k.c.text_base);
    let who = who.map(|who| {
        let who = text(who).font(k.ty.small).color(k.c.text_muted);
        who.truncate()
    });
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(words)
        .children(who);
    let look = row()
        .w_full()
        .min_h(ROW_TWO)
        .px(SP_3)
        .gap(SP_3)
        .items_center()
        .radius(RAD_MD)
        .role("radio")
        .label(name)
        .a11y_selected(on)
        .focusable(true)
        .press_on_return()
        .child(radio)
        .child(words)
        .child(chip(k, None, is, tone));
    let look = if on {
        look.fill(r.container_high)
    } else {
        look.hover_fill(k.c.hover)
    };
    pressable(key, k.focus_ring_state(look, 2.0, -2.0, false))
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
