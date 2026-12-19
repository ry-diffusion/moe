//! Card #684: the Settings panel. ⌘, opens it and closes it again, the search finds a setting that lives on another page, and a
//! setting changed in the new panel has the effect it had in the old window (same fields, same `Moe` setters).

use gpui::component::WindowExt;

use super::moe_rooted;

/// A headless `Moe` in a rooted window. The remote controller is preset to "unavailable": opening it would open the real device store,
/// which a test must never do (the remote section has its own test, with a temporary database).
fn moe(cx: &mut gpui::TestAppContext) -> (gpui::Entity<crate::app::Moe>, &mut gpui::VisualTestContext) {
    let (m, vcx) = moe_rooted(cx);
    m.update(vcx, |m, _| {
        let _ = m.remote.set(Err("test".into()));
        m.i18n = moe_i18n::I18n::new(moe_i18n::Lang::En);
    });
    (m, vcx)
}

fn frame(vcx: &mut gpui::VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx.run_until_parked();
}

fn toggle(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext) {
    vcx.update(|window, cx| m.update(cx, |m, cx| m.open_settings(window, cx)));
    frame(vcx);
}

fn open_dialog(vcx: &mut gpui::VisualTestContext) -> bool {
    vcx.update(WindowExt::has_active_dialog)
}

fn click(vcx: &mut gpui::VisualTestContext, sel: &'static str) {
    let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(at.center(), gpui::Modifiers::none());
    frame(vcx);
}

fn settle(vcx: &mut gpui::VisualTestContext) {
    for _ in 0..30 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        frame(vcx);
    }
}

#[gpui::test]
fn command_comma_opens_the_panel_and_again_closes_it(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    assert!(!open_dialog(vcx));
    toggle(&m, vcx);
    assert!(open_dialog(vcx), "⌘, opens the panel");
    toggle(&m, vcx);
    assert!(!open_dialog(vcx), "⌘, again closes it");
    settle(vcx);
    toggle(&m, vcx);
    assert!(open_dialog(vcx), "and it opens again");
}

#[gpui::test]
fn under_reduce_motion_the_panel_opens_at_once(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    toggle(&m, vcx);
    assert!(open_dialog(vcx));
    // No entrance animation: the first frame already draws the panel's controls.
    assert!(vcx.debug_bounds("appearance-dark").is_some(), "the panel is drawn on the first frame");
}

#[gpui::test]
fn the_search_finds_a_setting_on_another_page(cx: &mut gpui::TestAppContext) {
    use gpui::component::setting::SelectIndex;
    let (m, vcx) = moe(cx);
    toggle(&m, vcx);
    let view = m.read_with(vcx, |m, _| m.settings_view.clone()).and_then(|w| w.upgrade()).expect("the panel is open");
    let state = view.read_with(vcx, |v, _| v.state.clone());
    // Park on the last page (Permissions), then look for "keep Mac awake", which is on the first (General).
    state.update_in(vcx, |s, _, cx| s.set_selected_index(SelectIndex { page_ix: 8, group_ix: None }, cx));
    frame(vcx);
    assert_eq!(state.read_with(vcx, |s, _| s.selected_index().page_ix), 8);
    state.update_in(vcx, |s, window, cx| s.set_query("awake", window, cx));
    settle(vcx);
    assert_eq!(state.read_with(vcx, |s, _| s.selected_index().page_ix), 0, "the search moved to the page that holds the setting");
    // The description is searched too: "quota resets" only appears in the hint of an Engines page setting.
    state.update_in(vcx, |s, window, cx| s.set_query("quota resets", window, cx));
    settle(vcx);
    assert_eq!(state.read_with(vcx, |s, _| s.selected_index().page_ix), 2, "found by its description, on another page");
}

#[gpui::test]
fn changing_a_setting_in_the_panel_has_todays_effect(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    toggle(&m, vcx);
    // The theme: the three-icon control sets the same field and saves, as the dropdown did.
    click(vcx, "appearance-dark");
    assert_eq!(m.read_with(vcx, |m, _| m.appearance.clone()), "dark");
    click(vcx, "appearance-light");
    assert_eq!(m.read_with(vcx, |m, _| m.appearance.clone()), "light");
    // A switch (notifications): the same field the old window set.
    let before = m.read_with(vcx, |m, _| m.notifications);
    click(vcx, "switch-set-notifications");
    assert_eq!(m.read_with(vcx, |m, _| m.notifications), !before);
    click(vcx, "switch-set-notifications");
    assert_eq!(m.read_with(vcx, |m, _| m.notifications), before);
}

#[gpui::test]
fn esc_closes_the_panel(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    toggle(&m, vcx);
    assert!(open_dialog(vcx));
    vcx.simulate_keystrokes("escape");
    settle(vcx);
    assert!(!open_dialog(vcx), "Esc closes the panel");
}

/// Where a control sits on the first frame after opening and once everything has settled.
fn first_and_rest(cx: &mut gpui::TestAppContext, reduce: bool) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, reduce));
    let (m, vcx) = moe(cx);
    toggle(&m, vcx);
    let first = vcx.debug_bounds("appearance-dark").expect("drawn on the first frame");
    for _ in 0..60 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        frame(vcx);
    }
    (first, vcx.debug_bounds("appearance-dark").expect("still drawn"))
}

#[gpui::test]
fn reduce_motion_skips_the_slide(cx: &mut gpui::TestAppContext) {
    let (first, rest) = first_and_rest(cx, true);
    assert_eq!(first, rest, "under Reduce motion the panel is at its place on the first frame");
    let (first, rest) = first_and_rest(cx, false);
    assert_ne!(first, rest, "without it the panel slides in (so the check above means something)");
}
