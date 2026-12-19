//! Card #708: the plugin bands, the title bar, the progress chip and the popovers become `impl Ui` in moe-ui. Each test here was written
//! against the shell's own `view/{bands,chrome,progress_chip,popovers}.rs` and stays green after they move: the same selectors draw in the
//! light and the dark theme, and the same clicks change the same state.

use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use moe_core::notice::{Color, Notification, Progress};

use super::{add_session, moe, settle};
use crate::app::Moe;
use crate::app::exits::Pop;

const CWD: &str = "/tmp/c708-chrome";

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn frames(vcx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        frame(vcx);
    }
}

fn appearance(vcx: &mut VisualTestContext, dark: bool) {
    vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
    frames(vcx, 3);
}

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let at = vcx.debug_bounds(sel.to_string().leak()).unwrap_or_else(|| panic!("{sel} drew nothing")).center();
    vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    vcx.simulate_click(at, gpui::Modifiers::none());
    frames(vcx, 2);
}

fn drawn(vcx: &mut VisualTestContext, sel: &str) -> bool {
    vcx.debug_bounds(sel.to_string().leak()).is_some()
}

fn with_session(cx: &mut TestAppContext) -> (Entity<Moe>, &mut VisualTestContext, u64) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "c708", "chat", CWD);
    m.update(vcx, |m, _| m.with_host(move |h| h.current = Some(id)));
    settle(&m, vcx);
    frames(vcx, 4);
    (m, vcx, id)
}

fn busy(title: &str, fraction: Option<f64>) -> Notification {
    let progress = fraction.map_or(Progress::Indeterminate, Progress::Fraction);
    Notification { title: title.into(), body: Some("body".into()), color: Color::Accent, progress, sticky: true, buttons: vec![] }
}

fn set_toasts(m: &Entity<Moe>, vcx: &mut VisualTestContext, ids: &[&str]) {
    m.update(vcx, |m, cx| {
        m.toasts = crate::toast::Toasts::default();
        for id in ids {
            m.toasts.set("scm", id, busy(&format!("CI on {id}"), Some(0.5)), 0);
        }
        cx.notify();
    });
    frames(vcx, 3);
}

fn pop_open(m: &Entity<Moe>, vcx: &mut VisualTestContext, p: Pop) -> bool {
    m.update(vcx, |m, _| m.pop_state(p).0)
}

#[gpui::test]
fn the_title_bar_draws_its_parts_in_both_themes_with_the_same_geometry(cx: &mut TestAppContext) {
    let (_m, vcx, _) = with_session(cx);
    let sels = ["tb-wrap", "tb-row", "tb-mid", "tb-title", "toggle-sidebar", "tb-back", "tb-fwd", "tb-activity", "tb-panes"];
    let rects = |vcx: &mut VisualTestContext| sels.map(|s| (s, vcx.debug_bounds(s)));
    appearance(vcx, false);
    let light = rects(vcx);
    for (s, b) in light {
        assert!(b.is_some(), "{s} is drawn in light");
    }
    appearance(vcx, true);
    assert_eq!(light, rects(vcx), "light and dark lay the bar out the same");
    let (bar, row) = (vcx.debug_bounds("tb-wrap").unwrap(), vcx.debug_bounds("tb-row").unwrap());
    assert!(row.size.height <= bar.size.height, "the row sits in the bar: {bar:?} {row:?}");
}

#[gpui::test]
fn the_title_bar_buttons_toggle_the_inspector_and_the_side_area(cx: &mut TestAppContext) {
    let (m, vcx, _) = with_session(cx);
    for dark in [false, true] {
        appearance(vcx, dark);
        let was = m.update(vcx, |m, _| m.inspector_open);
        click(vcx, "tb-activity");
        assert_eq!(m.update(vcx, |m, _| m.inspector_open), !was, "dark={dark}: the activity button toggles the inspector");
        click(vcx, "tb-activity");
        assert_eq!(m.update(vcx, |m, _| m.inspector_open), was);
        let was = m.update(vcx, |m, _| m.sidebar_open);
        click(vcx, "toggle-sidebar");
        assert_eq!(m.update(vcx, |m, _| m.sidebar_open), !was, "dark={dark}: the sidebar button toggles the sidebar");
        click(vcx, "toggle-sidebar");
    }
}

