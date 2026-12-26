//! The box where a message is written, on screen: what is there in each state, where it is, and the keys. What becomes of the words is in
//! `src/composer_tests.rs`.

use moe_kit::{GLYPH_LG, LEAD_MD, SP_2, SP_4, TALK_W};
use moe_proto::{Command, Delivery};
use moe_rune::app::{State, Surface, app};
use moe_rune::fixture::{Scenario, TestHost, window};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn opened(host: &TestHost, session: &str) -> Runtime<State> {
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.click(&format!("session-{session}"));
    run(&mut rt, 1.0);
    rt
}

fn part(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let all = rt.elements();
    all.iter().find(|e| e.key.as_deref() == Some(key)).cloned()
}

#[track_caller]
fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    part(rt, key).unwrap_or_else(|| panic!("no {key}")).rect
}

fn write(rt: &mut Runtime<State>, session: &str, words: &str) {
    rt.click(&format!("composer-text-{session}"));
    rt.key(KeyEvent::from(Key::Text(words.into())));
    run(rt, 0.3);
}

fn sent(host: &TestHost) -> Vec<(String, Option<Delivery>)> {
    let all = host.wrote().into_iter();
    all.filter_map(|c| match c {
        Command::Send {
            message, priority, ..
        } => Some((message, priority)),
        _ => None,
    })
    .collect()
}

#[test]
fn the_box_is_as_wide_as_the_words_and_has_a_row_of_buttons_under_its_own() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    let frame = rect(&rt, "composer");
    // As wide as the text of the conversation: the column, or what the window leaves of it.
    let room = rect(&rt, "talk-s1")[2] - 2.0 * SP_4;
    assert!((frame[2] - room.min(TALK_W)).abs() < 1.0, "{frame:?}");
    // One line of words, and the row of what is pressed.
    let high = SP_4 + LEAD_MD + SP_2 + GLYPH_LG + SP_2;
    assert!((frame[3] - high).abs() < 1.5, "{frame:?}");
    let send = rect(&rt, "composer-send");
    let right = frame[0] + frame[2] - send[0] - send[2];
    assert!(
        (right - SP_2).abs() < 1.0 && (send[2] - GLYPH_LG).abs() < 0.5,
        "{send:?}"
    );
    // It grows with the words, upwards.
    write(&mut rt, "s1", "uma\nduas\ntrês");
    run(&mut rt, 1.0);
    let grown = rect(&rt, "composer");
    assert!(grown[1] < frame[1] && (grown[1] + grown[3] - frame[1] - frame[3]).abs() < 1.0);
    let low = rect(&rt, "composer-send");
    assert!((low[1] - send[1]).abs() < 1.0, "at the foot of the box");
}

#[test]
fn return_sends_shift_return_breaks_the_line_and_the_button_does_the_same() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    write(&mut rt, "s1", "olá, à ação");
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: shift,
    });
    rt.key(KeyEvent::from(Key::Text("fim".into())));
    rt.key(KeyEvent::from(Key::Enter));
    run(&mut rt, 0.3);
    write(&mut rt, "s1", "outra");
    rt.click("composer-send");
    run(&mut rt, 0.3);
    assert_eq!(
        sent(&host),
        [("olá, à ação\nfim".into(), None), ("outra".into(), None)]
    );
    // Empty, the button does nothing.
    rt.click("composer-send");
    assert_eq!(sent(&host).len(), 2);
}

#[test]
fn while_the_agent_works_there_is_a_stop_and_a_message_joins_or_waits() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s0");
    assert!(part(&rt, "composer-stop").is_some() && part(&rt, "composer-send").is_none());
    write(&mut rt, "s0", "agora");
    assert!(part(&rt, "composer-send").is_some());
    rt.key(KeyEvent::from(Key::Enter));
    run(&mut rt, 0.1);
    write(&mut rt, "s0", "depois");
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: cmd,
    });
    run(&mut rt, 0.1);
    assert_eq!(
        sent(&host),
        [
            ("agora".into(), Some(Delivery::Next)),
            ("depois".into(), Some(Delivery::Later))
        ]
    );
}

#[test]
fn a_message_on_its_way_is_seen_under_the_words() {
    let host = TestHost::new(Scenario::HoldsWrites);
    let mut rt = opened(&host, "s1");
    write(&mut rt, "s1", "a caminho");
    rt.key(KeyEvent::from(Key::Enter));
    run(&mut rt, 0.5);
    let there = |rt: &Runtime<State>, words: &str| {
        let all = rt.elements();
        all.iter().any(|e| e.text.as_deref() == Some(words))
    };
    assert!(there(&rt, "a caminho") && there(&rt, "Enviando"));
    host.set(Scenario::Refuses);
    host.release(false);
    run(&mut rt, 0.5);
    assert!(!there(&rt, "Enviando") && there(&rt, "A mensagem não foi enviada"));
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    let all = rt.elements();
    let said = |t: &Option<String>| t.as_deref().is_some_and(|t| t.contains(words));
    all.iter().any(|e| said(&e.text) || said(&e.label))
}

