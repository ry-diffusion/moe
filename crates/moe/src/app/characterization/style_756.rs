//! Card #756: the chat's style. The default style ("claude") lays the transcript out exactly as before the card: the bounds of a
//! message of yours, a group of tools (folded and open), an answer, a question pinned over the composer and the composer itself, in the
//! light and the dark theme, are the golden file next to this one (`style_756.golden`, written before the card changed any row;
//! `MOE_BLESS_STYLE_756=1` rewrites it). The "antigravity" style draws the same rows rounder and roomier, in both themes, and leaving
//! it is the golden again, with no restart. Text widths differ between systems, so Linux has its own golden (`style_756.linux.golden`). The style is picked in Settings › General and read leniently. Data is made up (proj-a, the
//! Loja).

use std::fmt::Write as _;

use gpui::{Entity, VisualTestContext};
use moe_core::{Item, ToolStatus};

use moe_ui::chat_look::{Style, ASK_ROW_H};
use moe_ui::settings::SettingKey;
use moe_ui::shell::{ShellActions, ShellReads};
use moe_ui::theme::z;

use super::chat_734::{agent, b, chat, click, drawn, frames, near, tall_question, tool, user, WIN};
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

/// The bounds of the scene in both themes, with the tool group folded and then, with `open`, open.
fn layout(m: &Entity<Moe>, vcx: &mut VisualTestContext, open: bool) -> String {
    let mut out = String::new();
    for mode in ["light", "dark"] {
        theme(m, vcx, mode);
        assert!(!drawn(vcx, "steps-list"), "{mode}: the group starts folded");
        record(&mut out, &format!("{mode} folded"), vcx);
        if !open {
            continue;
        }
        click(m, vcx, "steps-line");
        assert!(drawn(vcx, "steps-list"), "the group opens");
        let _ = b(vcx, "steps-list");
        record(&mut out, &format!("{mode} open"), vcx);
        // Folded through the shell, not by a click: open, the transcript is taller and the line sits a few points under the title bar's
        // edge in this window, where a click may land on the bar.
        m.update(vcx, |m, cx| {
            for (sid, idx) in m.open.clone() {
                m.toggle_open(sid, idx, cx);
            }
        });
        frames(m, vcx, 3);
    }
    out
}

fn golden(out: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(if cfg!(target_os = "macos") { "src/app/characterization/style_756.golden" } else { "src/app/characterization/style_756.linux.golden" });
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

fn set_style(m: &Entity<Moe>, vcx: &mut VisualTestContext, value: &str) {
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::ChatStyle, value.into(), cx));
    frames(m, vcx, 6);
    // Only what this scene draws (a scene without a question has no dock).
    let sels: Vec<&'static str> = ["composer-dock", "composer-box", "composer-chin", "ub-box"].into_iter().filter(|s| drawn(vcx, s)).collect();
    super::settle_layout(vcx, &sels);
}

/// The default style is the layout of before the card; the Antigravity style is another layout; and going back to the default is the
/// golden again, in the same window, without a restart.
#[gpui::test]
fn the_default_style_lays_the_chat_out_as_before_the_card(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = chat(cx, "c756-golden", scene(), true, false, WIN, "ask-card");
    super::settle_layout(vcx, &["composer-dock", "composer-box", "composer-chin"]);
    assert_eq!(m.read_with(vcx, |m, _| m.ui.style), Style::Claude, "nothing saved: the default style");
    let before = layout(&m, vcx, true);
    golden(&before);
    if std::env::var_os("MOE_BLESS_STYLE_756").is_some() {
        return;
    }

    set_style(&m, vcx, "antigravity");
    assert_eq!(m.read_with(vcx, |m, _| m.ui.style), Style::Antigravity);
    // Folded only: this style's rows are taller, so in this window the tool line scrolls under the title bar and takes no click.
    let other = layout(&m, vcx, false);
    assert!(before.lines().zip(other.lines()).any(|(a, b)| a != b), "the other style lays the rows out differently");

    set_style(&m, vcx, "claude");
    let back = layout(&m, vcx, true);
    golden(&back);
    assert_eq!(back, before, "leaving the style is the layout of before, at once");
}