#[gpui::test]
fn the_progress_chip_opens_a_list_and_goes_when_nothing_is_left_in_both_themes(cx: &mut TestAppContext) {
    let (m, vcx, _) = with_session(cx);
    for dark in [false, true] {
        appearance(vcx, dark);
        m.update(vcx, |m, cx| m.pop_set(Pop::Progress, false, cx));
        frames(vcx, 20);
        set_toasts(&m, vcx, &[]);
        assert!(!drawn(vcx, "tb-progress"), "dark={dark}: nothing in progress, no chip");
        set_toasts(&m, vcx, &["a", "b"]);
        assert!(drawn(vcx, "tb-progress"), "dark={dark}: a chip");
        assert!(!drawn(vcx, "tb-progress-list"));
        click(vcx, "tb-progress");
        assert!(pop_open(&m, vcx, Pop::Progress), "dark={dark}: the click asked the popover open");
        assert!(drawn(vcx, "tb-progress-list"), "dark={dark}: the list is drawn");
        // The × of a row is covered by the list's own keyboard test (`progress_chip::tests`), which moves with it.
        m.update(vcx, |m, cx| {
            m.toasts.dismiss("scm", "a");
            m.toasts.dismiss("scm", "b");
            cx.notify();
        });
        frames(vcx, 20);
        assert!(!drawn(vcx, "tb-progress"), "dark={dark}: no chip once nothing is left");
    }
}

#[gpui::test]
fn the_slow_io_chip_and_its_popover_follow_the_pop_state(cx: &mut TestAppContext) {
    let (m, vcx, _) = with_session(cx);
    for dark in [false, true] {
        appearance(vcx, dark);
        m.update(vcx, |m, cx| {
            m.io_slow = true;
            m.pop_set(Pop::SlowIo, false, cx);
        });
        frames(vcx, 3);
        assert!(!drawn(vcx, "tb-slow-io-list"), "dark={dark}: closed at first");
        m.update(vcx, |m, cx| m.pop_set(Pop::SlowIo, true, cx));
        // The toast tick re-reads the real I/O stats (quiet in a test) and may clear the flag between two frames when the machine is loaded;
        // the test owns the flag, so it puts it back before each frame.
        // A loaded machine can still clear it between the write and the frame: try a few more times before calling it a failure.
        for _ in 0..30 {
            m.update(vcx, |m, _| m.io_slow = true);
            frame(vcx);
            if drawn(vcx, "tb-slow-io-list") {
                break;
            }
        }
        assert!(drawn(vcx, "tb-slow-io-list"), "dark={dark}: open when asked");
        m.update(vcx, |m, cx| {
            m.pop_set(Pop::SlowIo, false, cx);
            m.io_slow = false;
        });
        frames(vcx, 20);
        assert!(!drawn(vcx, "tb-slow-io-list"), "dark={dark}: gone after the exit");
    }
}

#[gpui::test]
fn the_orchestrator_switch_shows_on_a_board(cx: &mut TestAppContext) {
    let (m, vcx, _) = with_session(cx);
    let proj = std::path::PathBuf::from(CWD);
    m.update(vcx, |m, cx| m.open_board(proj.clone(), cx));
    settle(&m, vcx);
    frames(vcx, 4);
    for dark in [false, true] {
        appearance(vcx, dark);
        assert!(drawn(vcx, "sw-orch") && drawn(vcx, "sw-board"), "dark={dark}: the switch is drawn on a board");
        assert!(m.update(vcx, |m, _| m.board.is_some()));
    }
}