#[test]
fn the_row_under_the_box_says_where_and_with_what_the_conversation_runs() {
    let host = TestHost::new(Scenario::Ready);
    let rt = opened(&host, "s1");
    let (frame, chin) = (rect(&rt, "composer"), rect(&rt, "composer-chin"));
    assert!((chin[1] - (frame[1] + frame[3]) - SP_2).abs() < 1.0);
    assert!((chin[3] - GLYPH_LG).abs() < 0.5);
    let in_order = |row: &[&str]| {
        let starts: Vec<f32> = row.iter().map(|key| rect(&rt, key)[0]).collect();
        assert!(starts.is_sorted(), "{starts:?}");
    };
    in_order(&["composer-folder", "composer-branch", "composer-machine"]);
    // What runs it is inside the box, in one row with what is pressed, under words as wide as the box.
    let inside = [
        "composer-attach",
        "composer-model",
        "composer-mode",
        "composer-ring",
        "composer-send",
    ];
    in_order(&inside);
    let field = rect(&rt, "composer-text-s1");
    for key in inside {
        let r = rect(&rt, key);
        assert!(
            r[1] >= field[1] + field[3] && r[1] + r[3] <= frame[1] + frame[3],
            "{key}"
        );
    }
    for words in ["main", "Modelo grande  Alto", "Manual", "25% usado"] {
        assert!(says(&rt, words), "{words}");
    }
}

#[test]
fn the_ring_tells_what_fills_the_window_while_the_pointer_is_on_it() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    assert!(!says(&rt, "Janela de contexto"));
    let ring = rect(&rt, "composer-ring");
    rt.pointer_move(ring[0] + ring[2] / 2.0, ring[1] + ring[3] / 2.0);
    run(&mut rt, 0.5);
    for words in [
        "Janela de contexto",
        "50.0k / 200.0k",
        "Ferramentas MCP",
        "4.5%",
        "—",
        "a partir de 100.0k",
        "Sessão (5h)",
        "42%",
        "$1.25 · 320.0k tokens · 12 turnos",
    ] {
        assert!(says(&rt, words), "{words}");
    }
    let all = rt.elements();
    let at = |words: &str| {
        let said = all.iter().find(|e| e.text.as_deref() == Some(words));
        said.unwrap_or_else(|| panic!("no {words}")).rect
    };
    let title = at("Janela de contexto");
    // Both are at the end of their line: a long first line goes on in the next one instead of leaving the panel.
    let (tokens, limit) = (at("50.0k / 200.0k"), at("42%"));
    let end = limit[0] + limit[2] + 1.0;
    assert!(tokens[0] + tokens[2] <= end, "{tokens:?} {limit:?}");
    assert!(title[1] + title[3] < ring[1], "{title:?} {ring:?}");
    rt.pointer_move(ring[0] - 400.0, ring[1] - 400.0);
    run(&mut rt, 0.5);
    assert!(!says(&rt, "Janela de contexto"));
}

#[test]
fn a_menu_opens_over_the_row_and_what_is_picked_leaves() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    rt.click("composer-mode");
    run(&mut rt, 0.5);
    let (menu, row) = (rect(&rt, "mode-menu"), rect(&rt, "composer-mode"));
    assert!(menu[1] + menu[3] <= row[1] + 1.0, "{menu:?} {row:?}");
    assert!(says(&rt, "Criar um plano antes de fazer alterações"));
    rt.click("mode-plan");
    run(&mut rt, 0.5);
    rt.click("composer-model");
    run(&mut rt, 0.5);
    // It began, so another engine is another conversation.
    assert!(says(&rt, "Migrar para…") && says(&rt, "Codex"));
    rt.click("model-leve");
    run(&mut rt, 0.5);
    let wrote = host.wrote();
    let [
        Command::SetPermMode { mode, .. },
        Command::SetSessionModel {
            agent,
            model,
            effort,
            ..
        },
    ] = &wrote[..]
    else {
        panic!("{wrote:?}");
    };
    assert_eq!(mode, "plan");
    // The new model takes no effort, so none is asked for.
    let model = model.as_deref();
    assert_eq!((agent, model, effort), (&None, Some("leve"), &None));
    assert!(says(&rt, "Planejamento") && part(&rt, "model-menu").is_none());
}

