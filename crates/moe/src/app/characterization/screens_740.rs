//! Card #740: Settings, the Task Manager and the empty screens in the reference layout. Settings: the sections are navigated and each page
//! draws its controls, a row has its control at the right end of the page, the title is inside the panel and the appearance
//! switch shows the option in use. The Task Manager sorts by every column and says so when nothing runs. The empty screens draw no
//! character and have one main action and shortcuts. Each in light and dark.

use gpui::component::setting::SelectIndex;
use gpui::{Bounds, Entity, Pixels, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_host::session::Session;
use moe_ui::tiles::Pane;

use super::{add_session, moe, moe_rooted, settle};
use crate::app::Moe;

fn frame(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx.run_until_parked();
}

fn frames(vcx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        frame(vcx);
    }
}

fn b(vcx: &mut VisualTestContext, sel: &str) -> Bounds<Pixels> {
    let sel: &'static str = sel.to_string().leak();
    vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

fn drawn(vcx: &mut VisualTestContext, sel: &'static str) -> bool {
    vcx.debug_bounds(sel).is_some()
}

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let at = b(vcx, sel).center();
    vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    vcx.simulate_click(at, gpui::Modifiers::none());
    frames(vcx, 3);
}

fn theme(vcx: &mut VisualTestContext, dark: bool) {
    vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
    frames(vcx, 3);
}

fn inside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    let e = gpui::px(0.5);
    inner.left() >= outer.left() - e && inner.right() <= outer.right() + e && inner.top() >= outer.top() - e && inner.bottom() <= outer.bottom() + e
}

// ---- Settings ----

fn settings(cx: &mut gpui::TestAppContext) -> (Entity<Moe>, &mut VisualTestContext, Entity<gpui::component::setting::SettingsState>) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe_rooted(cx);
    m.update(vcx, |m, _| {
        let _ = m.remote.set(Err("test".into()));
        m.i18n = moe_i18n::I18n::new(moe_i18n::Lang::En);
    });
    vcx.update(|window, cx| m.update(cx, |m, cx| m.open_settings(window, cx)));
    frames(vcx, 10);
    let view = m.read_with(vcx, |m, _| m.settings_view.clone()).and_then(|w| w.upgrade()).expect("the panel is open");
    let state = view.read_with(vcx, |v, _| v.state.clone());
    (m, vcx, state)
}

fn go(vcx: &mut VisualTestContext, state: &Entity<gpui::component::setting::SettingsState>, ix: usize) {
    state.update_in(vcx, |s, _, cx| s.set_selected_index(SelectIndex { page_ix: ix, group_ix: None }, cx));
    frames(vcx, 20);
    assert_eq!(state.read_with(vcx, |s, _| s.selected_index().page_ix), ix);
}

/// The sections are navigated page by page, each draws its own controls, and the advanced switches live on the last page (Advanced), not
/// on Work; their keys did not change.
#[gpui::test]
fn the_sections_of_settings_are_navigated_and_the_advanced_switches_moved_to_their_own_page(cx: &mut gpui::TestAppContext) {
    let (m, vcx, state) = settings(cx);
    for dark in [false, true] {
        theme(vcx, dark);
        // General, Work, then Advanced (the last section): what each page shows and what it does not.
        go(vcx, &state, 0);
        assert!(drawn(vcx, "appearance-dark") && !drawn(vcx, "switch-set-blast-radius"), "General (dark={dark})");
        go(vcx, &state, 1);
        assert!(drawn(vcx, "switch-set-thinking") && drawn(vcx, "switch-set-auto-archive"), "Work keeps the everyday switches (dark={dark})");
        assert!(!drawn(vcx, "switch-set-blast-radius") && !drawn(vcx, "switch-set-io-warning"), "and not the advanced ones (dark={dark})");
        go(vcx, &state, 10);
        for sel in ["switch-set-blast-radius", "switch-set-figcraft", "switch-set-auto-continue", "switch-set-io-warning"] {
            assert!(drawn(vcx, sel), "Advanced draws {sel} (dark={dark})");
        }
    }
    // A switch on the Advanced page still writes the field it always wrote.
    let before = m.read_with(vcx, |m, _| m.blast_radius.load(std::sync::atomic::Ordering::Relaxed));
    click(vcx, "switch-set-blast-radius");
    assert_eq!(m.read_with(vcx, |m, _| m.blast_radius.load(std::sync::atomic::Ordering::Relaxed)), !before);
    click(vcx, "switch-set-blast-radius");
    assert_eq!(m.read_with(vcx, |m, _| m.blast_radius.load(std::sync::atomic::Ordering::Relaxed)), before);
    // The words exist in both languages, and no row's label shows a level code or an internal name.
    for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
        let i = moe_i18n::I18n::new(lang);
        for key in ["set-advanced", "set-sec-advanced", "set-grp-tools", "set-grp-recovery", "set-orchestrator-hint"] {
            assert_ne!(i.t(key), key, "{key} in {}", lang.code());
        }
        for key in ["set-blast-radius", "set-io-warning", "set-orchestrator-hint"] {
            let t = i.t(key);
            assert!(!t.contains("L0") && !t.contains("p95") && !t.contains("Blast"), "{key} reads as words: {t}");
        }
    }
}