/// The Antigravity style, in the light and the dark theme: a message of yours has more padding, the group of tools is a pill that opens
/// into a card, the question and the composer reach past the column by the same amount, and the composer is still whole under the form.
#[gpui::test]
fn the_antigravity_style_draws_the_message_the_tools_the_question_and_the_composer(cx: &mut gpui::TestAppContext) {
    // A taller window than the golden's: this style's rows are taller, and every row must be on screen to take a click.
    let (m, vcx, _) = chat(cx, "c756-on", scene(), true, false, (1400., 1200.), "ask-card");
    super::settle_layout(vcx, &["composer-dock", "composer-box", "composer-chin"]);
    assert!(!drawn(vcx, "steps-pill"), "the default style has no pill");
    let (column, box_before, gap_before) = (b(vcx, "u-msg"), b(vcx, "composer-box"), b(vcx, "answer").top() - b(vcx, "steps-line").bottom());
    let look = Style::Antigravity.look();
    let pill = look.tool_pill.expect("the style has a pill");
    set_style(&m, vcx, "antigravity");
    for mode in ["light", "dark"] {
        theme(&m, vcx, mode);
        // A message of yours: still at the right of the column and inside it, with the style's padding around the text.
        let (bubble, text) = (b(vcx, "ub-box"), b(vcx, "ub-text"));
        assert!(near(text.left() - bubble.left(), z(look.bubble_px)) && near(text.top() - bubble.top(), z(look.bubble_py)), "{mode}: the bubble's padding: {bubble:?} {text:?}");
        assert!(near(bubble.right(), column.right()) && bubble.size.width <= z(moe_ui::chat_look::USER_MAX_W) + gpui::px(1.), "{mode}: at the right, at most two thirds: {bubble:?}");
        // The group of tools: a pill as tall as the token, on the line, holding the words and the arrow.
        let (line, p, label, arrow) = (b(vcx, "steps-line"), b(vcx, "steps-pill"), b(vcx, "steps-label"), b(vcx, "steps-arrow"));
        assert!(near(p.size.height, z(pill.h)), "{mode}: the pill is {} units tall: {p:?}", pill.h);
        assert!(near(p.left(), line.left()) && p.right() < line.right() - z(100.), "{mode}: the pill hugs its words at the column's left: {p:?} {line:?}");
        assert!(near(label.left() - p.left(), z(pill.px)) && arrow.right() <= p.right() && label.right() <= arrow.left(), "{mode}: words then arrow, inside: {label:?} {arrow:?} {p:?}");
        // More room between rows than the default.
        let gap = b(vcx, "answer").top() - b(vcx, "steps-line").bottom();
        assert!(gap > gap_before + z(moe_ui::scale::SP_1), "{mode}: rows are further apart: {gap:?} was {gap_before:?}");
        // It opens and folds as before (the behaviour is the default's); open, the steps are a card inside the column.
        click(&m, vcx, "steps-line");
        let list = b(vcx, "steps-list");
        assert!(list.top() >= b(vcx, "steps-pill").bottom() && list.left() >= column.left() - gpui::px(1.) && list.right() <= column.right() + gpui::px(1.), "{mode}: the steps open under the pill: {list:?}");
        click(&m, vcx, "steps-line");
        assert!(!drawn(vcx, "steps-list"), "{mode}: and fold");
        // The question and the composer: the same width, past the column by the style's amount, the box whole over its chin.
        let (card, boxb, dock, chin) = (b(vcx, "ask-card"), b(vcx, "composer-box"), b(vcx, "composer-dock"), b(vcx, "composer-chin"));
        assert!(near(boxb.left(), box_before.left() - z(look.composer_out)) && near(boxb.right(), box_before.right() + z(look.composer_out)), "{mode}: the box reaches past the column: {boxb:?} was {box_before:?}");
        assert!(near(card.left(), boxb.left()) && near(card.right(), boxb.right()), "{mode}: the question is as wide as the box: {card:?} {boxb:?}");
        assert!(dock.bottom() <= boxb.top() && boxb.bottom() <= chin.top() && boxb.size.height >= z(40.), "{mode}: form, box, chin, in this order and whole");
        let (row, key, title) = (b(vcx, "ask-opt-0"), b(vcx, "ask-key-0"), b(vcx, "ask-title-0"));
        assert!(near(row.size.height, z(ASK_ROW_H)), "{mode}: an option is still {ASK_ROW_H} units tall: {row:?}");
        assert!(near(b(vcx, "ask-opt-1").top() - row.bottom(), z(look.ask_option_gap)), "{mode}: options are the style's gap apart");
        assert!(key.right() <= title.left() && near(key.left() - card.left(), z(look.ask_pad)), "{mode}: the key lines up with the form's padding: {key:?} {card:?}");
        let (skip, send) = (b(vcx, "ask-skip"), b(vcx, "ask-send"));
        assert!(near(skip.center().y, send.center().y) && send.right() <= card.right(), "{mode}: Skip and Send on one line");
    }
    // The form still answers in this style.
    click(&m, vcx, "ask-opt-1");
    click(&m, vcx, "ask-send");
    assert!(drawn(vcx, "ask-card") && !drawn(vcx, "ask-opt-5"), "the second question is on screen");
}

/// A tool on its own (not a group) is a pill too in the Antigravity style, as tall as a group's, and plain words in the default one. Its
/// click still opens it.
#[gpui::test]
fn a_single_tool_line_is_a_pill_in_the_antigravity_style(cx: &mut gpui::TestAppContext) {
    let items = vec![user("Mostra o que mudou."), Item::Tool(tool("execute", "testes de layout", ToolStatus::Done)), agent("Nada mudou.")];
    let (m, vcx, _) = chat(cx, "c756-tool", items, false, false, WIN, "answer");
    assert!(!drawn(vcx, "tool-pill") && !drawn(vcx, "steps-pill"), "plain in the default style");
    set_style(&m, vcx, "antigravity");
    let pill = b(vcx, "tool-pill");
    let want = Style::Antigravity.look().tool_pill.expect("the style has a pill");
    assert!(near(pill.size.height, z(want.h)), "the pill is {} units tall: {pill:?}", want.h);
    assert!(near(pill.left(), b(vcx, "answer").left()), "at the column's left edge, like the answer: {pill:?}");
    assert!(pill.size.width < z(400.), "and it hugs its words: {pill:?}");
    vcx.simulate_click(pill.center(), gpui::Modifiers::none());
    frames(&m, vcx, 3);
    assert_eq!(m.read_with(vcx, |m, _| m.open.len()), 1, "the click opens the tool, as in the default style");
}

