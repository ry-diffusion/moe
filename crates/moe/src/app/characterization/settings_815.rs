//! Card #815: the Settings panel's navigation is a flat list. One row per page with nothing between two rows of a section (a page's
//! groups are titles inside the page, not sub-items), the search is as wide as the rows, no page name is cut in either language, every
//! page is in view without scrolling in a 1400x900 window, and the search still finds a setting inside a page.

use gpui::component::setting::{SelectIndex, SettingsState};
use gpui::{px, Bounds, Entity, Pixels, VisualTestContext};
use moe_ui::settings::nav::NAV_W;
use moe_ui::settings::SettingsView;
use moe_ui::sidebar_measures::ITEM_GAP;
use moe_ui::theme::{z, ROW_LIST, SP_2};

use super::moe_rooted;
use crate::app::Moe;

/// The pages, in order, and where a section starts: Moe (General, Work), Agents and extensions (Agents, Bots, Rules, Plugins), Access
/// and safety (Remote, Connections, Machines, Permissions), Advanced.
const PAGES: usize = 11;
const SECTION_STARTS: [usize; 4] = [0, 2, 6, 10];

fn frames(vcx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
    }
}

fn b(vcx: &mut VisualTestContext, sel: &str) -> Bounds<Pixels> {
    let sel: &'static str = sel.to_string().leak();
    vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

fn drawn(vcx: &mut VisualTestContext, sel: &str) -> bool {
    let sel: &'static str = sel.to_string().leak();
    vcx.debug_bounds(sel).is_some()
}

fn near(a: Pixels, b: Pixels) -> bool {
    (a - b).abs() <= px(0.6)
}

fn settings(cx: &mut gpui::TestAppContext, lang: moe_i18n::Lang) -> (Entity<Moe>, &mut VisualTestContext, Entity<SettingsView<Moe>>, Entity<SettingsState>) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe_rooted(cx);
    vcx.simulate_resize(gpui::size(px(1400.), px(900.)));
    m.update(vcx, |m, _| {
        let _ = m.remote.set(Err("test".into()));
        m.i18n = moe_i18n::I18n::new(lang);
    });
    vcx.update(|window, cx| m.update(cx, |m, cx| m.open_settings(window, cx)));
    frames(vcx, 10);
    let view = m.read_with(vcx, |m, _| m.settings_view.clone()).and_then(|w| w.upgrade()).expect("the panel is open");
    let state = view.read_with(vcx, |v, _| v.state.clone());
    (m, vcx, view, state)
}

fn go(vcx: &mut VisualTestContext, state: &Entity<SettingsState>, ix: usize) {
    state.update_in(vcx, |s, _, cx| s.set_selected_index(SelectIndex { page_ix: ix, group_ix: None }, cx));
    frames(vcx, 10);
}

/// One row per page and nothing else in the list: two rows of a section are one gap apart whichever page is open (General and Bots
/// used to open their groups as sub-items), every row is a list row's height, and the whole list is in view in a 1400x900 window.
#[gpui::test]
fn the_navigation_is_a_flat_list_and_every_page_is_in_view(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _view, state) = settings(cx, moe_i18n::Lang::En);
    // General (two titled groups), Bots (a group per bot) and Advanced (three groups), each on display in turn.
    for open in [0, 3, 10] {
        go(vcx, &state, open);
        let (nav, list) = (b(vcx, "settings-nav"), b(vcx, "settings-nav-list"));
        let rows: Vec<Bounds<Pixels>> = (0..PAGES).map(|ix| b(vcx, &format!("settings-nav-{ix}"))).collect();
        for (ix, row) in rows.iter().enumerate() {
            assert!(near(row.size.height, z(ROW_LIST)), "row {ix} is a list row tall: {row:?} (page {open} open)");
            assert!(row.top() >= list.top() - px(0.6) && row.bottom() <= list.bottom() + px(0.6), "row {ix} is in view without scrolling: {row:?} in {list:?} (page {open} open)");
            if ix > 0 && !SECTION_STARTS.contains(&ix) {
                assert!(near(row.top() - rows[ix - 1].bottom(), z(ITEM_GAP)), "nothing between rows {} and {ix}: {:?} then {row:?} (page {open} open)", ix - 1, rows[ix - 1]);
            }
        }
        // A section's first row sits right under its title, and the title right under the section before.
        for (n, &first) in SECTION_STARTS.iter().enumerate() {
            let head = b(vcx, &format!("settings-nav-section-{n}"));
            assert!(near(rows[first].top(), head.bottom()), "section {n}'s first row is under its title (page {open} open)");
            if n > 0 {
                assert!(near(head.top() - rows[first - 1].bottom(), z(SP_2)), "section {n} follows the last row of the one before (page {open} open)");
            }
        }
        assert!(!drawn(vcx, &format!("settings-nav-{PAGES}")), "and no row past the last page");
        assert!(rows[PAGES - 1].bottom() <= nav.bottom(), "the last page is inside the column");
        // The page is drawn right of the column: the library's own sidebar takes no width.
        let page = b(vcx, "settings-page");
        assert!(near(nav.size.width, z(NAV_W)) && page.left() >= nav.right() - px(0.6) && page.left() <= nav.right() + px(2.), "the page starts where the column ends: {nav:?} {page:?}");
    }
}