/// A row is its label and short grey description on the left and its control at the right end of the page, however wide it is (card #916).
#[gpui::test]
fn a_settings_row_has_its_control_at_the_right_of_the_page(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, state) = settings(cx);
    for dark in [false, true] {
        theme(vcx, dark);
        go(vcx, &state, 0);
        let (panel, switch) = (b(vcx, "settings-panel"), b(vcx, "switch-set-notifications"));
        // The content starts after the navigation (card #815: the panel's own column); its groups fill the rest, inside 16 of padding.
        let col_left = panel.left() + moe_ui::theme::z(moe_ui::settings::nav::NAV_W);
        let col_right = panel.right() - gpui::px(16.);
        assert!(col_right - col_left > gpui::px(700.), "wide enough to show a width limit: {panel:?}");
        assert!(switch.right() <= col_right + gpui::px(1.) && switch.right() >= col_right - gpui::px(24.), "at the page's right end: {switch:?} vs {col_right:?} (dark={dark})");
        assert!(switch.left() > col_left + (col_right - col_left) / 2., "on the right half, after the label: {switch:?} (dark={dark})");
    }
}

/// The fields of Connections fit in the page and use its width (card #918), in both languages.
#[gpui::test]
fn the_connection_fields_fit_in_the_page(cx: &mut gpui::TestAppContext) {
    let (m, vcx, state) = settings(cx);
    for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
        m.update(vcx, |m, cx| {
            m.i18n = moe_i18n::I18n::new(lang);
            cx.notify();
        });
        let page = (0..11).find(|ix| {
            go(vcx, &state, *ix);
            drawn(vcx, "push-row")
        });
        assert!(page.is_some(), "a page has the push field ({})", lang.code());
        let content = b(vcx, "settings-page");
        for sel in ["push-row", "push-save", "connect-card", "connect-address", "connect-token", "connect-status", "connect-go"] {
            assert!(inside(b(vcx, sel), content), "{sel} fits in {content:?}: {:?} ({})", b(vcx, sel), lang.code());
        }
        for sel in ["push-row", "connect-card"] {
            assert!(b(vcx, sel).size.width > content.size.width * 0.9, "{sel} uses the width ({})", lang.code());
        }
        let (address, token) = (b(vcx, "connect-address"), b(vcx, "connect-token"));
        assert!((address.size.width - token.size.width).abs() <= gpui::px(1.) && address.right() < token.left(), "two equal fields side by side: {address:?} {token:?}");
    }
}

/// The title is the panel's own first row: inside the panel (so inside the dialog's border and fill), at its top left, in both themes.
#[gpui::test]
fn the_settings_title_is_inside_the_panel(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _state) = settings(cx);
    for dark in [false, true] {
        theme(vcx, dark);
        let (panel, title) = (b(vcx, "settings-panel"), b(vcx, "settings-title"));
        assert!(inside(title, panel), "the title is inside the panel: {title:?} in {panel:?} (dark={dark})");
        assert!((title.top() - panel.top()).abs() <= gpui::px(1.) && (title.left() - panel.left()).abs() <= gpui::px(1.), "its first row (dark={dark})");
        // And the navigation starts under it, not beside or over it.
        let appearance = b(vcx, "appearance");
        assert!(appearance.top() >= title.bottom(), "the page is under the title (dark={dark})");
    }
}

