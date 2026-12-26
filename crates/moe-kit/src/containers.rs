//! Card, list row, header, empty state and error state.

use rune::{Align, Color, El, Icon, col, el, icon, row, text};
use rune_kit::{Kit, State};

use crate::button::pressable;
use crate::motion::{moves, shake};
use crate::values::{
    DOT, GLYPH_LG, IC_MD, LINE, RAD_LG, RAD_ROW, ROW_LIST, ROW_TWO, SP_1, SP_2, SP_4,
};

pub fn card(k: &Kit, content: El) -> El {
    col()
        .w_full()
        .padding(SP_4)
        .gap(SP_2)
        .radius(RAD_LG)
        .fill(k.c.layer_01)
        .border(LINE, k.c.border_base)
        .motion(moves(k).base())
        .child(content)
}

/// One line of a list: an optional dot, a title and an optional detail under it.
#[derive(Clone, Debug, Default)]
pub struct ListRow {
    pub title: String,
    pub detail: Option<String>,
    pub dot: Option<Color>,
    pub icon: Option<&'static Icon>,
    pub selected: bool,
    /// Only the gallery forces one; the pointer and the keyboard decide otherwise.
    pub state: State,
}

/// `list` names the list, for the mark of the selected row to slide from one row to the other. Add `on_press` to what this returns.
pub fn list_row(k: &Kit, list: &str, key: &str, r: ListRow) -> El {
    let enabled = r.state != State::Disabled;
    let mark = r.selected.then(|| {
        el().key("mark")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(RAD_ROW)
            .fill(k.c.pressed)
            .matched(format!("{list}-mark"))
            .matched_in_place()
            .matched_motion(moves(k).fast())
            .a11y_hidden()
    });
    let ink = if r.selected {
        k.c.text_base.alpha(0.8)
    } else {
        k.c.text_muted
    };
    let height = if r.detail.is_some() {
        ROW_TWO
    } else {
        ROW_LIST
    };
    let words = col()
        .grow(1.0)
        .shrink()
        .child(
            text(r.title.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate(),
        )
        .children(
            r.detail
                .map(|d| text(d).font(k.ty.small).color(ink).truncate()),
        );
    let base = row()
        .w_full()
        .h(height)
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .radius(RAD_ROW)
        .role("button")
        .trace_name(crate::check::LINE_OF_LIST)
        .label(r.title)
        .a11y_selected(r.selected)
        .focusable(enabled)
        .disabled(!enabled);
    let base = if enabled {
        base.press_on_return()
    } else {
        base
    };
    let base = k.focus_ring_state(base, 2.0, -2.0, r.state == State::Focus);
    let base = k.overlay_state(base, r.state, r.state == State::Hover, enabled);
    let base = base
        .children(mark)
        .children(r.icon.map(|i| {
            icon(i, IC_MD)
                .color(crate::values::hue(k.dark, crate::values::Hue::Cyan))
                .a11y_hidden()
        }))
        .children(r.dot.map(|c| el().size(DOT, DOT).radius(DOT / 2.0).fill(c)))
        .child(words);
    pressable(key, k.disabled_dim(base, !enabled))
}

/// The top of a column: its name, and what can be done there.
pub fn header(k: &Kit, title: &str, actions: impl IntoIterator<Item = El>) -> El {
    row()
        .w_full()
        .min_h(ROW_LIST)
        .gap(SP_2)
        .items_center()
        .child(
            text(title.to_string())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .children(actions)
}

/// Nothing to show, and that is fine.
pub fn empty(k: &Kit, key: &str, i: &'static Icon, words: String, action: Option<El>) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .padding(SP_4)
        .gap(SP_2)
        .items_center()
        .child(icon(i, GLYPH_LG).color(k.c.icon_muted).a11y_hidden())
        .child(
            text(words)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .align(Align::Center),
        )
        .children(action)
}

/// It did not work: what, why, and the way out. It shakes once when it shows up.
pub fn failure(k: &Kit, key: &str, what: String, why: String, action: El) -> El {
    let line = |s: String, font, color| text(s).font(font).color(color).wrap().w_full();
    let body = col()
        .key(key.to_string())
        .role("alert")
        .w_full()
        .padding(SP_4)
        .gap(SP_2)
        .child(line(what, k.ty.ui_medium, k.c.text_base))
        .child(line(why, k.ty.small, k.c.danger.fg))
        .child(row().pt(SP_1).child(action));
    shake(k, body)
}
