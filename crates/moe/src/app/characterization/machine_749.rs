//! Card #749: the composer's "where the session runs" picker. The chin draws it in light and dark; it lists this computer (checked, with its
//! system) and nothing else until the Connect screen holds a link; picking this computer changes nothing, and "Add machine…" or another
//! machine opens Settings on Connections, where the link and its token live (ADR 0087). No connection is opened from here.

use moe_ui::composer::MachineState;
use moe_ui::shell::ShellActions as _;

use super::composer_680::{frame, setup};

#[gpui::test]
fn the_chin_shows_where_the_session_runs_in_both_themes(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = setup(cx, "m749", false);
    let mut seen = Vec::new();
    for dark in [false, true] {
        vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
        for _ in 0..3 {
            frame(vcx);
        }
        let at = vcx.debug_bounds("composer-machine").unwrap_or_else(|| panic!("the picker is in the chin (dark={dark})"));
        let chin = vcx.debug_bounds("composer-chin").expect("the chin");
        assert!(chin.contains(&at.center()), "it sits in the chin");
        seen.push(at.size);
    }
    // The chin's left group is centred by what the right one holds, which settles over frames: the picker's own size is what must match.
    assert_eq!(seen[0], seen[1], "light and dark draw it the same size");

    let pick = m.update(vcx, |m, cx| m.machine_pick(cx));
    assert_eq!(pick.machines.len(), 1, "only this computer until a link exists: {pick:?}");
    let here = &pick.machines[0];
    assert!(here.current && here.state == MachineState::Here && here.os.is_some(), "{here:?}");
    assert_eq!(pick.can_add, cfg!(debug_assertions), "Add machine… only where the Connect screen exists");
    let names: Vec<_> = [moe_i18n::Lang::PtBr, moe_i18n::Lang::En].iter().map(|l| moe_i18n::I18n::new(*l).t("machine-where")).collect();
    assert_eq!(names, ["Onde a sessão roda", "Where the session runs"]);

}

/// Card #1031: the menus of the chin open above it, so they cover neither their button nor the chin, and the machine menu's rows share a column.
#[gpui::test]
fn the_chin_s_menus_open_above_it_with_their_rows_in_one_column(cx: &mut gpui::TestAppContext) {
    let (_, vcx, _) = setup(cx, "m1031", false);
    for _ in 0..3 {
        frame(vcx);
    }
    let button = vcx.debug_bounds("composer-machine").expect("the picker");
    vcx.simulate_click(button.center(), gpui::Modifiers::none());
    for _ in 0..4 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(300));
        frame(vcx);
    }
    let row = vcx.debug_bounds("machine-menu-row").expect("the menu is open");
    assert!(row.bottom() <= button.top(), "above its button: {row:?} / {button:?}");
    if cfg!(debug_assertions) {
        let add = vcx.debug_bounds("machine-menu-add").expect("Add machine…");
        assert!(add.bottom() <= button.top(), "above its button: {add:?} / {button:?}");
        assert_eq!(add.left(), row.left(), "one column");
    }
}

/// Card #1085: with a machine listed, the same menu picks where the project's tasks and tests run, and the chip says so.
#[gpui::test]
fn the_menu_picks_where_the_project_s_tasks_run(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = setup(cx, "m1085", false);
    let places = |vcx: &mut gpui::VisualTestContext| m.update(vcx, |m, cx| m.machine_pick(cx)).tasks.into_iter().map(|t| (t.machine, t.current)).collect::<Vec<_>>();
    m.update(vcx, |m, cx| m.composer_pick_task_machine(Some("box".into()), cx));
    let picked = places(vcx);
    assert!(picked.contains(&(Some("box".into()), true)) && picked[0] == (None, false), "{picked:?}");
    for _ in 0..3 {
        frame(vcx);
    }
    let button = vcx.debug_bounds("composer-machine").expect("the picker");
    vcx.simulate_click(button.center(), gpui::Modifiers::none());
    for _ in 0..4 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(300));
        frame(vcx);
    }
    let here = vcx.debug_bounds("machine-menu-tasks-here").expect("this computer is offered");
    assert_eq!(here.left(), vcx.debug_bounds("machine-menu-row").expect("the session's rows").left(), "one column");
    vcx.simulate_click(here.center(), gpui::Modifiers::none());
    frame(vcx);
    assert!(!places(vcx).iter().any(|(machine, current)| machine.is_some() && *current), "back to this computer");
}

/// Picking goes to the shell: this computer opens nothing; another machine and "Add machine…" open Settings on Connections.
#[gpui::test]
fn another_machine_and_add_open_settings_on_connections(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = super::moe_rooted(cx);
    // The remote controller preset to "unavailable": opening Settings must not open the real device store.
    m.update(vcx, |m, _| {
        let _ = m.remote.set(Err("test".into()));
    });
    // This computer: nothing opens.
    vcx.update(|w, cx| m.update(cx, |m, cx| m.composer_pick_machine("here", w, cx)));
    frame(vcx);
    assert!(m.read_with(vcx, |m, _| m.settings_view.as_ref().and_then(gpui::WeakEntity::upgrade).is_none()), "picking this computer opens nothing");
    // Another machine (a link the Connect screen holds): Settings opens on Connections, where that link is.
    vcx.update(|w, cx| m.update(cx, |m, cx| m.composer_pick_machine("link:192.0.2.10:7420", w, cx)));
    for _ in 0..3 {
        frame(vcx);
    }
    let view = m.read_with(vcx, |m, _| m.settings_view.clone()).and_then(|w| w.upgrade()).expect("Settings is open");
    let state = view.read_with(vcx, |v, _| v.state.clone());
    assert_eq!(state.read_with(vcx, |s, _| s.selected_index().page_ix), moe_ui::settings::PAGE_CONNECTIONS);
    // "Add machine…" with Settings already open stays on Connections (it does not toggle it closed).
    vcx.update(|w, cx| m.update(cx, |m, cx| m.composer_add_machine(w, cx)));
    frame(vcx);
    assert!(m.read_with(vcx, |m, _| m.settings_view.as_ref().and_then(gpui::WeakEntity::upgrade).is_some()));
    assert_eq!(state.read_with(vcx, |s, _| s.selected_index().page_ix), moe_ui::settings::PAGE_CONNECTIONS);
}