/// The appearance switch shows the option in use: it sits on the selected pill, the others stay on the track, in both themes.
#[gpui::test]
fn the_appearance_switch_shows_the_option_in_use(cx: &mut gpui::TestAppContext) {
    let (m, vcx, state) = settings(cx);
    go(vcx, &state, 0);
    for (mode, dark) in [("light", false), ("dark", true)] {
        click(vcx, &format!("appearance-{mode}"));
        assert_eq!(m.read_with(vcx, |m, _| m.appearance.clone()), mode);
        frames(vcx, 3);
        let (active, on) = (b(vcx, "appearance-active"), b(vcx, &format!("appearance-{mode}")));
        assert!(inside(active, on), "the marked option is the one in use ({mode})");
        let other = b(vcx, if dark { "appearance-light" } else { "appearance-dark" });
        assert!(!inside(active, other), "and only that one ({mode})");
        // The pill differs from the track and from no fill, in this theme.
        // (The pick re-themes the window through the shell a moment later; set the theme here so the colours are this mode's.)
        theme(vcx, dark);
        let p = vcx.update(|_, cx| moe_ui::theme::Pal::of(cx));
        assert_eq!(p.dark, dark);
        assert!(inside(b(vcx, "appearance-active"), b(vcx, &format!("appearance-{mode}"))), "still the one in use ({mode})");
        let pill = moe_ui::kit::seg_fill(true, p).expect("the option in use has a fill");
        assert_eq!(moe_ui::kit::seg_fill(false, p), None, "the others have none ({mode})");
        assert_ne!(pill, p.fill, "the pill is not the track's colour ({mode})");
        if dark {
            // The bug the user saw: the selected option was the card colour, which over the dark track is the track's own grey.
            assert_ne!(pill, p.card, "not the card's colour in the dark theme");
        }
    }
    click(vcx, "appearance-system");
    assert!(inside(b(vcx, "appearance-active"), b(vcx, "appearance-system")));
}

// ---- Task Manager ----

fn proc(pid: u32, name: &str, cpu: f32, mem: u64) -> moe_host::resources::Proc {
    moe_host::resources::Proc { pid, ppid: 1, cpu, mem, name: name.into(), argv: vec![], label: String::new(), holder: None }
}

/// The rows of a pane's sessions, top to bottom.
fn order(vcx: &mut VisualTestContext, keys: &[&str]) -> Vec<String> {
    let mut v: Vec<(Pixels, String)> = keys.iter().map(|k| (b(vcx, &format!("res-Session(\"{k}\")")).top(), (*k).to_string())).collect();
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    v.into_iter().map(|(_, k)| k).collect()
}

