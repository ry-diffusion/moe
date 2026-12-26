//! The members of a group chat and who is typing there (`moe-ui`: `group_view.rs`).

use rune::{Color, El, Icon, col, el, icon, row, text};
use rune_kit::Kit;

use crate::button::pressable;
use crate::talk::group::{Author, face, ink};
use crate::tree::working_dot;
use crate::values::*;

/// The column at the right of a group chat. `rows` are [`member`]s.
pub fn members(k: &Kit, title: String, rows: Vec<El>) -> El {
    col()
        .key("members")
        .w(MEMBERS_W)
        .h_full()
        .px(SP_3)
        .pt(SP_3)
        .gap(SP_1)
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 0.0, LINE], k.c.border_muted)
        .child(
            text(title)
                .font(k.ty.text_small)
                .color(k.c.text_faint)
                .px(SP_2)
                .pb(SP_2),
        )
        .children(rows)
}

/// One member: its mark with a dot (green free, amber at work), and its name. With `goes` add `on_press`: it opens that conversation.
pub fn member(k: &Kit, key: String, a: &Author, working: bool, state: String, goes: bool) -> El {
    let dot: Color = if working {
        k.c.warning.fg
    } else {
        k.c.success.fg
    };
    let dot = el()
        .size(SP_3, SP_3)
        .radius(SP_3 / 2.0)
        .fill(dot)
        .border(RULE, k.c.layer_01)
        .a11y_hidden()
        .pin(None, Some(-RULE), Some(-RULE), None);
    let mark = el()
        .size(GLYPH_LG, GLYPH_LG)
        .child(face(k, a, GLYPH_LG))
        .child(dot);
    let words = text(a.name.clone())
        .font(k.ty.ui_medium)
        .color(ink(k, a))
        .truncate()
        .grow(1.0)
        .min_w(0.0)
        .shrink();
    let line = row()
        .key(key.clone())
        .w_full()
        .h(ROW_MAIN)
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_SM)
        .label(format!("{}, {state}", a.name))
        .child(mark)
        .child(words);
    if !goes {
        return line;
    }
    let line = line
        .role("button")
        .hover_fill(k.c.hover)
        .focusable(true)
        .press_on_return();
    pressable(&key, k.focus_ring(line, LINE, 0.0))
}

/// One of who works on a project, or a machine it works on: its mark with a dot, its name, and under it what it does now. Add `on_press`.
pub fn teammate(
    k: &Kit,
    key: &str,
    mark: &'static Icon,
    name: String,
    does: String,
    dot: El,
) -> El {
    let line = |words: &str, font, ink| {
        let words = text(words.to_string()).font(font).color(ink);
        words.truncate().w_full()
    };
    let said = format!("{name}, {does}");
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(line(&name, k.ty.ui, k.c.text_base))
        .child(line(&does, k.ty.small, k.c.text_faint));
    let mark = icon(mark, GLYPH_MD).color(k.c.icon_muted).a11y_hidden();
    let line = row()
        .w_full()
        .px(SP_2)
        .py(SP_1)
        .gap(SP_2)
        .items_center()
        .radius(RAD_SM)
        .label(said)
        .role("button")
        .hover_fill(k.c.hover)
        .focusable(true)
        .press_on_return()
        .child(mark)
        .child(words)
        .child(dot);
    pressable(key, k.focus_ring(line, LINE, 0.0))
}

/// One line of what a machine has to do: what it is for, and how it is. Add `on_press`.
pub fn job(k: &Kit, key: &str, of: String, does: String, dot: El) -> El {
    let label = format!("{of}, {does}");
    let of = text(of).font(k.ty.small).color(k.c.text_base).truncate();
    let does = text(does).font(k.ty.small).color(k.c.text_faint).truncate();
    let line = row()
        .w_full()
        .min_h(LEAD_MD)
        .pl(SP_5 + SP_2)
        .pr(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_SM)
        .label(label)
        .role("button")
        .hover_fill(k.c.hover)
        .focusable(true)
        .press_on_return()
        .child(of.shrink())
        .child(does.grow(1.0).shrink().align(rune::Align::End))
        .child(dot);
    pressable(key, k.focus_ring(line, LINE, 0.0))
}

/// The name of a part of the column, after the first.
pub fn part(k: &Kit, title: String) -> El {
    let words = text(title).font(k.ty.text_small).color(k.c.text_faint);
    row().w_full().px(SP_2).pt(SP_4).pb(SP_1).child(words)
}

/// "Name is typing…" with three dots that breathe, under the box.
pub fn typing(k: &Kit, words: String) -> El {
    let dots = row()
        .gap(SP_1)
        .items_center()
        .children((0..3).map(|_| working_dot(k)));
    row()
        .key("typing")
        .w_full()
        .min_w(0.0)
        .h(GLYPH_MD)
        .px(SP_4)
        .gap(SP_2)
        .items_center()
        .child(dots)
        .child(
            text(words)
                .font(k.ty.text_small)
                .color(k.c.text_faint)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
}
