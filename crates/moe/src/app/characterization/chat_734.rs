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

pub(super) fn frames(m: &Entity<Moe>, vcx: &mut VisualTestContext, n: usize) {
    for _ in 0..n {
        settle(m, vcx);
        frame(vcx);
    }
}

pub(super) fn b(vcx: &mut VisualTestContext, sel: &'static str) -> Bounds<Pixels> {
    vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

pub(super) fn drawn(vcx: &mut VisualTestContext, sel: &'static str) -> bool {
    vcx.debug_bounds(sel).is_some()
}

pub(super) fn click(m: &Entity<Moe>, vcx: &mut VisualTestContext, sel: &'static str) {
    let at = b(vcx, sel);
    vcx.simulate_click(at.center(), gpui::Modifiers::none());
    frames(m, vcx, 3);
}

pub(super) fn near(a: Pixels, b: Pixels) -> bool {
    (a - b).as_f32().abs() <= 1.5
}

pub(super) fn user(text: &str) -> Item {
    Item::User { text: text.into(), images: vec![], files: vec![], at: 1_797_000_000, system: None }
}

pub(super) fn agent(text: &str) -> Item {
    Item::Agent { text: text.into(), images: vec![] }
}

pub(super) fn tool(kind: &str, title: &str, status: ToolStatus) -> Tool {
    Tool { id: title.into(), title: title.into(), kind: kind.into(), status, command: (kind == "execute").then(|| title.to_string()), output: String::new(), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![] }
}

/// A PNG header declaring `w`x`h`: enough for the thumbnail's box (the pixels never decode, so the box stays the placeholder's).
pub(super) fn png(w: u32, h: u32) -> Img {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
    bytes.extend(w.to_be_bytes());
    bytes.extend(h.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    Img::new("image/png", bytes)
}

/// A session of the Code tab on screen with `items` as its transcript, in a window of `size`; frames are drawn until `wait` is on screen.
pub(super) fn chat<'a>(cx: &'a mut gpui::TestAppContext, key: &str, items: Vec<Item>, running: bool, rooted: bool, size: (f32, f32), wait: &'static str) -> (Entity<Moe>, &'a mut VisualTestContext, u64) {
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

pub(super) const WIN: (f32, f32) = (1400., 900.);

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

    assert!(!drawn(vcx, "lightbox-image"));
    vcx.simulate_click(wide.center(), gpui::Modifiers::none());
    frames(&m, vcx, 1);
    // Card #738: the viewer is on screen on the next frame, in the conversation's gallery (both pictures, the read one named after its file).
    assert!(drawn(vcx, "lightbox-image"), "the click on the thumbnail opens the viewer");
    let s = vcx.update(|_, cx| moe_ui::lightbox::snapshot(cx)).expect("the viewer is open");
    assert_eq!((s.idx, s.total, s.name.as_str()), (0, 2, "h.png"));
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

/// At the end, the list follows what arrives and there is no button. Scrolled up, it lets go and the round button is centred over the
/// composer; its click follows the end again.
#[gpui::test]
fn the_list_follows_the_end_and_the_button_appears_once_scrolled_up(cx: &mut gpui::TestAppContext) {
    let items: Vec<Item> = (0..40).flat_map(|n| [user(&format!("pergunta {n}")), agent(&format!("resposta {n}\n\nmais uma linha\n\ne outra"))]).collect();
    let (m, vcx, id) = chat(cx, "c734-scroll", items, false, false, (1400., 700.), "composer-box");
    frames(&m, vcx, 4);
    assert!(m.update(vcx, |m, _| m.list.is_following_tail()), "an opened chat follows its end");
    assert!(!drawn(vcx, "chat-latest"), "no button at the end");

    // A new answer while at the end: still following, still no button.
    m.update(vcx, |m, cx| {
        let update = json!({"sessionId": "s", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "chegou agora"}}});
        m.session_mut(id).unwrap().t.apply(&update);
        m.refresh_snapshot(cx);
        cx.notify();
    });
    frames(&m, vcx, 4);
    assert!(m.update(vcx, |m, _| m.list.is_following_tail()) && !drawn(vcx, "chat-latest"));

    // The person scrolls up with the wheel over the transcript.
    let composer = b(vcx, "composer-box");
    let over_chat = gpui::point(composer.center().x, composer.top() - gpui::px(200.));
    vcx.simulate_event(gpui::ScrollEvent { position: over_chat, delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(600.))), ..Default::default() });
    frames(&m, vcx, 4);
    assert!(!m.update(vcx, |m, _| m.list.is_following_tail()), "scrolling up lets go of the end");
    let latest = b(vcx, "chat-latest");
    assert!(near(latest.center().x, composer.center().x), "the button is centred on the column: {latest:?} {composer:?}");
    assert!(latest.bottom() <= composer.top() && latest.bottom() >= composer.top() - z(48.), "just over the composer: {latest:?} {composer:?}");
    assert!(near(latest.size.width, latest.size.height), "and round");

    click(&m, vcx, "chat-latest");
    assert!(m.update(vcx, |m, _| m.list.is_following_tail()), "its click follows the end again");
    assert!(!drawn(vcx, "chat-latest"));
}