/// The quieter rows follow the style too: a thought is a pill that hugs its words, like a tool line, and an error's copy button is the
/// style's round button. In the default style neither changes.
#[gpui::test]
fn a_thought_and_an_errors_buttons_follow_the_style(cx: &mut gpui::TestAppContext) {
    let items = vec![
        user("Mostra o que mudou no checkout."),
        Item::Thought { text: "a ordem das camadas decide quem cobre o botão".into(), at: 0, ms: 5000 },
        agent("O resumo cobria o botão."),
        Item::Error { text: "Connection lost · try again".into() },
    ];
    let (m, vcx, _) = chat(cx, "c756-quiet", items, false, false, WIN, "error-row");
    assert!(!drawn(vcx, "thought-pill"), "plain in the default style");
    let copy = b(vcx, "err-copy");
    assert!(near(copy.size.width, z(Style::Claude.look().icon_button)), "the default button: {copy:?}");
    set_style(&m, vcx, "antigravity");
    let look = Style::Antigravity.look();
    let (pill, answer, copy) = (b(vcx, "thought-pill"), b(vcx, "answer"), b(vcx, "err-copy"));
    assert!(near(pill.size.height, z(look.tool_pill.expect("a pill").h)), "the thought is as tall as a tool line's pill: {pill:?}");
    assert!(near(pill.left(), answer.left()) && pill.size.width < answer.size.width, "at the column's left, hugging its words: {pill:?} {answer:?}");
    assert!(near(copy.size.width, z(look.icon_button)) && near(copy.size.width, copy.size.height), "the error's button is the style's round one: {copy:?}");
}

/// The saved style has three states: absent (the default), a value this build does not know (the default too) and a known one. The
/// shell reads the setting back as the style in use.
#[gpui::test]
fn the_saved_style_is_absent_unknown_or_known(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = chat(cx, "c756-states", scene(), true, false, WIN, "ask-card");
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::ChatStyle)), "claude", "absent");
    assert_eq!(m.read_with(vcx, |m, _| m.ui.style.to_setting()), None, "and nothing is written for it");
    for (value, style, pill) in [("antigravity", Style::Antigravity, true), ("experimental", Style::Claude, false), ("antigravity", Style::Antigravity, true), ("", Style::Claude, false)] {
        set_style(&m, vcx, value);
        assert_eq!(m.read_with(vcx, |m, _| m.ui.style), style, "{value:?}");
        assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::ChatStyle)), style.code());
        assert_eq!(drawn(vcx, "steps-pill"), pill, "{value:?} is on screen at once");
    }
}

/// Settings › General has the style as a segmented switch, "Claude" marked by default; a click on "Antigravity" marks it and changes the
/// chat behind the panel at once, and a click on "Claude" goes back. Its texts exist in English and in Portuguese.
#[gpui::test]
fn the_style_is_picked_in_settings_and_applies_at_once(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = chat(cx, "c756-settings", scene(), true, true, WIN, "ask-card");
    // The panel's Connections page never reaches for the machine's own listener in a test.
    m.update(vcx, |m, _| {
        let _ = m.remote.set(Err("test".into()));
    });
    vcx.update(|window, cx| m.update(cx, |m, cx| m.open_settings(window, cx)));
    frames(&m, vcx, 4);
    assert!(drawn(vcx, "chat-style-claude-on") && drawn(vcx, "chat-style-antigravity"), "the default is marked");
    assert!(!drawn(vcx, "tb-experimental"), "no badge in the title bar");
    click(&m, vcx, "chat-style-antigravity");
    assert_eq!(m.read_with(vcx, |m, _| m.ui.style), Style::Antigravity);
    assert!(drawn(vcx, "chat-style-antigravity-on") && drawn(vcx, "chat-style-claude"), "the pick is marked");
    click(&m, vcx, "chat-style-claude");
    assert_eq!(m.read_with(vcx, |m, _| m.ui.style), Style::Claude);
    assert!(drawn(vcx, "chat-style-claude-on"));

    for (lang, title, hint) in [(moe_i18n::Lang::En, "Style", "rounder"), (moe_i18n::Lang::PtBr, "Estilo", "arredondado")] {
        let i = moe_i18n::I18n::new(lang);
        assert_eq!(i.t("set-chat-style"), title);
        assert!(i.t("set-chat-style-hint").contains(hint), "{}", i.t("set-chat-style-hint"));
        assert_eq!((i.t("set-chat-style-claude").as_str(), i.t("set-chat-style-antigravity").as_str()), ("Claude", "Antigravity"));
    }
}
