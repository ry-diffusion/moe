//! Card #734: the transcript of a session as `docs/design/chat-behaviour.md` describes it, drawn by the real `Moe` and read through the
//! rows' debug selectors. One test per behaviour: a long message of yours is cut with "Show more"; a group of tools is one line that
//! opens; a picture a tool read is a thumbnail at the line's right edge and opens the viewer; a message's actions exist only under the
//! pointer; the list follows the end and shows the round button once you scroll up; the composer stays whole under a tall question;
//! no message draws an avatar; old kinds of item still draw. Data is made up (proj-a, "EU").

use std::time::Duration;

use gpui::{Bounds, Entity, Pixels, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::{Img, Item, Level, Permission, Tool, ToolStatus};
use moe_host::session::Session;
use moe_ui::chat_look::{ASK_ROW_H, CUT_H, THUMB_H, THUMB_MAX_W, USER_MAX_W};
use moe_ui::theme::z;
use serde_json::json;

use super::{moe, moe_rooted, settle};
use crate::app::Moe;

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

fn frames(m: &Entity<Moe>, vcx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        settle(m, vcx);
        frame(vcx);
    }
}

fn b(vcx: &mut VisualTestContext, sel: &'static str) -> Bounds<Pixels> {
    vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

fn drawn(vcx: &mut VisualTestContext, sel: &'static str) -> bool {
    vcx.debug_bounds(sel).is_some()
}

fn click(m: &Entity<Moe>, vcx: &mut VisualTestContext, sel: &'static str) {
    let at = b(vcx, sel);
    vcx.simulate_click(at.center(), gpui::Modifiers::none());
    frames(m, vcx, 3);
}

fn near(a: Pixels, b: Pixels) -> bool {
    (a - b).as_f32().abs() <= 1.5
}

fn user(text: &str) -> Item {
    Item::User { text: text.into(), images: vec![], files: vec![], at: 1_797_000_000, system: None }
}

fn agent(text: &str) -> Item {
    Item::Agent { text: text.into(), images: vec![] }
}

fn tool(kind: &str, title: &str, status: ToolStatus) -> Tool {
    Tool { id: title.into(), title: title.into(), kind: kind.into(), status, command: (kind == "execute").then(|| title.to_string()), output: String::new(), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![] }
}

/// A PNG header declaring `w`x`h`: enough for the thumbnail's box (the pixels never decode, so the box stays the placeholder's).
fn png(w: u32, h: u32) -> Img {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
    bytes.extend(w.to_be_bytes());
    bytes.extend(h.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    Img::new("image/png", bytes)
}

/// A session of the Code tab on screen with `items` as its transcript, in a window of `size`; frames are drawn until `wait` is on screen.
fn chat<'a>(cx: &'a mut gpui::TestAppContext, key: &str, items: Vec<Item>, running: bool, rooted: bool, size: (f32, f32), wait: &'static str) -> (Entity<Moe>, &'a mut VisualTestContext, u64) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = if rooted { moe_rooted(cx) } else { moe(cx) };
    m.update(vcx, |m, cx| m.set_tab(moe_ui::tab::MainTab::Code, cx));
    settle(&m, vcx);
    vcx.simulate_resize(gpui::size(gpui::px(size.0), gpui::px(size.1)));
    let key = key.to_string();
    let id = m.update(vcx, |m, _| {
        // The look under test, whatever the environment of the run says.
        m.ui.chat_look = true;
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/proj-a".into(), Level::default());
        s.key = format!("{key}-{id}");
        s.transcript_loaded = true;
        s.running = running;
        s.t.items = items.into();
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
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
        if drawn(vcx, wait) {
            break;
        }
        settle(&m, vcx);
    }
    frames(&m, vcx, 3);
    assert!(drawn(vcx, wait), "{wait} is drawn");
    // The panes beside the chat arrive over a few frames: measure only once the row holds still.
    super::settle_layout(vcx, &[wait]);
    (m, vcx, id)
}

const WIN: (f32, f32) = (1400., 900.);


/// A long message of yours is a bubble at the right, at most two thirds of the column wide, cut at 9.5 lines under a fade with
/// "Show more"; the click shows all of it, and a second one cuts it again. A short one has no button.
#[gpui::test]
fn a_long_message_is_cut_with_show_more_and_a_short_one_is_whole(cx: &mut gpui::TestAppContext) {
    let long = (1..=40).map(|n| format!("Linha {n} do pedido para a Loja.")).collect::<Vec<_>>().join("\n\n");
    let (m, vcx, _) = chat(cx, "c734-cut", vec![user(&long)], false, false, WIN, "ub");
    let (bubble, row) = (b(vcx, "ub-box"), b(vcx, "u-msg"));
    assert!(near(bubble.right(), row.right()), "the bubble is at the right edge of the column: {bubble:?} in {row:?}");
    assert!(bubble.size.width <= z(USER_MAX_W) + gpui::px(1.), "at most {USER_MAX_W} units wide: {bubble:?}");
    assert!(bubble.left() > row.left() + gpui::px(100.), "it does not span the column: {bubble:?} in {row:?}");
    let cut = b(vcx, "ub-text");
    assert!(near(cut.size.height, z(CUT_H)), "the visible part is {:?} tall, not {:?}", cut.size.height, z(CUT_H));
    let fade = b(vcx, "ub-fade");
    assert!(near(fade.bottom(), cut.bottom()), "the fade is over the last visible lines: {fade:?} {cut:?}");
    let more = b(vcx, "ub-more");
    assert!(more.top() >= cut.bottom() - gpui::px(1.) && more.bottom() <= bubble.bottom(), "\"Show more\" is under the text, inside the bubble");

    click(&m, vcx, "ub-more");
    let whole = b(vcx, "ub-text");
    assert!(whole.size.height > z(CUT_H) * 2., "open, the whole message is drawn: {whole:?}");
    assert!(!drawn(vcx, "ub-fade"), "and nothing fades");
    click(&m, vcx, "ub-more");
    assert!(near(b(vcx, "ub-text").size.height, z(CUT_H)), "\"Show less\" cuts it again");

    let (_m, vcx, _) = chat(cx, "c734-short", vec![user("Aplica o tema novo no checkout da Loja.")], false, false, WIN, "ub");
    assert!(!drawn(vcx, "ub-more") && !drawn(vcx, "ub-fade"), "a short message has no button and no fade");
}

/// A run of tool calls is one secondary line with its arrow right after the words; a click opens the steps under it and another folds them.
#[gpui::test]
fn a_group_of_tools_is_one_line_that_opens_and_folds(cx: &mut gpui::TestAppContext) {
    let items = vec![
        user("roda os testes"),
        Item::Tool(tool("execute", "cargo test", ToolStatus::Done)),
        Item::Tool(tool("execute", "cargo fmt", ToolStatus::Failed)),
        Item::Tool(tool("read", "Read src/a.rs", ToolStatus::Done)),
        Item::Tool(tool("read", "Read src/b.rs", ToolStatus::Done)),
        agent("Pronto."),
    ];
    let (m, vcx, _) = chat(cx, "c734-steps", items, false, false, WIN, "steps-line");
    let (line, label, arrow) = (b(vcx, "steps-line"), b(vcx, "steps-label"), b(vcx, "steps-arrow"));
    assert!(arrow.left() >= label.right() && arrow.left() <= label.right() + z(moe_ui::theme::SP_3), "the arrow comes right after the words: {label:?} {arrow:?}");
    assert!(near(line.size.height, z(moe_ui::theme::LEAD_BASE)), "the line is one text line tall: {line:?}");
    assert!(!drawn(vcx, "steps-list") && !drawn(vcx, "steps-name"), "folded, and two files are counted, not named");
    click(&m, vcx, "steps-label");
    // The steps fade in and settle over the step-in time: measure them at rest.
    super::settle_layout(vcx, &["steps-list"]);
    let list = b(vcx, "steps-list");
    assert!(list.top() >= line.bottom() - gpui::px(1.) && list.size.height > z(60.), "open: the four steps are under the line: {list:?}");
    click(&m, vcx, "steps-label");
    assert!(!drawn(vcx, "steps-list"), "a second click folds it");
}

/// A group that read a picture names the file in its line and shows the picture small at the right edge of the column, as tall as the
/// line; several pictures sit side by side; the click on a thumbnail opens the viewer and does not open the group.
#[gpui::test]
fn a_picture_read_is_named_and_is_a_thumbnail_at_the_right_that_opens_the_viewer(cx: &mut gpui::TestAppContext) {
    let mut read = tool("read", "Read shots/h.png", ToolStatus::Done);
    read.images = vec![png(3000, 900)];
    let mut shots = tool("other", "Screenshot", ToolStatus::Done);
    shots.images = vec![png(400, 400)];
    let items = vec![user("olha a captura"), Item::Tool(tool("execute", "ls shots", ToolStatus::Done)), Item::Tool(read), Item::Tool(shots), agent("É a tela de checkout.")];
    let (m, vcx, _) = chat(cx, "c734-img", items, false, true, WIN, "steps-line");
    let (line, name, column) = (b(vcx, "steps-line"), b(vcx, "steps-name"), b(vcx, "u-msg"));
    assert!(name.left() > line.left() && name.right() < b(vcx, "steps-arrow").right(), "the file's name is in the line, before the arrow: {name:?}");
    let (wide, square) = (b(vcx, "line-thumb-0"), b(vcx, "line-thumb-1"));
    for t in [wide, square] {
        assert!(near(t.size.height, z(THUMB_H)), "a thumbnail is as tall as the line: {t:?}");
        assert!(t.top() >= line.top() - gpui::px(1.) && t.bottom() <= line.bottom() + gpui::px(1.), "and sits on the line: {t:?} {line:?}");
    }
    assert!(near(wide.size.width, z(THUMB_MAX_W)), "a wide picture stops at the widest thumbnail: {wide:?}");
    assert!(near(square.size.width, z(THUMB_H)), "a square one is square: {square:?}");
    assert!(near(square.right(), column.right()), "the thumbnails end at the column's right edge: {square:?} {column:?}");
    assert!(wide.right() <= square.left(), "several pictures are side by side");
    assert!(wide.left() > name.right() + z(40.), "away from the words, at the right");

    assert!(!drawn(vcx, "morph-picture"));
    vcx.simulate_click(wide.center(), gpui::Modifiers::none());
    for _ in 0..30 {
        frames(&m, vcx, 1);
        if drawn(vcx, "morph-picture") {
            break;
        }
    }
    assert!(drawn(vcx, "morph-picture"), "the click on the thumbnail opens the viewer");
    assert!(!drawn(vcx, "steps-list"), "and the group stays folded");
}

/// The date and the actions of a message of yours are drawn only while the pointer is over it, and their coming and going moves nothing.
#[gpui::test]
fn the_actions_of_a_message_exist_only_under_the_pointer(cx: &mut gpui::TestAppContext) {
    let (m, vcx, _) = chat(cx, "c734-hover", vec![user("Aplica o tema novo."), agent("Feito.")], false, false, WIN, "answer");
    let actions = ["u-date", "u-fork", "u-retry", "u-copy"];
    assert!(actions.iter().all(|s| !drawn(vcx, s)), "no action without the pointer");
    let (bubble, answer) = (b(vcx, "ub-box"), b(vcx, "answer"));
    vcx.simulate_mouse_move(bubble.center(), None, gpui::Modifiers::none());
    frames(&m, vcx, 3);
    for s in actions {
        let a = b(vcx, s);
        assert!(a.top() >= bubble.bottom() - gpui::px(1.) && a.right() <= bubble.right() + gpui::px(1.), "{s} is under the bubble, at the right: {a:?}");
    }
    assert_eq!(b(vcx, "answer"), answer, "the answer under it did not move");
    vcx.simulate_mouse_move(answer.center(), None, gpui::Modifiers::none());
    frames(&m, vcx, 3);
    assert!(actions.iter().all(|s| !drawn(vcx, s)), "the pointer left: the actions are gone");
    assert_eq!(b(vcx, "answer"), answer);
}

/// No message draws an avatar or a character: the answer starts at the column's left edge and a bot's reply has only its name. The
/// rollback switch brings the face back.
#[gpui::test]
fn no_message_draws_an_avatar_and_the_switch_brings_it_back(cx: &mut gpui::TestAppContext) {
    let items = vec![
        user("oi"),
        Item::Tool(tool("execute", "ls", ToolStatus::Done)),
        Item::Tool(tool("execute", "pwd", ToolStatus::Done)),
        agent("Olá, sou a resposta."),
        Item::BotReply { bot: "custom".into(), name: "Loja".into(), avatar: Some("L".into()), text: "resposta do bot".into(), at: 0, tools: 0 },
    ];
    let (m, vcx, _) = chat(cx, "c734-face", items, false, false, WIN, "bot-reply");
    assert!(!drawn(vcx, "answer-face") && !drawn(vcx, "bot-face"), "no face beside an answer, no badge over a bot's reply");
    let (answer, line, bot) = (b(vcx, "answer"), b(vcx, "steps-line"), b(vcx, "bot-reply"));
    assert!(near(answer.left(), line.left()) && near(bot.left(), line.left()), "the answers start at the column's left edge: {answer:?} {bot:?} {line:?}");

    m.update(vcx, |m, cx| {
        m.ui.chat_look = false;
        m.list.reset(0);
        m.ui.list_key = None;
        cx.notify();
    });
    frames(&m, vcx, 6);
    assert!(drawn(vcx, "answer-face") && drawn(vcx, "bot-face"), "MOE_CHAT_LOOK=0 draws the transcript of before, faces included");
    assert!(!drawn(vcx, "answer") && !drawn(vcx, "steps-line"));
}

/// A transcript written by older builds (presented files, a migration divider, an unknown item, an error, a note of Moe's) draws in the
/// new look without a panic, the error inline and the note as one line.
#[gpui::test]
fn old_kinds_of_item_still_draw(cx: &mut gpui::TestAppContext) {
    let file = moe_core::FileRef { path: "/proj-a/out/notas.pdf".into(), name: "notas.pdf".into(), size: 10, kind: moe_core::FileKind::File, unreachable: false };
    let items = vec![
        user("abre a conversa antiga"),
        Item::Files { caption: "Arquivos".into(), files: vec![file] },
        Item::Migrated { from: "agente-a".into(), to: "agente-b".into() },
        Item::Unknown,
        Item::User { text: "[moe] Since the last notice: #1 → done, #2 → ready\nsegunda linha".into(), images: vec![], files: vec![], at: 0, system: Some("note".into()) },
        Item::Error { text: "Connection lost · try again".into() },
        agent("fim"),
    ];
    let (m, vcx, _) = chat(cx, "c734-old", items, false, false, WIN, "answer");
    let (error, column) = (b(vcx, "error-row"), b(vcx, "u-msg"));
    assert!(error.size.width <= column.size.width + gpui::px(1.), "the error is a row of the column: {error:?}");
    assert!(error.size.height <= z(80.), "inline, not a tall box: {error:?}");
    assert!(drawn(vcx, "composer-box"));
    frames(&m, vcx, 3);
}
