//! Card #683 (S-1): render tests of the sidebar, now drawn by `moe_ui::sidebar`, in light and dark. The boxes (top row, search, footer,
//! Chat | Code switcher) are read from the debug selectors; their geometry must be the same in both modes, with the footer at the bottom.

use std::time::Duration;

use gpui::{Bounds, Entity, Pixels, VisualTestContext};

use super::{add_session, moe, set_projects, settle, sync_mirror_of};
use crate::app::Moe;

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn setup(cx: &mut gpui::TestAppContext) -> (Entity<Moe>, &mut VisualTestContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| {
        m.sidebar_open = true;
        m.set_tab(moe_ui::tab::MainTab::Code, cx);
    });
    settle(&m, vcx);
    for _ in 0..30 {
        frame(vcx);
        if vcx.debug_bounds("sb-footer").is_some() && vcx.debug_bounds("sb-search-wrap").is_some() {
            break;
        }
    }
    (m, vcx)
}

fn appearance(vcx: &mut VisualTestContext, dark: bool) {
    vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
    for _ in 0..3 {
        frame(vcx);
    }
}

fn rects(vcx: &mut VisualTestContext) -> Vec<(&'static str, Bounds<Pixels>)> {
    ["sb-top", "sb-new", "sb-search-wrap", "sb-footer", "sb-account", "sb-devices"]
        .into_iter()
        .filter_map(|s| vcx.debug_bounds(s).map(|b| (s, b)))
        .collect()
}

#[gpui::test]
fn the_sidebar_has_the_same_geometry_in_light_and_dark(cx: &mut gpui::TestAppContext) {
    let (_m, vcx) = setup(cx);
    appearance(vcx, false);
    let light = rects(vcx);
    appearance(vcx, true);
    let dark = rects(vcx);
    for name in ["sb-top", "sb-new", "sb-search-wrap", "sb-footer"] {
        assert!(light.iter().any(|(n, _)| *n == name), "{name} is drawn in light");
    }
    assert_eq!(light, dark, "light and dark lay the sidebar out the same");
}

#[gpui::test]
fn the_footer_sits_below_the_search_and_the_search_shares_a_row_with_the_plus(cx: &mut gpui::TestAppContext) {
    let (_m, vcx) = setup(cx);
    for dark in [false, true] {
        appearance(vcx, dark);
        let (top, search, new, footer) = (vcx.debug_bounds("sb-top").unwrap(), vcx.debug_bounds("sb-search-wrap").unwrap(), vcx.debug_bounds("sb-new").unwrap(), vcx.debug_bounds("sb-footer").unwrap());
        assert!(footer.top() > top.bottom(), "dark={dark}: the footer is below the top row");
        assert!(search.right() <= new.left() + gpui::px(1.), "dark={dark}: search and + share a row");
    }
}

/// Card #709: the reference heights and paddings, read from the drawn boxes in both themes.
#[gpui::test]
fn the_sidebar_rows_and_paddings_follow_the_reference_measures_in_light_and_dark(cx: &mut gpui::TestAppContext) {
    use moe_ui::scale::{ROW_MAIN, SP_2};
    use moe_ui::theme::ZOOM;
    let (_m, vcx) = setup(cx);
    for dark in [false, true] {
        appearance(vcx, dark);
        let search = vcx.debug_bounds("sb-search-wrap").unwrap();
        let (want_h, want_inset) = (ROW_MAIN * ZOOM, SP_2 * ZOOM);
        let h: f32 = search.size.height.into();
        let left: f32 = search.left().into();
        assert!((h - want_h).abs() <= 1., "dark={dark}: the search row is {h} points tall, want {want_h}");
        assert!((left - want_inset).abs() <= 1., "dark={dark}: the row sits {left} points from the edge, want {want_inset}");
        let footer = vcx.debug_bounds("sb-footer").unwrap();
        assert!(footer.left() <= search.left(), "dark={dark}: the footer spans the column, at or left of the search row");
    }
}

/// Card #973: the row of a card's agent gives the task's name the whole first line, with the model, state and time under it.
#[gpui::test]
fn an_agent_row_shows_the_task_name_over_its_model_and_time(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = setup(cx);
    set_projects(&m, vcx, &["/tmp/row-973".into()]);
    let coord = add_session(&m, vcx, "row-973-coord", "coordinator", "/tmp/row-973");
    let worker = add_session(&m, vcx, "row-973-worker", "worker", "/tmp/row-973");
    m.update(vcx, |m, cx| {
        let mut s = m.session_mut(worker).expect("worker");
        s.parent = Some(coord);
        s.title = "#944 Download media through the daemon with progress and cancel".into();
        s.model = Some("claude-opus-5-6".into());
        s.t.push_user("hello".into(), vec![]);
        drop(s);
        cx.notify();
    });
    sync_mirror_of(&m, vcx, &["row-973-coord", "row-973-worker"]);
    settle(&m, vcx);
    for dark in [false, true] {
        appearance(vcx, dark);
        let title = vcx.debug_bounds(Box::leak(format!("srow-title-{worker}").into_boxed_str())).expect("the worker's title is drawn");
        let meta = vcx.debug_bounds(Box::leak(format!("srow-meta-{worker}").into_boxed_str())).expect("its second line is drawn");
        let column = vcx.debug_bounds("sb-footer").unwrap();
        let row = vcx.debug_bounds(Box::leak(format!("srow-{worker}").into_boxed_str())).expect("the row is drawn");
        let (above, below) = (title.top() - row.top(), row.bottom() - meta.bottom());
        assert!(above >= gpui::px(4.) && below >= gpui::px(4.), "dark={dark}: both lines are inside the row with air around them: {above:?} {below:?}");
        assert!((above - below).abs() <= gpui::px(2.), "dark={dark}: and centred: {above:?} {below:?}");
        assert!(meta.top() >= title.bottom(), "dark={dark}: the model and time are under the name: {title:?} {meta:?}");
        assert!(title.size.width > column.size.width * 0.65, "dark={dark}: the name has most of the column: {title:?} in {column:?}");
    }
}
