//! Card #703: the terminal, browser, task manager, plugin and layout panels become `impl Ui` in moe-ui, one at a time. Each test here was
//! written against the shell's own panel and stays green after it moves: the same selectors draw in the light and the dark theme, and
//! the same clicks and keys change the same state.

use std::time::{Duration, Instant};

use gpui::TestAppContext;
use moe_ui::tiles::Pane;

use super::{add_session, moe};

fn click(vcx: &mut gpui::VisualTestContext, sel: &'static str) {
    let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drew nothing")).center();
    // The mouse arrives first, so the element under it is hovered when the button goes down.
    vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    vcx.simulate_click(at, gpui::Modifiers::none());
}

#[gpui::test]
fn the_terminal_draws_in_light_and_dark_switches_tabs_and_types_into_the_shell(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/c703-term";
    std::fs::create_dir_all(cwd).unwrap();
    let sid = add_session(&m, vcx, "c703-term", "worker", cwd);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
            }
            h.current = Some(sid);
        });
    });
    for mode in ["light", "dark"] {
        m.update_in(vcx, |m, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            m.panels.terms.lock().close(|s, _| s == sid);
            if !m.layout_mut(sid).has(Pane::Terminal) {
                m.toggle_pane(Pane::Terminal, window, cx);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("term-area").is_some(), "{mode}: the terminal draws");
        assert_eq!(m.update(vcx, |m, _| m.panels.terms.lock().of.get(&sid).map(Vec::len)), Some(1), "{mode}: drawing opens the user's shell");
        assert!(vcx.debug_bounds("term-tab-1").is_none() && vcx.debug_bounds("term-tab-2").is_none(), "{mode}: one tab shows no strip");
        // A second tab (the agent's) shows the strip; the user's stays on screen.
        let (first, second) = m.update(vcx, |m, cx| {
            let first = m.panels.terms.lock().shown[&sid];
            let second = m.open_term_tab(sid, std::path::Path::new(cwd), Some("agent".into()), true, 30, 110).expect("second tab");
            cx.notify();
            (first, second)
        });
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| m.panels.terms.lock().shown[&sid]), first, "{mode}: the agent's tab does not take the screen");
        for id in [first, second] {
            assert!(vcx.debug_bounds(format!("term-tab-{id}").leak()).is_some(), "{mode}: tab {id} is in the strip");
        }
        click(vcx, format!("term-tab-{second}").leak());
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| m.panels.terms.lock().shown[&sid]), second, "{mode}: a click picks the tab");
        click(vcx, format!("term-tab-{first}").leak());
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| m.panels.terms.lock().shown[&sid]), first, "{mode}: and back");
        // Keys reach the shell of the tab on screen.
        click(vcx, "term-area");
        vcx.simulate_keystrokes("e c h o space c 7 0 3 - o k enter");
        // A real shell on a loaded machine (the gate runs clippy and wasm beside the tests) takes seconds to start: 30 s, not 10.
        let end = Instant::now() + Duration::from_secs(30);
        let mut seen = false;
        while Instant::now() < end {
            vcx.run_until_parked();
            if m.update(vcx, |m, _| m.active_term(sid).is_some_and(|t| t.snapshot().text().lines().any(|l| l.trim() == "c703-ok"))) {
                seen = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(seen, "{mode}: the typed command ran in the shell");
        // The agent's tools keep working against the same tabs.
        let listed = m.update(vcx, |m, cx| m.terminal_tool("list_terminal_tabs", &serde_json::json!({}), Some(sid), cx)).expect("list");
        assert!(listed.contains("\"opened_by_you\": true"), "{mode}: the agent's tab is listed as its own: {listed}");
        m.update(vcx, |m, cx| m.select(sid, cx));
    }
}