#[test]
fn where_the_tasks_run_is_picked_in_two_clicks() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    rt.click("composer-machine");
    run(&mut rt, 0.5);
    rt.click("tasks-1");
    run(&mut rt, 0.5);
    let wrote = host.wrote();
    assert!(
        matches!(&wrote[..], [Command::SetTaskPlace { machine: Some(m), .. }] if m == "oficina"),
        "{wrote:?}"
    );
    assert!(says(&rt, "Tarefas em oficina"));
}

#[test]
fn the_keys_go_to_the_list_over_the_box_while_it_is_open() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    write(&mut rt, "s1", "/");
    run(&mut rt, 0.5);
    let (list, frame) = (rect(&rt, "composer-offered"), rect(&rt, "composer"));
    assert!((list[2] - frame[2]).abs() < 1.0, "{list:?} {frame:?}");
    assert!((list[1] + list[3] + SP_2 - frame[1]).abs() < 1.5);
    let written = |rt: &Runtime<State>| rt.state.model.draft().unwrap().text.text.clone();
    rt.key(KeyEvent::from(Key::Down));
    run(&mut rt, 0.2);
    rt.key(KeyEvent::from(Key::Enter));
    run(&mut rt, 0.5);
    assert_eq!(written(&rt), "/remember ");
    assert!(part(&rt, "composer-offered").is_none());
    // The pointer picks too, and the box goes on having the keyboard.
    write(&mut rt, "s1", "x @man");
    run(&mut rt, 0.5);
    rt.click("offered-option-0");
    run(&mut rt, 0.5);
    rt.key(KeyEvent::from(Key::Text("fim".into())));
    run(&mut rt, 0.2);
    assert_eq!(written(&rt), "/remember x @docs/manual.md fim");
    // Escape closes it and does no more; so does a press elsewhere.
    for shut in [true, false] {
        write(&mut rt, "s1", " @man");
        run(&mut rt, 0.5);
        assert!(part(&rt, "composer-offered").is_some());
        if shut {
            rt.key(KeyEvent::from(Key::Escape));
        } else {
            rt.click("item-4999");
        }
        run(&mut rt, 0.5);
        assert!(part(&rt, "composer-offered").is_none(), "{shut}");
    }
    assert_eq!(host.wrote(), []);
}

#[test]
fn the_map_is_put_in_the_box() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    write(&mut rt, "s1", "/map");
    // The first Return picks the command, the second does it.
    for _ in 0..2 {
        rt.key(KeyEvent::from(Key::Enter));
        run(&mut rt, 1.0);
    }
    rt.click("map-insert");
    run(&mut rt, 0.5);
    let text = &rt.state.model.draft().unwrap().text.text;
    assert!(text.starts_with("[Symbol Map]\nsrc/main.rs"), "{text}");
    assert!(part(&rt, "map-insert").is_none());
}

#[test]
fn files_are_dropped_and_pasted_over_the_box_and_taken_out_again() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    let dir = scratch();
    let paths = ["um.txt", "dois.txt"].map(|n| dir.join(n));
    for path in &paths {
        std::fs::write(path, "olá").unwrap();
    }
    let add = rect(&rt, "composer-attach");
    assert!((add[2] - GLYPH_LG).abs() < 0.5 && (add[3] - GLYPH_LG).abs() < 0.5);
    let empty = rect(&rt, "composer");
    let [x, y, w, h] = empty;
    rt.drag_files(vec![paths[0].clone()], Some((x + w / 2.0, y + h / 2.0)));
    run(&mut rt, 0.2);
    rt.drop_files(vec![paths[0].clone()], Some((x + w / 2.0, y + h / 2.0)));
    let files = |rt: &Runtime<State>| rt.state.model.draft().unwrap().files.len();
    let until = |rt: &mut Runtime<State>, n: usize| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while files(rt) != n || !rt.state.model.draft().unwrap().reading.is_empty() {
            assert!(std::time::Instant::now() < end, "never {n} files");
            rt.frame(FRAME);
        }
        run(rt, 0.5);
    };
    until(&mut rt, 1);
    // The box grows by the row of what is attached, over the words.
    assert!(rect(&rt, "composer")[3] > empty[3] + GLYPH_LG);
    assert!(rect(&rt, "composer-attached")[1] < rect(&rt, "composer-attach")[1]);
    // The files win over the text that comes with them.
    rt.click("composer-text-s1");
    let copied = rune::ClipboardContent::new("/um/caminho");
    rt.paste_content(copied.with_files([paths[1].clone()]));
    until(&mut rt, 2);
    assert_eq!(rt.state.model.draft().unwrap().text.text, "");
    rt.click("detach-0");
    run(&mut rt, 0.5);
    let left = &rt.state.model.draft().unwrap().files;
    assert_eq!(
        left.iter().map(|f| &*f.name).collect::<Vec<_>>(),
        ["dois.txt"]
    );
    // A picture is seen large when it is pressed.
    let png = dir.join("tres.png");
    std::fs::write(&png, moe_core::Img::unavailable().bytes).unwrap();
    rt.drop_files(vec![png], Some((x + w / 2.0, y + h / 2.0)));
    until(&mut rt, 1);
    assert_eq!(rt.state.model.draft().unwrap().images.len(), 1);
    rt.click("picture-open-attached-0");
    run(&mut rt, 0.5);
    assert_eq!(rt.state.surface, Some(Surface::Picture));
    std::fs::remove_dir_all(dir).unwrap();
}