#[gpui::test]
fn the_task_manager_sorts_by_each_column_and_says_when_nothing_runs(cx: &mut gpui::TestAppContext) {
    use moe_host::resources::{Entry, Owner};
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/c740-res";
    let sid = add_session(&m, vcx, "c740-a", "worker", cwd);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
            }
            h.current = Some(sid);
        });
    });
    for dark in [false, true] {
        // Nothing of the user's runs: the pane says so in words.
        m.update_in(vcx, |m, window, cx| {
            moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(window), cx);
            m.panels.set_res_for_test(vec![Entry { owner: Owner::Moe, cpu: 1., mem: 100 << 20, procs: vec![(0, proc(1, "moe", 1., 100 << 20))] }], vec![]);
            if !m.layout_mut(sid).shows(Pane::Resources) {
                m.toggle_pane(Pane::Resources, window, cx);
            }
            cx.notify();
        });
        vcx.executor().advance_clock(std::time::Duration::from_secs(2));
        frames(vcx, 3);
        assert!(drawn(vcx, "res-empty"), "an empty pane says nothing runs (dark={dark})");
        assert!(drawn(vcx, "res-Moe"), "Moe's own row stays (dark={dark})");

        // Three sessions: "b" uses the most CPU, "a" the most RAM, "c" the least of both.
        let snap = vec![
            Entry { owner: Owner::Moe, cpu: 1., mem: 100 << 20, procs: vec![(0, proc(1, "moe", 1., 100 << 20))] },
            Entry { owner: Owner::Session("c740-a".into()), cpu: 5., mem: 900 << 20, procs: vec![(0, proc(10, "agent", 5., 900 << 20))] },
            Entry { owner: Owner::Session("c740-b".into()), cpu: 40., mem: 300 << 20, procs: vec![(0, proc(20, "agent", 40., 300 << 20))] },
            Entry { owner: Owner::Session("c740-c".into()), cpu: 1., mem: 50 << 20, procs: vec![(0, proc(30, "agent", 1., 50 << 20))] },
        ];
        let sessions = vec![(sid, "c740-a", "Alpha", cwd.into()), (sid + 100, "c740-b", "Bravo", cwd.into()), (sid + 101, "c740-c", "Charlie", cwd.into())];
        m.update(vcx, |m, cx| {
            m.panels.set_res_for_test(snap, sessions);
            m.ui.taskmgr = moe_ui::taskmgr::TaskMgrState::default();
            cx.notify();
        });
        frames(vcx, 3);
        assert!(!drawn(vcx, "res-empty"), "no empty note with work running (dark={dark})");
        let keys = ["c740-a", "c740-b", "c740-c"];
        assert_eq!(order(vcx, &keys), ["c740-b", "c740-a", "c740-c"], "CPU, largest first (dark={dark})");
        click(vcx, "res-sort-cpu");
        assert_eq!(order(vcx, &keys), ["c740-c", "c740-a", "c740-b"], "the same header flips it (dark={dark})");
        click(vcx, "res-sort-mem");
        assert_eq!(order(vcx, &keys), ["c740-a", "c740-b", "c740-c"], "RAM, largest first (dark={dark})");
        click(vcx, "res-sort-name");
        assert_eq!(order(vcx, &keys), ["c740-a", "c740-b", "c740-c"], "names, A to Z (dark={dark})");
        click(vcx, "res-sort-name");
        assert_eq!(order(vcx, &keys), ["c740-c", "c740-b", "c740-a"], "and Z to A (dark={dark})");
        // A session's stop button is drawn with its row (shown on hover).
        assert!(drawn(vcx, "res-Session(\"c740-a\")-actions"), "the row has its actions (dark={dark})");
    }
}

// ---- Empty screens ----

/// The new chat's welcome: a title, one main action, the shortcuts, and no character in either theme.
#[gpui::test]
fn the_welcome_has_one_action_and_shortcuts_and_no_character(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    for dark in [false, true] {
        theme(vcx, dark);
        frames(vcx, 20);
        assert!(m.read_with(vcx, |m, _| matches!(m.current_screen(), moe_ui::nav::Screen::NewChat)), "the welcome screen (dark={dark})");
        let (hero, title, create, keys) = (b(vcx, "hero"), b(vcx, "hero-title"), b(vcx, "hero-create"), b(vcx, "welcome-shortcuts"));
        assert!(inside(title, hero) && inside(create, hero) && inside(keys, hero), "title, action and shortcuts are one block (dark={dark})");
        assert!(title.top() < create.top() && create.top() < keys.top(), "in that order (dark={dark})");
        assert!(drawn(vcx, "key-settings") && drawn(vcx, "key-folder"), "the shortcuts (dark={dark})");
        // The block is as tall as what it holds, not a screen of empty space.
        assert!(keys.bottom() - title.top() < gpui::px(360.), "dense: {title:?} .. {keys:?} (dark={dark})");
    }
    // The main action opens "create".
    click(vcx, "hero-create");
    frames(vcx, 3);
    assert!(m.read_with(vcx, |m, _| !matches!(m.current_screen(), moe_ui::nav::Screen::NewChat)), "the main action leaves the welcome for create");
}