#[gpui::test]
fn the_browser_draws_its_toolbar_or_says_why_not_in_light_and_dark(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/c703-web";
    let sid = add_session(&m, vcx, "c703-web", "worker", cwd);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
            }
            h.current = Some(sid);
        });
    });
    for mode in ["light", "dark"] {
        m.update_in(vcx, |m, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            if !m.layout_mut(sid).has(Pane::Browser) {
                m.toggle_pane(Pane::Browser, window, cx);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        let opened = m.update(vcx, |m, _| m.panels.web.is_some());
        let toolbar = ["web-back", "web-fwd", "web-reload", "web-pick"].map(|s| vcx.debug_bounds(s).is_some());
        // Whether a webview can be made depends on the window: with one, the whole toolbar draws; without, none of it does (a sentence does).
        assert_eq!(toolbar, [opened; 4], "{mode}: the toolbar draws exactly when the webview opened");
        if opened {
            click(vcx, "web-pick");
            vcx.run_until_parked();
            assert!(m.update(vcx, |m, _| m.panels.web_picking), "{mode}: the pick button turns picking on");
            click(vcx, "web-pick");
            vcx.run_until_parked();
            assert!(!m.update(vcx, |m, _| m.panels.web_picking), "{mode}: and off");
        }
    }
}

fn proc(pid: u32, ppid: u32, name: &str, cpu: f32, mem: u64) -> moe_host::resources::Proc {
    moe_host::resources::Proc { pid, ppid, cpu, mem, name: name.into(), argv: vec![], label: String::new(), holder: None }
}

#[gpui::test]
fn the_task_manager_draws_in_light_and_dark_rows_open_and_the_sort_changes(cx: &mut TestAppContext) {
    use moe_host::resources::{Entry, Owner};
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/c703-res";
    let sid = add_session(&m, vcx, "c703-res", "worker", cwd);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
            }
            h.current = Some(sid);
        });
    });
    let session_owner = Owner::Session("c703-res".into());
    for mode in ["light", "dark"] {
        let so = session_owner.clone();
        let snap = vec![
            Entry { owner: Owner::Moe, cpu: 3., mem: 200 << 20, procs: vec![(0, proc(1, 0, "moe", 3., 200 << 20))] },
            // Over the RAM line: drawn hot.
            Entry { owner: so, cpu: 10., mem: 2 << 30, procs: vec![(0, proc(10, 1, "holder", 1., 1 << 20)), (1, proc(11, 10, "agent", 9., 2 << 30))] },
        ];
        m.update_in(vcx, |m, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            m.panels.set_res_for_test(snap, vec![(sid, "c703-res", "c703 title", cwd.into())]);
            if !m.layout_mut(sid).shows(Pane::Resources) {
                m.toggle_pane(Pane::Resources, window, cx);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        let row = format!("res-{session_owner:?}");
        for sel in ["res-Moe".to_string(), row.clone(), "res-sort-cpu".into(), "res-sort-mem".into(), "res-sort-disk".into()] {
            assert!(vcx.debug_bounds(sel.clone().leak()).is_some(), "{mode}: {sel} draws");
        }
        assert!(vcx.debug_bounds("res-name-11").is_none(), "{mode}: processes stay folded");
        // The pane's entrance animation runs out first.
        vcx.executor().advance_clock(Duration::from_secs(2));
        vcx.run_until_parked();
        click(vcx, row.clone().leak());
        vcx.run_until_parked();
        assert!(m.update(vcx, |m, _| m.ui.taskmgr.open.contains(&session_owner)), "{mode}: a click opens the row");
        assert!(vcx.debug_bounds("res-name-10").is_some() && vcx.debug_bounds("res-name-11").is_some(), "{mode}: its processes draw");
        click(vcx, row.leak());
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("res-name-11").is_none(), "{mode}: the second click folds it");
        assert_eq!(m.update(vcx, |m, _| format!("{:?}", m.ui.taskmgr.sort).to_lowercase()).as_str(), "cpu", "{mode}: sort starts on cpu");
        click(vcx, "res-sort-mem");
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| format!("{:?}", m.ui.taskmgr.sort).to_lowercase()).as_str(), "mem", "{mode}: the header picks the sort");
        click(vcx, "res-sort-disk");
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| format!("{:?}", m.ui.taskmgr.sort).to_lowercase()).as_str(), "disk", "{mode}: and again");
        click(vcx, "res-sort-cpu");
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| format!("{:?}", m.ui.taskmgr.sort).to_lowercase()).as_str(), "cpu", "{mode}: back to cpu");
    }
}

fn vbtn(label: &str, action: &str, style: moe_plugins::wit_ui::ButtonStyle) -> moe_plugins::wit_ui::ViewButton {
    moe_plugins::wit_ui::ViewButton { label: label.into(), action: action.into(), style, icon: Some("plus".into()), disabled: false }
}

