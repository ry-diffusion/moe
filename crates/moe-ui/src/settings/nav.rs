//! The Settings panel's navigation (card #815): a flat list, one row per page with its icon and name, under quiet section titles, and
//! the search across the column's width. A page's groups are titles inside the page only: the list has no sub-items and no carets.
//!
//! The library's `Settings` lists a page's titled groups under it and fixes its rows' height and gap, so the panel draws this list
//! itself and gives the library's own sidebar no width. The rows are the main sidebar's: the same height, gap, radius, inset and
//! selected fill ([`crate::sidebar_measures`]).

use gpui::component::input::{Input, InputState};
use gpui::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui::{div, prelude::*, AnyElement, App, Entity, FontWeight, SharedString};
use moe_core::ph;

use crate::kit::{icon, icon_slot, IC_MD};
use crate::sidebar_measures::{selected_fill, ITEM_GAP, ITEM_RADIUS, SECTION_H};
use crate::theme::{z, Pal, RAD_SM, ROW_LIST, ROW_MAIN, SP_2, SP_3, TXT_BASE, TXT_SM};

/// The column's width, in design units: wide enough for the longest page name in both languages at the row's type size.
pub const NAV_W: f32 = 200.;
/// A page's icon in its row.
const ICON: f32 = 15.;

/// A row of the list: the page's index among all the pages, its name and its icon.
pub struct NavRow {
    pub ix: usize,
    pub title: SharedString,
    pub icon: Option<Icon>,
}

/// A section title and the rows under it. A section a search leaves empty is not passed in.
pub struct NavSection {
    pub heading: SharedString,
    pub rows: Vec<NavRow>,
}

/// The search field, as wide as the rows under it.
fn search_box(search: &Entity<InputState>, p: Pal, cx: &App) -> impl IntoElement {
    let focus = gpui::Focusable::focus_handle(search.read(cx), cx);
    h_flex()
        .id("settings-search")
        .debug_selector(|| "settings-search".into())
        .track_focus(&focus)
        .flex_none()
        .w_full()
        .h(z(ROW_MAIN))
        .px(z(SP_2))
        .gap(z(SP_2))
        .items_center()
        .rounded(z(RAD_SM))
        .border_1()
        .border_color(p.line)
        .hover(move |st| st.bg(p.hover))
        .in_focus(move |st| st.bg(p.fill).border_color(p.acc))
        .child(icon_slot(icon(ph!("magnifying-glass"), IC_MD, p.muted)))
        .child(div().flex_1().min_w_0().child(Input::new(search).small().appearance(false)))
}

/// The navigation column. `selected` is the page on display; `on_pick` shows another.
pub fn nav(search: &Entity<InputState>, sections: Vec<NavSection>, selected: usize, on_pick: impl Fn(usize, &mut App) + Clone + 'static, p: Pal, cx: &App) -> impl IntoElement {
    let mut list = v_flex().w_full();
    for (n, section) in sections.into_iter().enumerate() {
        let mut rows = v_flex().w_full().gap(z(ITEM_GAP));
        for NavRow { ix, title, icon: page_icon } in section.rows {
            let on = ix == selected;
            let pick = on_pick.clone();
            let glyph: AnyElement = match page_icon {
                Some(i) => i.size(z(ICON)).text_color(if on { p.text } else { p.subtle }).into_any_element(),
                None => div().into_any_element(),
            };
            rows = rows.child(
                h_flex()
                    .id(("settings-nav", ix))
                    .debug_selector(move || format!("settings-nav-{ix}"))
                    .w_full()
                    .h(z(ROW_LIST))
                    .px(z(SP_2))
                    .gap(z(SP_2))
                    .items_center()
                    .rounded(z(ITEM_RADIUS))
                    .cursor_pointer()
                    .text_size(z(TXT_BASE))
                    .when(on, |d| d.bg(selected_fill(p)).text_color(p.text).font_weight(FontWeight::MEDIUM))
                    .when(!on, |d| d.text_color(p.muted).hover(move |st| st.bg(p.hover).text_color(p.text)))
                    .child(div().size(z(ICON)).flex_none().flex().items_center().justify_center().child(glyph))
                    // Not `flex_1`: the label is as wide as its text, so a test sees a cut name as a label that reaches the row's edge.
                    .child(div().debug_selector(move || format!("settings-nav-label-{ix}")).min_w_0().truncate().child(title))
                    .on_click(move |_, _, cx| pick(ix, cx)),
            );
        }
        list = list.child(
            v_flex()
                .w_full()
                .when(n > 0, |d| d.mt(z(SP_2)))
                .child(
                    h_flex()
                        .debug_selector(move || format!("settings-nav-section-{n}"))
                        .flex_none()
                        .h(z(SECTION_H))
                        .px(z(SP_2))
                        .text_size(z(TXT_SM))
                        .text_color(p.subtle)
                        .child(div().min_w_0().truncate().child(section.heading)),
                )
                .child(rows),
        );
    }
    v_flex()
        .debug_selector(|| "settings-nav".into())
        .flex_none()
        .w(z(NAV_W))
        .h_full()
        .bg(p.chrome)
        .border_r_1()
        .border_color(p.line)
        .px(z(SP_2))
        .pt(z(SP_3))
        .pb(z(SP_2))
        .gap(z(SP_2))
        .child(search_box(search, p, cx))
        .child(div().id("settings-nav-list").debug_selector(|| "settings-nav-list".into()).flex_1().min_h_0().w_full().overflow_y_scroll().child(list))
}
