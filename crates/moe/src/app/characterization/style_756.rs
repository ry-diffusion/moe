//! Card #756: the chat's style. The default style ("claude") lays the transcript out exactly as before the card: the bounds of a
//! message of yours, a group of tools (folded and open), an answer, a question pinned over the composer and the composer itself, in the
//! light and the dark theme, are the golden file next to this one (`style_756.golden`, written before the card changed any row;
//! `MOE_BLESS_STYLE_756=1` rewrites it). Data is made up (proj-a, the Loja).

use std::fmt::Write as _;

use gpui::{Entity, VisualTestContext};
use moe_core::{Item, ToolStatus};

use super::chat_734::{agent, b, chat, click, drawn, frames, tall_question, tool, user, WIN};
use crate::app::Moe;

const SELECTORS: &[&str] = &[
    "u-msg", "ub", "ub-box", "ub-text", "steps-line", "steps-label", "steps-arrow", "steps-list", "answer", "ask-waiting",
    "ask-card", "ask-question", "ask-rows", "ask-opt-0", "ask-key-0", "ask-title-0", "ask-desc-0", "ask-opt-1", "ask-skip", "ask-send", "ask-hint",
    "composer-root", "composer-dock", "composer-box", "composer-chin", "composer-send", "composer-attach", "composer-model",
];

fn scene() -> Vec<Item> {
    vec![
        user("Ajusta o checkout da Loja no celular: campos empilhados e o botão sempre visível."),
        Item::Tool(tool("execute", "ls loja", ToolStatus::Done)),
        Item::Tool(tool("execute", "testes de layout", ToolStatus::Failed)),
        agent("Empilhei os campos até 390 px e prendi o botão de comprar no rodapé."),
        user("Aplica o tema novo."),
        tall_question(),
    ]
}

fn theme(m: &Entity<Moe>, vcx: &mut VisualTestContext, mode: &str) {
    m.update_in(vcx, |_, window, cx| {
        moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
        cx.notify();
    });
    frames(m, vcx, 4);
}

fn record(out: &mut String, state: &str, vcx: &mut VisualTestContext) {
    for sel in SELECTORS {
        let _ = writeln!(out, "{state} {sel} {}", vcx.debug_bounds(sel).map_or_else(|| "-".into(), |b| format!("{b:?}")));
    }
}

/// The bounds of the scene in both themes, with the tool group folded and then open.
fn layout(m: &Entity<Moe>, vcx: &mut VisualTestContext) -> String {
    let mut out = String::new();
    for mode in ["light", "dark"] {
        theme(m, vcx, mode);
        assert!(!drawn(vcx, "steps-list"));
        record(&mut out, &format!("{mode} folded"), vcx);
        click(m, vcx, "steps-line");
        assert!(drawn(vcx, "steps-list"), "the group opens");
        let _ = b(vcx, "steps-list");
        record(&mut out, &format!("{mode} open"), vcx);
        click(m, vcx, "steps-line");
    }
    out
}

fn golden(out: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app/characterization/style_756.golden");
    if std::env::var_os("MOE_BLESS_STYLE_756").is_some() {
        std::fs::write(&path, out).expect("write the golden");
        return;
    }
    let want = std::fs::read_to_string(&path).expect("the golden file (MOE_BLESS_STYLE_756=1 writes it)");
    for (w, g) in want.lines().zip(out.lines()) {
        assert_eq!(w, g, "the chat lays out differently");
    }
    assert_eq!(want.lines().count(), out.lines().count());
}

#[gpui::test]
fn the_default_style_lays_the_chat_out_as_before_the_card(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = chat(cx, "c756-golden", scene(), true, false, WIN, "ask-card");
    super::settle_layout(vcx, &["composer-dock", "composer-box", "composer-chin"]);
    let out = layout(&m, vcx);
    golden(&out);
}
