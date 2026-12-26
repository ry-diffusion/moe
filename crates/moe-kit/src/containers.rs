//! Card, list row, header, empty state and error state.

use rune::{Align, Color, El, Icon, SystemMaterial, col, el, icon, row, text};
use rune_kit::{Kit, State};

use crate::button::pressable;
use crate::motion::{moves, shake};
use crate::values::{
    DOT, EMPTY_SHAPE, FILM, GLYPH_LG, IC_MD, RAD_LG, RAD_MD, RAD_ROW, RAD_XS, ROW_LIST, ROW_TWO,
    SHEET_GAP, SP_1, SP_2, SP_3, SP_4, roles,
};

/// The corners of one line of a segmented list: large at the two ends of it, small between two lines (`ListItem.kt`, androidx).
pub fn segment(first: bool, last: bool) -> [f32; 4] {
    let of = |end| if end { RAD_MD } else { RAD_XS };
    [of(first), of(first), of(last), of(last)]
}

/// The ground of the window around the sheet. With `glass` it is the system's own, which shows what is behind the window, under a film of the
/// theme's colour: what is written on it has to be read over any picture. Where the system has none, both are the plain colour.
pub fn shell(k: &Kit, glass: bool) -> El {
    let shell = row().key("window").w_full().h_full().fill(k.c.bg_deep);
    if !glass {
        return shell;
    }
    let film = if k.dark { FILM.0 } else { FILM.1 };
    let film = el()
        .key("film")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(k.c.bg_deep.alpha(film))
        .a11y_hidden();
    shell.system_material(SystemMaterial::Sidebar).child(film)
}

/// What lies on the [`shell`] has no colour of its own, or nothing would be seen through it. A phone has no shell.
pub fn on_shell(k: &Kit, part: El) -> El {
    if crate::nav::width(k) == crate::nav::Width::Compact {
        part.fill(k.c.bg_deep)
    } else {
        part
    }
}

/// The page: a sheet with large corners over the window's own colour. `alone`: there is nothing at its left.
pub fn sheet(k: &Kit, alone: bool, page: El) -> El {
    // A phone has no room around it: the window's own colour is only behind the clock, and the corners say where the page starts.
    if crate::nav::width(k) == crate::nav::Width::Compact {
        let sheet = row().key("sheet").w_full().grow(1.0).min_h(0.0);
        let sheet = sheet.radius(RAD_LG).clip_rounded(RAD_LG);
        return sheet.fill(k.c.bg_base).child(page);
    }
    let page = row()
        .key("sheet")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .radius(RAD_LG)
        .clip_rounded(RAD_LG)
        .fill(k.c.bg_base)
        .child(page);
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .py(SHEET_GAP)
        .pr(SHEET_GAP)
        .pl(if alone { SHEET_GAP } else { 0.0 })
        .child(page)
}

pub fn card(k: &Kit, content: El) -> El {
    col()
        .w_full()
        .padding(SP_4)
        .gap(SP_2)
        .radius(RAD_LG)
        .fill(k.c.layer_01)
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
            .fill(roles(k).secondary_container)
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
        .px(SP_3)
        .gap(SP_3)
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
                .color(crate::values::hue(k.dark, crate::values::Hue::Red))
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
        .child(
            row()
                .size(EMPTY_SHAPE, EMPTY_SHAPE)
                .center()
                .a11y_hidden()
                .child(
                    icon(crate::feedback::shape_of(key), EMPTY_SHAPE)
                        .color(roles(k).secondary_container)
                        .absolute(0.0, 0.0),
                )
                .child(icon(i, GLYPH_LG).color(roles(k).on_secondary_container)),
        )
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