fn put_band(m: &Entity<Moe>, vcx: &mut VisualTestContext, id: &str) {
    use moe_plugins::wit_ui::{Band, Button, Chip, Metric, Notice};
    let band = Band {
        chips: vec![Chip { label: "one".into(), on: true, action: "a1".into() }, Chip { label: "two".into(), on: false, action: "a2".into() }],
        buttons: vec![Button { label: "go".into(), action: "go".into() }],
        metrics: vec![Metric { label: "cpu".into(), value: "3%".into(), sub: Some("idle".into()) }],
        notice: Some(Notice { text: "heads up".into(), buttons: vec![Button { label: "ok".into(), action: "ok".into() }] }),
    };
    m.update(vcx, |m, cx| {
        m.door_plugin_shared().lock().unwrap().bands.insert(("stats".into(), id.into()), band);
        cx.notify();
    });
    frames(vcx, 6);
}

#[gpui::test]
fn a_plugin_band_draws_its_chips_buttons_and_notice_in_both_themes(cx: &mut TestAppContext) {
    let (m, vcx, _) = with_session(cx);
    put_band(&m, vcx, "main");
    for dark in [false, true] {
        appearance(vcx, dark);
        // Card #732 took the band apart: the mode that is on and the numbers are pieces of the composer's chin, the other modes
        // and the buttons are the title bar's menu, and only the notice is a line under the chin.
        for sel in ["band-stats-main", "stats-main-chip-0", "stats-main-fact-0", "stats-main-n-0", "chin-status", "tb-status"] {
            assert!(drawn(vcx, sel), "dark={dark}: {sel} is drawn");
        }
        for sel in ["stats-main-chip-1", "stats-main-btn-0"] {
            assert!(!drawn(vcx, sel), "dark={dark}: {sel} is in the title bar's menu, not on screen");
        }
        let (band, chin) = (vcx.debug_bounds("band-stats-main").unwrap(), vcx.debug_bounds("composer-chin").expect("the composer's chin"));
        assert!(band.top() >= chin.bottom() - gpui::px(1.), "the notice sits under the composer's chin: {band:?} {chin:?}");
        assert!(band.bottom() <= vcx.update(|w, _| w.viewport_size().height), "and inside the window: {band:?}");
        assert!(band.size.height <= moe_ui::theme::z(moe_ui::scale::LEAD_MD) + gpui::px(3.), "one line tall: {:?}", band.size.height);
        let (status, model) = (vcx.debug_bounds("chin-status").unwrap(), vcx.debug_bounds("composer-model").unwrap());
        assert!(status.top() >= chin.top() && status.bottom() <= chin.bottom() && status.right() <= model.left() + gpui::px(1.), "the numbers are in the chin, before the model: {status:?} {model:?}");
        let (fact, chip) = (vcx.debug_bounds("stats-main-fact-0").unwrap(), vcx.debug_bounds("stats-main-chip-0").unwrap());
        assert!(fact.left() >= chip.right() + gpui::px(4.), "each piece is its own element with room between: {chip:?} {fact:?}");
        let (menu, activity) = (vcx.debug_bounds("tb-status").unwrap(), vcx.debug_bounds("tb-activity").unwrap());
        assert!(menu.right() <= activity.left() + gpui::px(1.) && (menu.size.height - activity.size.height).abs() <= gpui::px(4.), "the actions are an icon like its neighbours: {menu:?} {activity:?}");
        click(vcx, "stats-main-chip-0");
        click(vcx, "stats-main-n-0");
    }
    m.update(vcx, |m, cx| {
        m.door_plugin_shared().lock().unwrap().bands.clear();
        cx.notify();
    });
    frames(vcx, 3);
    assert!(!drawn(vcx, "band-stats-main") && !drawn(vcx, "chin-status") && !drawn(vcx, "tb-status"), "nothing once the plugin drops it");
}