/// The search is as wide as the rows: the same left and right edges, inside the column with the same inset on both sides.
#[gpui::test]
fn the_search_is_as_wide_as_the_rows(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _view, _state) = settings(cx, moe_i18n::Lang::En);
    let (nav, search, row) = (b(vcx, "settings-nav"), b(vcx, "settings-search"), b(vcx, "settings-nav-0"));
    assert!(near(search.left(), row.left()) && near(search.right(), row.right()), "the search and a row share their edges: {search:?} {row:?}");
    assert!(near(search.left() - nav.left(), z(SP_2)), "inset from the column's left: {search:?} in {nav:?}");
    // The column's right edge is its 1-point rule.
    assert!(near(nav.right() - search.right(), z(SP_2) + px(1.)), "and the same from its right: {search:?} in {nav:?}");
    assert!(search.bottom() <= row.top(), "above the list");
}

/// No page name is cut at the column's width, in English and in Portuguese: a cut label reaches the row's inner edge, a whole one stops
/// before it.
/// The test platform's text is a stand-in that gives every glyph the width of an "m", wider than the real font: a name that fits here
/// fits on screen with room to spare.
#[gpui::test]
fn no_page_name_is_cut_in_either_language(cx: &mut gpui::TestAppContext) {
    for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
        let (_m, vcx, _view, state) = settings(cx, lang);
        // The marked row is in a heavier weight, so each page is measured marked too.
        for open in 0..PAGES {
            go(vcx, &state, open);
            for ix in 0..PAGES {
                let (row, label) = (b(vcx, &format!("settings-nav-{ix}")), b(vcx, &format!("settings-nav-label-{ix}")));
                assert!(label.size.width > px(10.), "the label is drawn: {label:?}");
                assert!(label.right() < row.right() - z(SP_2) - px(1.), "page {ix} is whole in {}: {label:?} in {row:?} (page {open} open)", lang.code());
            }
        }
    }
}

/// A search leaves the pages that hold a match and the sections that still have one, shows the first of them, and an empty search brings
/// the whole list back. Typing in the field searches, and a search set from outside shows in the field.
#[gpui::test]
fn the_search_finds_a_setting_inside_a_page(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, view, state) = settings(cx, moe_i18n::Lang::En);
    go(vcx, &state, 9);
    // "keep Mac awake" is a row of General only.
    let search = view.read_with(vcx, |v, _| v.search.clone());
    vcx.update(|window, cx| gpui::Focusable::focus_handle(search.read(cx), cx).focus(window, cx));
    vcx.simulate_input("awake");
    frames(vcx, 10);
    assert_eq!(state.read_with(vcx, |s, cx| s.query(cx).to_string()), "awake", "what is typed is searched");
    assert_eq!(state.read_with(vcx, |s, _| s.selected_index().page_ix), 0, "the search moved to the page that holds the setting");
    assert!(drawn(vcx, "settings-nav-0"), "General stays in the list");
    for ix in 1..PAGES {
        assert!(!drawn(vcx, &format!("settings-nav-{ix}")), "page {ix} has no match and leaves the list");
    }
    assert!(drawn(vcx, "settings-nav-section-0") && !drawn(vcx, "settings-nav-section-1"), "only the section with a match keeps its title");
    assert!(!drawn(vcx, "settings-no-results") && !drawn(vcx, "switch-set-notifications"), "the page is General cut to the rows that match");

    // Esc empties the search and the list is whole again; the panel stays open.
    vcx.simulate_keystrokes("escape");
    frames(vcx, 10);
    assert_eq!(state.read_with(vcx, |s, cx| s.query(cx).to_string()), "");
    assert!((0..PAGES).all(|ix| drawn(vcx, &format!("settings-nav-{ix}"))), "every page is back");
    assert!(vcx.update(gpui::component::WindowExt::has_active_dialog), "the panel is still open");

    // A search set on the state (a command, a test) shows in the field and filters the list the same way: "quota resets" is in the
    // description of a row of the Agents page.
    state.update_in(vcx, |s, window, cx| s.set_query("quota resets", window, cx));
    frames(vcx, 10);
    assert_eq!(search.read_with(vcx, |s, _| s.value().to_string()), "quota resets", "the field shows the search");
    assert_eq!(state.read_with(vcx, |s, _| s.selected_index().page_ix), 2);
    assert!(drawn(vcx, "settings-nav-2") && !drawn(vcx, "settings-nav-0"), "found by its description");

    // Nothing matches: no row, and the library says so in the page.
    state.update_in(vcx, |s, window, cx| s.set_query("zzzz-no-such-setting", window, cx));
    frames(vcx, 10);
    assert!((0..PAGES).all(|ix| !drawn(vcx, &format!("settings-nav-{ix}"))), "no page is listed");
    assert!(drawn(vcx, "settings-no-results"));
}

/// A click on a row shows its page and marks the row.
#[gpui::test]
fn a_click_on_a_row_shows_its_page(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _view, state) = settings(cx, moe_i18n::Lang::En);
    assert!(drawn(vcx, "appearance-dark"), "General is the first page");
    let at = b(vcx, "settings-nav-10").center();
    vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    vcx.simulate_click(at, gpui::Modifiers::none());
    frames(vcx, 10);
    assert_eq!(state.read_with(vcx, |s, _| s.selected_index().page_ix), 10);
    assert!(drawn(vcx, "switch-set-blast-radius") && !drawn(vcx, "appearance-dark"), "Advanced is on display");
}
