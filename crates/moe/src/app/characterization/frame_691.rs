//! Card #691: the frame (`impl Render for Moe`) becomes `moe_ui::Ui::frame`. This test was written against the shell's own frame and stays
//! green after it moves: for each state (a chat, a board, Settings open) in the light and the dark theme, the same selectors are drawn
//! at the same bounds. The bounds are the golden file next to this one (`frame_691.golden`); `MOE_BLESS_FRAME_691=1` rewrites it.
//! Fonts and the window buttons differ between systems, so Linux has its own (`frame_691.linux.golden`).

use std::fmt::Write as _;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::{add_session, moe_rooted, new_card, adopt_card, settle};
use crate::app::Moe;

const SELECTORS: &[&str] = &[
    "tb-wrap", "tb-row", "tb-mid", "tb-title", "tb-new", "tb-back", "tb-fwd", "tb-activity", "tb-panes", "toggle-sidebar",
    "sb-top", "sb-new", "sb-search", "sb-search-wrap", "sb-tabs", "sb-footer", "project-icon",
    "composer-box", "composer-dock", "composer-chin", "composer-send", "composer-model", "composer-mode", "composer-ring", "composer-attach",
    "insp", "insp-box", "insp-ctx", "agent-band", "term-area",
    "board-plain", "board-details-toggle", "orch-status", "lanes", "lane-inbox", "lane-building", "lane-validating", "lane-needs_you", "lane-paused", "lane-ready", "lane-done",
];

fn frame(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(300));
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }
    vcx.run_until_parked();
}

fn theme(m: &Entity<Moe>, vcx: &mut VisualTestContext, mode: &str) {
    m.update_in(vcx, |_, window, cx| {
        moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
        cx.notify();
    });
    frame(vcx);
}

fn record(out: &mut String, state: &str, mode: &str, vcx: &mut VisualTestContext) {
    for sel in SELECTORS {
        let b = vcx.debug_bounds(sel);
        let _ = writeln!(out, "{state} {mode} {sel} {}", b.map_or_else(|| "-".into(), |b| format!("{b:?}")));
    }
}

#[gpui::test]
fn each_state_of_the_frame_lays_out_the_same_in_light_and_dark(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe_rooted(cx);
    m.update(vcx, |m, _| {
        let _ = m.remote.set(Err("test".into()));
        m.i18n = moe_i18n::I18n::new(moe_i18n::Lang::En);
    });
    let mut out = String::new();

    // A chat.
    let id = add_session(&m, vcx, "c691", "chat", "/nonexistent/691-chat");
    m.update(vcx, |m, cx| {
        m.booting = false;
        // What other tests saved in the shared store must not move the layout: the panels are set, not read.
        m.sidebar_open = true;
        m.inspector_open = true;
        m.board_details = false;
        m.tab = moe_ui::tab::MainTab::Code;
        m.with_host(move |h| h.current = Some(id));
        cx.notify();
    });
    settle(&m, vcx);
    for mode in ["light", "dark"] {
        theme(&m, vcx, mode);
        record(&mut out, "chat", mode, vcx);
    }

    // The board of a project.
    let project = "/nonexistent/691-board";
    let card = new_card(project, "a loja");
    adopt_card(&m, vcx, card);
    m.update(vcx, |m, cx| m.open_board(project.into(), cx));
    settle(&m, vcx);
    let _ = super::board_cards(&m, vcx, project);
    for mode in ["light", "dark"] {
        theme(&m, vcx, mode);
        record(&mut out, "board", mode, vcx);
    }

    // Settings open over the chat.
    m.update(vcx, |m, cx| { m.board = None; cx.notify(); });
    frame(vcx);
    vcx.update(|window, cx| m.update(cx, |m, cx| m.open_settings(window, cx)));
    frame(vcx);
    for mode in ["light", "dark"] {
        theme(&m, vcx, mode);
        record(&mut out, "settings", mode, vcx);
    }

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(if cfg!(target_os = "macos") { "src/app/characterization/frame_691.golden" } else { "src/app/characterization/frame_691.linux.golden" });
    if std::env::var_os("MOE_BLESS_FRAME_691").is_some() {
        std::fs::write(&path, &out).expect("write the golden");
        return;
    }
    let want = std::fs::read_to_string(&path).expect("the golden file (MOE_BLESS_FRAME_691=1 writes it)");
    for (w, g) in want.lines().zip(out.lines()) {
        assert_eq!(w, g, "the frame lays out differently");
    }
    assert_eq!(want.lines().count(), out.lines().count());
}