#[gpui::test]
fn plugin_views_get_a_title_bar_button_that_marks_the_open_view(cx: &mut TestAppContext) {
    use moe_plugins::wit_ui::View;
    let (m, vcx, _) = with_session(cx);
    m.update(vcx, |m, cx| {
        let v = View { title: "Deploys".into(), subtitle: None, icon: Some("globe-simple".into()), badge: None, header_actions: vec![], sections: vec![] };
        m.door_plugin_shared().lock().unwrap().views.insert(("ops".into(), "deploys".into()), v);
        cx.notify();
    });
    frames(vcx, 4);
    for dark in [false, true] {
        appearance(vcx, dark);
        assert!(drawn(vcx, "tb-pl-ops-deploys"), "dark={dark}: the view has its button");
    }
}

#[gpui::test]
fn the_agent_band_draws_the_engine_tree_and_leaves_with_it(cx: &mut TestAppContext) {
    let (m, vcx, id) = with_session(cx);
    let tree = serde_json::json!({"type": "Box", "props": {"flexDirection": "row"}, "children": [{"type": "Text", "props": {}, "children": ["heads up"]}]});
    m.update(vcx, |m, cx| {
        let update = serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "plugin_ui", "tree": tree}});
        m.session_mut(id).unwrap().t.apply(&update);
        cx.notify();
    });
    frames(vcx, 6);
    for dark in [false, true] {
        appearance(vcx, dark);
        assert!(drawn(vcx, "agent-band"), "dark={dark}: the engine's band is drawn");
    }
}

fn card_title_session(m: &Entity<Moe>, vcx: &mut VisualTestContext, id: u64) {
    m.update(vcx, |m, cx| {
        m.session_mut(id).unwrap().title = "#4242 Fix the thing".into();
        cx.notify();
    });
    frames(vcx, 3);
}

#[gpui::test]
fn the_title_of_a_card_session_is_drawn_and_a_double_click_renames_it(cx: &mut TestAppContext) {
    let (m, vcx, id) = with_session(cx);
    card_title_session(&m, vcx, id);
    for dark in [false, true] {
        appearance(vcx, dark);
        assert!(drawn(vcx, "tb-title"), "dark={dark}: the title");
    }
    let at = vcx.debug_bounds("tb-title").unwrap().center();
    vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    for n in [1, 2] {
        vcx.simulate_event(gpui::MouseDownEvent { position: at, modifiers: gpui::Modifiers::none(), button: gpui::MouseButton::Left, click_count: n, first_mouse: false });
        vcx.simulate_event(gpui::MouseUpEvent { position: at, modifiers: gpui::Modifiers::none(), button: gpui::MouseButton::Left, click_count: n });
    }
    frames(vcx, 3);
    assert!(m.update(vcx, |m, _| m.renaming.is_some()), "a double click starts the rename");
}

// ---- The progress chip's own tests, moved from `view/progress_chip.rs` with it (card #708, 2). Assertions unchanged. ----

mod progress_chip {
    use gpui::{Context, Entity, IntoElement, Render, TestAppContext, VisualTestContext, Window, div, prelude::*, px, size};
    use moe_core::notice::{Color, Notification, Progress};
    use moe_ui::progress_chip::ProgressList;
    use moe_ui::theme::Pal;

    use crate::app::Moe;
    use crate::app::characterization::moe;

    fn busy(title: &str) -> Notification {
        Notification { title: title.into(), body: Some("body".into()), color: Color::Accent, progress: Progress::Indeterminate, sticky: true, buttons: vec![] }
    }