/// A plugin's view with one block of every kind.
fn plugin_view() -> moe_plugins::wit_ui::View {
    use moe_plugins::wit_ui::{Badge, Banner, Block, ButtonStyle, Chip, Color, CodeBlock, EmptyState, Kv, Row, Section, Stat, View};
    View {
        title: "Deploys".into(),
        subtitle: Some("three environments".into()),
        icon: Some("globe-simple".into()),
        badge: Some(Badge { text: "2".into(), color: Color::Amber }),
        header_actions: vec![vbtn("Refresh", "refresh", ButtonStyle::Ghost)],
        sections: vec![Section {
            title: Some("Now".into()),
            meta: Some("v1".into()),
            blocks: vec![
                Block::Chips(vec![Chip { label: "prod".into(), on: true, action: "env:prod".into() }, Chip { label: "dev".into(), on: false, action: "env:dev".into() }]),
                Block::Banner(Banner { title: "Protected".into(), detail: Some("confirm first".into()), color: Color::Red, buttons: vec![vbtn("Confirm", "confirm", ButtonStyle::Danger)] }),
                Block::Stats(vec![Stat { label: "Version".into(), value: "1.2".into(), sub: None, color: Some(Color::Green) }, Stat { label: "Pods".into(), value: "3".into(), sub: Some("ready".into()), color: None }]),
                Block::Actions(vec![vbtn("Deploy", "deploy", ButtonStyle::Primary), vbtn("Roll back", "rollback", ButtonStyle::Secondary)]),
                Block::Rows(vec![Row { title: "api".into(), subtitle: Some("main".into()), meta: Some("2m".into()), badge: None, dot: Some(Color::Green), selected: true, action: Some("pick:api".into()), actions: vec![vbtn("Logs", "logs:api", ButtonStyle::Ghost)] }]),
                Block::Kvs(vec![Kv { key: "Region".into(), value: "us".into(), mono: true }]),
                Block::Code(CodeBlock { title: Some("diff".into()), text: "+ added\n- removed\n~ changed".into() }),
                Block::Text("just words".into()),
                Block::Empty(EmptyState { icon: None, title: "Nothing else".into(), body: Some("all quiet".into()), status: None, actions: vec![] }),
            ],
        }],
    }
}