fn scratch() -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("attached");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Presses "Reply" on this message as a person does: over the message, which shows its bar, and up to the button, whose upper half is outside
/// of the message.
fn answer(rt: &mut Runtime<State>, at: usize) {
    let middle = |[x, y, w, h]: [f32; 4]| (x + w / 2.0, y + h / 2.0);
    let from = middle(rect(rt, &format!("group-{at}")));
    let to = middle(rect(rt, &format!("group-reply-{at}")));
    let to = (to.0, to.1 - 8.0);
    for step in 0..=10 {
        let part = step as f32 / 10.0;
        rt.pointer_move(
            from.0 + (to.0 - from.0) * part,
            from.1 + (to.1 - from.1) * part,
        );
        run(rt, 0.05);
    }
    rt.pointer_down(to.0, to.1);
    rt.pointer_up(to.0, to.1);
    run(rt, 0.5);
}

#[test]
fn answering_a_message_of_a_group_shows_what_is_answered_over_the_box() {
    let host = TestHost::new(Scenario::Group);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    // It is in the list of chats: the first half of the switch.
    let [x, y, w, h] = rect(&rt, "tabs");
    rt.pointer_down(x + w / 4.0, y + h / 2.0);
    rt.pointer_up(x + w / 4.0, y + h / 2.0);
    run(&mut rt, 0.5);
    rt.click("session-s0");
    run(&mut rt, 1.0);
    answer(&mut rt, 3);
    let (bar, frame) = (rect(&rt, "composer-strip"), rect(&rt, "composer"));
    assert!(part(&rt, "reply-bar").is_some());
    assert!((bar[1] + bar[3] + SP_2 - frame[1]).abs() < 1.0 && (bar[2] - frame[2]).abs() < 1.0);
    // The keyboard is in the box already.
    rt.key(KeyEvent::from(Key::Text("ok".into())));
    rt.key(KeyEvent::from(Key::Enter));
    run(&mut rt, 1.0);
    let message = "> ↪ proj-a: Fui eu: troquei a cor do botão.\nok";
    assert_eq!(sent(&host).pop().unwrap().0, message);
    assert!(part(&rt, "reply-bar").is_none());
    answer(&mut rt, 2);
    assert!(part(&rt, "reply-bar").is_some());
    rt.click("reply-cancel");
    run(&mut rt, 0.5);
    assert!(part(&rt, "reply-bar").is_none());
}

#[test]
fn what_is_said_of_a_deliverable_goes_to_the_agent_with_its_name() {
    let host = TestHost::new(Scenario::Artifacts);
    let mut rt = opened(&host, "s1");
    rt.update(|s, _| {
        let last = moe_rune::artifacts::all(s).pop().map(|(_, a)| a.id.clone());
        moe_rune::artifacts::show(s, last.expect("there is one"), None);
    });
    run(&mut rt, 0.8);
    let off = part(&rt, "artifact-note-send").unwrap().disabled;
    assert!(off, "there is nothing to send yet");
    rt.click("artifact-note");
    rt.key(KeyEvent::from(Key::Text("troque a cor".into())));
    run(&mut rt, 0.2);
    rt.click("artifact-note-send");
    run(&mut rt, 0.3);
    rt.click("artifact-go");
    run(&mut rt, 0.3);
    let said: Vec<String> = sent(&host).into_iter().map(|(said, _)| said).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said[0].starts_with("Sobre \"") && said[0].ends_with(": troque a cor"),
        "{said:?}"
    );
    assert!(
        said[1].starts_with("Aprovei \"") && said[1].ends_with("Pode seguir."),
        "{said:?}"
    );
}

#[test]
fn what_a_turn_changed_is_said_when_it_ends_with_the_way_to_look_at_it() {
    let host = TestHost::new(Scenario::Artifacts);
    let rt = opened(&host, "s0");
    assert!(part(&rt, "changed").is_none(), "it still works");
    let mut rt = opened(&host.at_rest(), "s0");
    assert!(says(&rt, "2 arquivos mudaram") && says(&rt, "+3") && says(&rt, "−1"));
    rt.click("changed-review");
    run(&mut rt, 0.8);
    assert!(part(&rt, "page-changes-s0").is_some());
}