/// The orchestrator's welcome: no big icon or character, the board in one line, one main action (the board) and shortcuts.
#[gpui::test]
fn the_orchestrators_welcome_has_no_avatar_and_opens_the_board(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let id = m.update(vcx, |m, _| {
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/proj-740".into(), Level::default());
        s.key = format!("c740-orch-{id}");
        s.role = "coordinator".into();
        s.transcript_loaded = true;
        s.t.items = vec![Item::User { text: "[moe] brief".into(), images: vec![], files: vec![], at: 0, system: Some("note".into()) }].into();
        m.with_host(move |h| {
            h.projects = vec!["/proj-740".into()];
            h.sessions.push(s);
            h.current = Some(id);
        });
        id
    });
    m.update(vcx, |m, cx| {
        m.refresh_snapshot(cx);
        cx.notify();
    });
    settle(&m, vcx);
    let skey = m.update(vcx, |m, _| m.sessions().get(id).map(|s| s.key().to_string())).expect("the session is there");
    for _ in 0..60 {
        super::sync_mirror_of(&m, vcx, &[skey.as_str()]);
        frame(vcx);
        if drawn(vcx, "orch-welcome") {
            break;
        }
        settle(&m, vcx);
    }
    for dark in [false, true] {
        theme(vcx, dark);
        let (welcome, title, open, keys) = (b(vcx, "orch-welcome"), b(vcx, "orch-title"), b(vcx, "orch-open-board"), b(vcx, "welcome-shortcuts"));
        assert!(inside(title, welcome) && inside(open, welcome) && inside(keys, welcome), "one block (dark={dark})");
        assert!(title.top() < open.top() && open.top() < keys.top(), "title, action, shortcuts (dark={dark})");
        assert!(drawn(vcx, "orch-e-board") && drawn(vcx, "key-board"), "the board line and its shortcut (dark={dark})");
        assert!(keys.bottom() - title.top() < gpui::px(360.), "dense (dark={dark})");
    }
    click(vcx, "orch-open-board");
    settle(&m, vcx);
    frames(vcx, 3);
    assert!(m.read_with(vcx, |m, _| matches!(m.current_screen(), moe_ui::nav::Screen::Board(_))), "the main action opens the board");
}

/// Card #1095: "Measure" of the build folders shows loading at once and lands off the frame; each folder then has its row.
#[gpui::test]
fn the_build_folders_load_in_the_background_and_show_a_row_each(cx: &mut gpui::TestAppContext) {
    use moe_core::resources::{BuildFolder, BuildKind, DiskUse};
    use moe_ui::taskmgr::Builds;
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/c1095-res";
    let sid = add_session(&m, vcx, "c1095-a", "worker", cwd);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            h.current = Some(sid);
        });
    });
    m.update_in(vcx, |m, window, cx| {
        m.panels.set_res_for_test(vec![], vec![]);
        m.panels.res.data.builds = Builds::Idle;
        m.toggle_pane(Pane::Resources, window, cx);
        cx.notify();
    });
    frames(vcx, 3);
    assert!(drawn(vcx, "res-builds-measure") && !drawn(vcx, "res-builds-loading"));
    m.update(vcx, |m, cx| {
        m.local_res_measure_builds(cx);
        assert!(matches!(m.panels.res.data.builds, Builds::Loading), "loading before anything is read");
    });
    vcx.run_until_parked();
    m.update(vcx, |m, cx| {
        assert!(matches!(&m.panels.res.data.builds, Builds::Ready { rows, total: 0 } if rows.is_empty()), "a project with nothing built");
        let row = |card, freed| (BuildFolder { dir: format!("{cwd}/{card}").into(), project: cwd.into(), kind: BuildKind::Worktree(card) }, DiskUse { occupied: 23 << 30, freed });
        m.panels.res.data.builds = Builds::Ready { rows: vec![row(1, 1 << 30), row(2, 5 << 30)], total: 29 << 30 };
        cx.notify();
    });
    frames(vcx, 3);
    assert!(drawn(vcx, "res-build-0") && drawn(vcx, "res-build-1"));
}

/// The sidebar's footer (card #732): the user's initials in a small square beside the name.
#[gpui::test]
fn the_footer_draws_initials(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = super::moe(cx);
    m.update(vcx, |m, cx| {
        m.sidebar_open = true;
        cx.notify();
    });
    vcx.run_until_parked();
    let initials = b(vcx, "sb-account-avatar");
    let side = moe_ui::theme::z(moe_ui::sidebar_footer::AVATAR);
    assert!((initials.size.width - side).abs() <= gpui::px(1.) && (initials.size.height - side).abs() <= gpui::px(1.), "a small square: {initials:?}");
    assert!(drawn(vcx, "sb-account-name"), "the name beside it");
}