#[gpui::test]
fn a_plugin_view_draws_every_block_in_light_and_dark_and_its_buttons_click(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/c703-plugin";
    let sid = add_session(&m, vcx, "c703-plugin", "worker", cwd);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
            }
            h.current = Some(sid);
        });
    });
    for mode in ["light", "dark"] {
        // No view yet: the empty pane says so.
        m.update_in(vcx, |m, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            m.door_plugin_shared().lock().unwrap().views.clear();
            m.layout_mut(sid).plugin_view = None;
            if !m.layout_mut(sid).shows(Pane::Plugin) {
                m.toggle_pane(Pane::Plugin, window, cx);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("plugin-view-empty").is_some(), "{mode}: no view, the empty pane draws");
        m.update(vcx, |m, cx| {
            m.door_plugin_shared().lock().unwrap().views.insert(("deploy".into(), "main".into()), plugin_view());
            m.show_plugin_view(sid, "deploy".into(), "main".into(), cx);
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("plugin-view-empty").is_none(), "{mode}: a view replaces the empty pane");
        for sel in ["plugin-view-deploy-main", "pv-deploy-main-s0-b0", "pv-deploy-main-s0-b0-ch0", "pv-deploy-main-s0-b1", "pv-deploy-main-s0-b1-bb0", "pv-deploy-main-s0-b2", "pv-deploy-main-s0-b3", "pv-deploy-main-s0-b3-ab1", "pv-deploy-main-s0-b4", "pv-deploy-main-s0-b4-r0", "pv-deploy-main-s0-b4-r0-a0", "pv-deploy-main-s0-b5", "pv-deploy-main-s0-b6", "pv-deploy-main-s0-b7", "pv-deploy-main-s0-b8"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{mode}: {sel} draws");
        }
        // Clicks reach the plugin host (nothing is loaded here to answer); the pane keeps drawing.
        for sel in ["pv-deploy-main-s0-b0-ch1", "pv-deploy-main-s0-b3-ab0", "pv-deploy-main-s0-b4-r0"] {
            click(vcx, sel);
            vcx.run_until_parked();
            assert!(vcx.debug_bounds("plugin-view-deploy-main").is_some(), "{mode}: the pane survives a click on {sel}");
        }
        m.update(vcx, |m, cx| {
            m.door_plugin_shared().lock().unwrap().views.clear();
            m.layout_mut(sid).plugin_view = None;
            cx.notify();
        });
    }
}

#[gpui::test]
fn the_dock_tabs_splits_picks_and_pops_out_panes_in_light_and_dark(cx: &mut TestAppContext) {
    use moe_ui::tiles::{Layout, Placement};
    let (m, vcx) = moe(cx);
    let cwd = "/tmp/c703-dock";
    let sid = add_session(&m, vcx, "c703-dock", "worker", cwd);
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.projects = vec![cwd.into()];
            for s in &mut h.sessions {
                s.transcript_loaded = true;
            }
            h.current = Some(sid);
        });
    });
    for mode in ["light", "dark"] {
        m.update_in(vcx, |m, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            *m.layout_mut(sid) = Layout::default();
            m.toggle_pane(Pane::Tasks, window, cx);
            m.toggle_pane(Pane::Side, window, cx);
        });
        vcx.run_until_parked();
        vcx.executor().advance_clock(Duration::from_secs(2));
        vcx.run_until_parked();
        // Two panes in the dock: one tab bar, the last opened on show.
        assert!(vcx.debug_bounds("dock-tab-Tasks").is_some() && vcx.debug_bounds("dock-tab-Side").is_some(), "{mode}: a tab per pane");
        assert_eq!(m.update(vcx, |m, _| m.layout_mut(sid).active_side_pane()), Some(Pane::Side), "{mode}: the last opened shows");
        assert!(vcx.debug_bounds("side-input").is_some(), "{mode}: its body draws");
        click(vcx, "dock-tab-Tasks");
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| m.layout_mut(sid).active_side_pane()), Some(Pane::Tasks), "{mode}: a click on a tab shows that pane");
        assert!(vcx.debug_bounds("side-input").is_none(), "{mode}: and hides the other body");
        // Side by side: both bodies, no tabs.
        m.update(vcx, |m, cx| {
            m.layout_mut(sid).toggle_side_split();
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("side-input").is_some() && vcx.debug_bounds("dock-tab-Tasks").is_none(), "{mode}: split shows both bodies and no tabs");
        m.update(vcx, |m, cx| {
            m.layout_mut(sid).toggle_side_split();
            cx.notify();
        });
        // A pane floats: its header drags it, "dock back" returns it.
        m.update_in(vcx, |m, window, cx| m.place_pane(sid, Pane::Side, Placement::Popup, None, window, cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("popup-Side").is_some() && vcx.debug_bounds("popup-head-Side").is_some(), "{mode}: the popup draws");
        assert!(vcx.debug_bounds("dock-tab-Side").is_none(), "{mode}: the popup left the dock");
        let from = m.update(vcx, |m, _| m.layout_mut(sid).popups[0].frame.pos);
        let at = vcx.debug_bounds("popup-head-Side").expect("head").center();
        let to = gpui::point(at.x + gpui::px(60.), at.y + gpui::px(40.));
        vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
        vcx.simulate_mouse_down(at, gpui::MouseButton::Left, gpui::Modifiers::none());
        vcx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), gpui::Modifiers::none());
        vcx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
        vcx.run_until_parked();
        let after = m.update(vcx, |m, _| m.layout_mut(sid).popups[0].frame.pos);
        assert!(after.is_some() && after != from, "{mode}: dragging the header moves the popup ({from:?} -> {after:?})");
        m.update_in(vcx, |m, window, cx| m.place_pane(sid, Pane::Side, Placement::Dock, None, window, cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("popup-Side").is_none(), "{mode}: docked back");
        // The picker lists the panes; a row opens one.
        m.update_in(vcx, |m, window, cx| {
            *m.layout_mut(sid) = Layout::default();
            m.toggle_pane(Pane::Picker, window, cx);
        });
        vcx.run_until_parked();
        vcx.executor().advance_clock(Duration::from_secs(2));
        vcx.run_until_parked();
        for q in ["Changes", "Terminal", "Browser", "Side", "Tasks"] {
            assert!(vcx.debug_bounds(format!("pick-{q}").leak()).is_some(), "{mode}: the picker lists {q}");
        }
        click(vcx, "pick-Tasks");
        vcx.run_until_parked();
        assert!(m.update(vcx, |m, _| m.layout_mut(sid).has(Pane::Tasks)), "{mode}: a picker row opens the pane");
    }
}