    fn set(m: &Entity<Moe>, vcx: &mut VisualTestContext, ids: &[&str]) {
        m.update(vcx, |m, cx| {
            m.toasts = crate::toast::Toasts::default();
            for id in ids {
                m.toasts.set("scm", id, busy(&format!("CI running on {id}")), 0);
            }
            cx.notify();
        });
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn the_bar_shows_nothing_for_zero_one_item_for_one_and_a_counter_for_three(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        set(&m, vcx, &[]);
        assert!(vcx.debug_bounds("tb-progress").is_none(), "no chip with nothing in progress");
        set(&m, vcx, &["a"]);
        let one = vcx.debug_bounds("tb-progress").expect("one item draws a chip");
        set(&m, vcx, &["a", "b", "c"]);
        let three = vcx.debug_bounds("tb-progress").expect("three items draw one chip");
        assert!(three.size.height <= one.size.height + px(1.), "still one compact row: {one:?} {three:?}");
        // The toast stack has nothing for them.
        assert!(m.read_with(vcx, |m, _| m.toasts.visible().0.is_empty()));
    }

    #[gpui::test]
    fn a_narrow_window_keeps_only_the_icon_and_the_count_in_both_themes(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        for dark in [false, true] {
            vcx.update(|_, cx| {
                let mode = if dark { gpui::component::ThemeMode::Dark } else { gpui::component::ThemeMode::Light };
                gpui::component::Theme::change(mode, None, cx);
            });
            set(&m, vcx, &["a"]);
            vcx.simulate_resize(size(px(1200.), px(700.)));
            vcx.run_until_parked();
            let wide = vcx.debug_bounds("tb-progress").expect("wide chip");
            vcx.simulate_resize(size(px(500.), px(700.)));
            vcx.run_until_parked();
            let narrow = vcx.debug_bounds("tb-progress").expect("narrow chip");
            assert!(narrow.size.width < wide.size.width, "dark={dark}: the title text is gone when narrow: {wide:?} {narrow:?}");
            set(&m, vcx, &["a", "b", "c"]);
            let counted = vcx.debug_bounds("tb-progress").expect("narrow counter");
            assert!(counted.size.width < px(120.), "dark={dark}: icon and count only: {counted:?}");
        }
    }

    /// Just the chip in a window of its own, so the only tab stop is the chip's button.
    struct Harness(Entity<Moe>);

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let m = self.0.clone();
            div().children(m.read(cx).ui.progress_chip(m.read(cx), &m, false, None, &Pal::of(cx)))
        }
    }

    #[gpui::test]
    fn the_popover_lists_every_item_and_opens_from_the_keyboard(cx: &mut TestAppContext) {
        let m = {
            let (m, vcx) = moe(cx);
            set(&m, vcx, &["a", "b"]);
            m
        };
        let (_, vcx) = cx.add_window_view(|_, _| Harness(m.clone()));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("tb-progress-list").is_none(), "closed at first");
        // Tab onto the chip's button and press Enter: no pointer involved.
        vcx.update(gpui::Window::focus_next);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("tb-progress-list").is_some(), "Enter on the focused chip opens the list");
    }

    /// The list on its own, so its close buttons are the only tab stops: Tab onto one, Enter dismisses that row.
    #[gpui::test]
    fn a_rows_close_button_dismisses_it_from_the_keyboard(cx: &mut TestAppContext) {
        let m = {
            let (m, vcx) = moe(cx);
            set(&m, vcx, &["a", "b"]);
            m
        };
        let (_, vcx) = cx.add_window_view(|_, _| ProgressList { shell: m.clone() });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("tb-progress-list").is_some());
        let enter = |vcx: &mut VisualTestContext| {
            let keystroke = gpui::Keystroke::parse("enter").unwrap();
            vcx.simulate_event(gpui::KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
            vcx.simulate_event(gpui::KeyUpEvent { keystroke });
            vcx.run_until_parked();
        };
        vcx.update(gpui::Window::focus_next);
        vcx.run_until_parked();
        enter(vcx);
        assert_eq!(m.read_with(vcx, |m, _| m.toasts.bar_items().len()), 1, "Enter on a close button dismisses its row");
        vcx.update(gpui::Window::focus_next);
        vcx.run_until_parked();
        enter(vcx);
        assert_eq!(m.read_with(vcx, |m, _| m.toasts.bar_items().len()), 0, "and the next one too");
    }
}