pub(super) fn tall_question() -> Item {
    let options: Vec<_> = (1..=9).map(|n| json!([format!("Opção {n}"), format!("uma descrição comprida da opção {n}, que não cabe inteira na linha e por isso é cortada na borda")])).collect();
    let p: Permission = serde_json::from_value(json!({
        "rpc_id": 8, "title": "Questions", "command": null, "answer": null,
        "options": [{"id": "no", "name": "Dismiss", "kind": "reject_once"}],
        "questions": [
            {"header": "tema", "question": "Qual tema eu aplico primeiro no checkout?", "multi": false, "options": options},
            {"header": "prazo", "question": "Para quando?", "multi": false, "options": [["Hoje", ""], ["Amanhã", ""]]}
        ],
        "picked": [Vec::<usize>::new(), Vec::<usize>::new()]
    }))
    .unwrap();
    Item::Permission(p)
}

/// A question with many options, in a short window: the composer is whole and at the bottom, the form is over it inside the window,
/// and its rows are compact (title and description on one line, a small key, Skip and Send small on one line).
#[gpui::test]
fn the_composer_stays_whole_under_a_tall_question_and_the_form_is_compact(cx: &mut gpui::TestAppContext) {
    for height in [900., 520., 380.] {
        let (m, vcx, _) = chat(cx, "c734-ask", vec![user("aplica o tema"), tall_question()], true, false, (1100., height), "ask-card");
        super::settle_layout(vcx, &["composer-dock", "composer-box", "composer-chin"]);
        let window = vcx.update(|w, _| w.viewport_size());
        let (dock, boxb, chin) = (b(vcx, "composer-dock"), b(vcx, "composer-box"), b(vcx, "composer-chin"));
        assert!(chin.bottom() <= window.height, "h={height}: the chin is inside the window: {chin:?}");
        assert!(boxb.size.height >= z(40.) && boxb.bottom() <= chin.top(), "h={height}: the box is whole, over its chin: {boxb:?}");
        assert!(dock.bottom() <= boxb.top() && dock.top() >= gpui::px(0.), "h={height}: the form is over the box, inside the window: {dock:?}");
        if height < 900. {
            continue;
        }
        // The compact form.
        let (card, rows) = (b(vcx, "ask-card"), b(vcx, "ask-rows"));
        assert!(rows.size.height <= z(ASK_ROW_H * moe_ui::chat_look::ASK_ROWS_MAX) + gpui::px(1.), "the rows stop at 6.5 and scroll inside: {rows:?}");
        assert!(card.size.height <= z(340.), "ten options fit a form of fixed size: {card:?}");
        let (row, key, title, desc) = (b(vcx, "ask-opt-0"), b(vcx, "ask-key-0"), b(vcx, "ask-title-0"), b(vcx, "ask-desc-0"));
        assert!(near(row.size.height, z(ASK_ROW_H)), "a row is {ASK_ROW_H} units tall: {row:?}");
        assert!(key.size.width <= z(moe_ui::theme::GLYPH_MD) + gpui::px(1.) && key.right() <= title.left(), "the key is a small badge before the title: {key:?}");
        assert!(title.right() <= desc.left() && near(title.center().y, desc.center().y), "the description is beside the title, on its line: {title:?} {desc:?}");
        assert!(desc.right() <= row.right(), "and is cut at the row's edge: {desc:?} {row:?}");
        assert!(drawn(vcx, "ask-position"), "two questions: the position is shown");
        let (skip, send, hint) = (b(vcx, "ask-skip"), b(vcx, "ask-send"), b(vcx, "ask-hint"));
        assert!(near(skip.center().y, send.center().y) && skip.right() <= send.left(), "Skip and Send are on one line: {skip:?} {send:?}");
        assert!(skip.size.height <= z(ASK_ROW_H) && send.size.height <= z(ASK_ROW_H), "and small");
        assert!(send.right() <= card.right() && hint.left() >= card.left() && hint.right() <= skip.left(), "the hint is at the left of them");
        assert!(drawn(vcx, "ask-waiting"), "the transcript keeps a quiet line where the question was asked");
        // The form still answers: a pick marks the row and Send goes on to the next question.
        click(&m, vcx, "ask-opt-1");
        click(&m, vcx, "ask-send");
        assert!(drawn(vcx, "ask-card") && !drawn(vcx, "ask-opt-5"), "the second question, with its two options, is on screen");
    }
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

/// The agent's notice over the composer is one line cut at the column's edge; a click opens the whole of it under the line, and the
/// composer stays under both.
#[gpui::test]
fn the_agents_notice_is_one_line_that_opens(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = chat(cx, "c734-band", vec![user("oi"), agent("olá")], false, false, WIN, "answer");
    let words = "Heads up · o reinício pegou o card da Loja no meio do caminho. ".repeat(8);
    let tree = json!({"type": "Box", "props": {"flexDirection": "row"}, "children": [{"type": "Text", "props": {}, "children": [words]}]});
    m.update(vcx, |m, cx| {
        let update = json!({"sessionId": "s", "update": {"sessionUpdate": "plugin_ui", "tree": tree}});
        m.session_mut(id).unwrap().t.apply(&update);
        cx.notify();
    });
    frames(&m, vcx, 6);
    super::settle_layout(vcx, &["agent-band-line", "composer-box"]);
    let (line, boxb) = (b(vcx, "agent-band-line"), b(vcx, "composer-box"));
    assert!(line.size.height <= z(moe_ui::theme::LEAD_MD) + gpui::px(1.), "a long notice is still one line: {line:?}");
    assert!(line.right() <= boxb.right() + gpui::px(1.) && line.bottom() <= boxb.top(), "inside the column, over the composer: {line:?} {boxb:?}");
    assert!(!drawn(vcx, "agent-band-body"), "folded");
    click(&m, vcx, "agent-band-line");
    super::settle_layout(vcx, &["agent-band-body", "composer-box"]);
    let (body, boxb) = (b(vcx, "agent-band-body"), b(vcx, "composer-box"));
    assert!(body.size.height > line.size.height && body.bottom() <= boxb.top(), "open: the whole notice, still over the composer: {body:?} {boxb:?}");
}

/// Card #774: the arrow at the right of a step line opens and folds the group as the words do, in a short session and in a long one
/// (a worker's transcript), where the group is the last row and the list sits at the end.
#[gpui::test]
fn the_arrow_of_a_step_line_opens_and_folds_in_a_short_and_a_long_session(cx: &mut gpui::TestAppContext) {
    for (n, long, running) in [("short", false, false), ("long", true, false), ("running", false, true), ("long-running", true, true)] {
        let mut items = vec![];
        if long {
            for r in 0..60 {
                items.push(user(&format!("pergunta {r}")));
                items.push(agent(&format!("resposta {r}")));
            }
        }
        items.push(user("roda os testes"));
        items.push(Item::Tool(tool("execute", "cargo test", ToolStatus::Done)));
        items.push(Item::Tool(tool("execute", "cargo fmt", ToolStatus::Done)));
        items.push(Item::Tool(tool("execute", "cargo clippy", ToolStatus::Done)));
        if !running {
            items.push(agent("Pronto."));
        }
        let (m, vcx, _) = chat(cx, &format!("c774-{n}"), items, running, false, WIN, "steps-line");
        click(&m, vcx, "steps-arrow");
        super::settle_layout(vcx, &["steps-list"]);
        assert!(drawn(vcx, "steps-list"), "{n}: the click on the arrow opens the group");
        click(&m, vcx, "steps-arrow");
        assert!(!drawn(vcx, "steps-list"), "{n}: a second click on the arrow folds it");
        // The live line has no summary words, only the current step.
        click(&m, vcx, if running { "steps-line" } else { "steps-label" });
        super::settle_layout(vcx, &["steps-list"]);
        assert!(drawn(vcx, "steps-list"), "{n}: the words open it too");
    }
}

/// Card #774, the print's case: a worker's session opened from its card on the board. The arrow of its step line opens and folds the group.
#[gpui::test]
fn the_arrow_of_a_step_line_works_in_a_worker_session_opened_from_the_board(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/774-worker";
    let id = super::new_card(project, "corrigir a seta");
    let w = super::add_session(&m, vcx, "c774-worker", "worker", project);
    moe_host::store::with("test: lease", |db| db.lease(id, "c774-worker", None, None, Duration::from_secs(600))).unwrap();
    m.update(vcx, |m, _| {
        m.session_mut(w).unwrap().card_id = Some(id);
        m.ui.chat_look = true;
        let mut s = m.session_mut(w).unwrap();
        s.transcript_loaded = true;
        s.t.items = vec![user("roda"), Item::Tool(tool("execute", "cargo test", ToolStatus::Done)), Item::Tool(tool("execute", "cargo fmt", ToolStatus::Done)), Item::Tool(tool("execute", "cargo clippy", ToolStatus::Done)), agent("Pronto.")].into();
    });
    super::adopt_card(&m, vcx, id);
    m.update(vcx, |m, cx| m.open_board(project.into(), cx));
    settle(&m, vcx);
    let _ = super::board_cards(&m, vcx, project);
    for _ in 0..4 {
        vcx.executor().advance_clock(Duration::from_millis(300));
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }
    let at = b(vcx, format!("card-{id}").leak()).center();
    vcx.simulate_click(at, gpui::Modifiers::none());
    vcx.run_until_parked();
    settle(&m, vcx);
    assert_eq!(m.update(vcx, |m, _| m.door_current_id()), Some(w), "the card opened its worker");
    m.update(vcx, |m, cx| m.set_tab(moe_ui::tab::MainTab::Code, cx));
    vcx.simulate_resize(gpui::size(gpui::px(WIN.0), gpui::px(WIN.1)));
    let skey = m.update(vcx, |m, _| m.sessions().get(w).map(|s| s.key().to_string())).expect("the session is there");
    for _ in 0..60 {
        super::sync_mirror_of(&m, vcx, &[skey.as_str()]);
        frame(vcx);
        if drawn(vcx, "steps-line") {
            break;
        }
        settle(&m, vcx);
    }
    frames(&m, vcx, 3);
    assert!(drawn(vcx, "steps-line"), "the worker's step line is drawn");
    // The board that was left fades out closed to input for a moment: wait it out.
    vcx.executor().advance_clock(Duration::from_secs(2));
    frames(&m, vcx, 3);
    click(&m, vcx, "steps-arrow");
    super::settle_layout(vcx, &["steps-list"]);
    assert!(drawn(vcx, "steps-list"), "the arrow opens the group");
    click(&m, vcx, "steps-arrow");
    assert!(!drawn(vcx, "steps-list"), "and folds it");
}

/// Card #774: a lone tool line ("Ran <command> >") opens and folds from its arrow and from its words, finished or running.
#[gpui::test]
fn the_arrow_of_a_lone_tool_line_opens_and_folds(cx: &mut gpui::TestAppContext) {
    for (n, running) in [("done", false), ("running", true)] {
        let status = if running { ToolStatus::Running } else { ToolStatus::Done };
        let mut items = vec![user("roda"), Item::Tool(tool("execute", "cargo test", status))];
        if !running {
            items.push(agent("Pronto."));
        }
        let (m, vcx, _) = chat(cx, &format!("c774-lone-{n}"), items, running, false, WIN, "tool-line");
        let before = b(vcx, "tool-line").size.height;
        click(&m, vcx, "tool-arrow");
        super::settle_layout(vcx, &["tool-line"]);
        assert!(b(vcx, "tool-line").size.height >= before, "{n}: still drawn");
        let open_h = vcx.debug_bounds("tool-body").map(|x| x.size.height);
        assert!(open_h.is_some(), "{n}: the arrow opens the details");
        click(&m, vcx, "tool-arrow");
        // The body stays mounted while its height animates out (on the wall clock), so the fold is read from the state.
        assert!(m.update(vcx, |m, _| m.open.is_empty()), "{n}: and folds them");
    }
}

/// Card #774: in a long transcript of short rows (a worker's) the window shows more than `KEEP_OPEN_ROWS` rows, so the group the
/// person opens at the bottom is far from the top row. It must stay open: the fold of far groups is for groups out of sight.
#[gpui::test]
fn a_group_opened_in_view_stays_open_in_a_long_transcript_of_short_rows(cx: &mut gpui::TestAppContext) {
    let mut items = vec![user("começa")];
    for r in 0..40 {
        items.push(agent(&format!("passo {r}")));
        items.push(Item::Tool(tool("execute", &format!("cargo check {r}"), ToolStatus::Done)));
        items.push(Item::Tool(tool("execute", &format!("cargo fmt {r}"), ToolStatus::Done)));
    }
    items.push(agent("Pronto."));
    let (m, vcx, _) = chat(cx, "c774-dense", items, false, false, (1400., 2400.), "steps-line");
    click(&m, vcx, "steps-arrow");
    frames(&m, vcx, 5);
    assert!(drawn(vcx, "steps-list"), "the group opened in view stays open");
}
