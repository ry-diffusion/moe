//! Card #703: the terminal, browser, task manager, plugin and layout panels become `impl Ui` in moe-ui, one at a time. Each test here was
//! written against the shell's own panel and stays green after it moves: the same selectors draw in the light and the dark theme, and
//! the same clicks and keys change the same state.

use std::time::{Duration, Instant};

use gpui::TestAppContext;
use moe_ui::tiles::Pane;

use super::{add_session, moe};

fn click(vcx: &mut gpui::VisualTestContext, sel: &'static str) {
    let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drew nothing")).center();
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
            m.panels.terms.remove(&sid);
            m.panels.term_tab.remove(&sid);
            if !m.layout_mut(sid).has(Pane::Terminal) {
                m.toggle_pane(Pane::Terminal, window, cx);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("term-area").is_some(), "{mode}: the terminal draws");
        assert_eq!(m.update(vcx, |m, _| m.panels.terms.get(&sid).map(Vec::len)), Some(1), "{mode}: drawing opens the user's shell");
        assert!(vcx.debug_bounds("term-tab-1").is_none() && vcx.debug_bounds("term-tab-2").is_none(), "{mode}: one tab shows no strip");
        // A second tab (the agent's) shows the strip; the user's stays on screen.
        let (first, second) = m.update(vcx, |m, cx| {
            let first = m.panels.term_tab[&sid];
            let second = m.open_term_tab(sid, std::path::Path::new(cwd), Some("agent".into()), true, 30, 110).expect("second tab");
            cx.notify();
            (first, second)
        });
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| m.panels.term_tab[&sid]), first, "{mode}: the agent's tab does not take the screen");
        for id in [first, second] {
            assert!(vcx.debug_bounds(format!("term-tab-{id}").leak()).is_some(), "{mode}: tab {id} is in the strip");
        }
        click(vcx, format!("term-tab-{second}").leak());
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| m.panels.term_tab[&sid]), second, "{mode}: a click picks the tab");
        click(vcx, format!("term-tab-{first}").leak());
        vcx.run_until_parked();
        assert_eq!(m.update(vcx, |m, _| m.panels.term_tab[&sid]), first, "{mode}: and back");
        // Keys reach the shell of the tab on screen.
        click(vcx, "term-area");
        vcx.simulate_keystrokes("e c h o space c 7 0 3 - o k enter");
        let end = Instant::now() + Duration::from_secs(10);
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