/// Card #732: a toast is compact. With a body and an action it is two lines at most, the action sits on the title's line, and it
/// is the same in both themes.
#[gpui::test]
fn a_toast_is_two_lines_at_most_with_its_action_on_the_title_line(cx: &mut TestAppContext) {
    use moe_core::notice::Button;
    let (m, vcx, _) = with_session(cx);
    m.update(vcx, |m, cx| {
        m.toasts = crate::toast::Toasts::default();
        let long = "O passo de teste falhou no commit mais recente e o log tem muitas linhas que não cabem aqui. ".repeat(4);
        let failed = Notification { title: "CI falhou em main".into(), body: Some(long), color: Color::Red, progress: Progress::None, sticky: true, buttons: vec![Button { label: "Ver".into(), action: "open".into() }] };
        m.toasts.set("scm", "ci", failed, 0);
        m.toasts.set(crate::toast::APP, "one", Notification { title: "Card integrado".into(), body: None, color: Color::Accent, progress: Progress::None, sticky: true, buttons: vec![] }, 0);
        cx.notify();
    });
    frames(vcx, 4);
    let max = moe_ui::theme::z(moe_ui::toast::TOAST_MAX_H) + gpui::px(2.);
    let mut seen = Vec::new();
    for dark in [false, true] {
        appearance(vcx, dark);
        let (two, one) = (vcx.debug_bounds("toast-ci").expect("the toast"), vcx.debug_bounds("toast-one").expect("the app's toast"));
        assert!(two.size.height <= max, "dark={dark}: two lines at most, got {:?} (max {max:?})", two.size.height);
        assert!(one.size.height < two.size.height, "dark={dark}: a title alone is one line: {:?} vs {:?}", one.size.height, two.size.height);
        let (line, action, close) = (vcx.debug_bounds("toast-line-ci").unwrap(), vcx.debug_bounds("toast-b0-ci").expect("the action"), vcx.debug_bounds("toast-x-ci").unwrap());
        assert!(action.top() >= line.top() && action.bottom() <= line.bottom(), "dark={dark}: the action is on the title's line: {action:?} {line:?}");
        assert!(action.right() <= close.left() + gpui::px(1.) && close.right() <= two.right(), "dark={dark}: then the close button, inside the toast");
        seen.push((two.size, one.size, action.size));
    }
    assert_eq!(seen[0], seen[1], "light and dark lay the toast out the same");
}

/// Card #732: with the sidebar open, the left group of the bar (sidebar, back, forward, Chat | Code) ends inside the sidebar's
/// width, the switch at its right end with room before the divider.
#[gpui::test]
fn the_left_group_of_the_bar_fits_the_sidebar(cx: &mut TestAppContext) {
    let (m, vcx, _) = with_session(cx);
    m.update(vcx, |m, cx| {
        m.sidebar_open = true;
        cx.notify();
    });
    frames(vcx, 4);
    let left = vcx.debug_bounds("tb-left").expect("the left group");
    let edge = moe_ui::theme::z(moe_ui::chrome::SIDEBAR_W);
    assert!((left.right() - edge).abs() <= gpui::px(1.5), "the group ends at the sidebar's edge: {left:?} vs {edge:?}");
    for sel in ["toggle-sidebar", "tb-back", "tb-fwd"] {
        let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drew nothing"));
        assert!(b.left() >= left.left() && b.right() <= left.right(), "{sel} is inside the group: {b:?} {left:?}");
    }
    if let Some(tabs) = vcx.debug_bounds("sb-tabs") {
        assert!(tabs.right() <= left.right() - gpui::px(4.), "the switch keeps room before the divider: {tabs:?} {left:?}");
        assert!(tabs.left() >= vcx.debug_bounds("tb-fwd").unwrap().right(), "and does not overlap the arrows: {tabs:?}");
    }
}
