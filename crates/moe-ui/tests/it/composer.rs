//! The box where a message is written, on screen: what is there in each state, where it is, and the keys. What becomes of the words is in
//! `src/composer_tests.rs`.

use moe_core::attach::FILE_MAX_BYTES;
use moe_kit::{GLYPH_LG, SP_2, SP_3, SP_4, TALK_W};
use moe_proto::{Command, Delivery};
use moe_ui::app::{State, Surface, app};
use moe_ui::fixture::{Scenario, TestHost, window};
use rune::{ElementInfo, Env, FileHandle, Key, KeyEvent, Mods, Runtime};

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
fn the_box_is_where_and_as_large_as_in_the_current_interface() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    let frame = rect(&rt, "composer");
    // As wide as the text of the conversation: the column, or what the window leaves of it.
    let room = rect(&rt, "talk-s1")[2] - 2.0 * SP_4;
    assert!((frame[2] - room.min(TALK_W)).abs() < 1.0, "{frame:?}");
    // One line: the buttons say how high it is.
    assert!(
        (frame[3] - (GLYPH_LG + 2.0 * SP_3)).abs() < 1.5,
        "{frame:?}"
    );
    let send = rect(&rt, "composer-send");
    let right = frame[0] + frame[2] - send[0] - send[2];
    assert!(
        (right - SP_3).abs() < 1.0 && (send[2] - GLYPH_LG).abs() < 0.5,
        "{send:?}"
    );
    // It grows with the words, upwards.
    write(&mut rt, "s1", "uma\nduas\ntrês");
    run(&mut rt, 1.0);
    let grown = rect(&rt, "composer");
    assert!(grown[1] < frame[1] && (grown[1] + grown[3] - frame[1] - frame[3]).abs() < 1.0);
    let low = rect(&rt, "composer-send");
    assert!((low[1] - send[1]).abs() < 1.0, "beside the last line");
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
    // From left to right as in the current interface.
    let row = [
        "composer-branch",
        "composer-machine",
        "composer-model",
        "composer-mode",
        "composer-ring",
    ];
    let starts = row.map(|key| rect(&rt, key)[0]);
    assert!(starts.is_sorted(), "{starts:?}");
    let ring = rect(&rt, "composer-ring");
    assert!((ring[0] + ring[2] - (chin[0] + chin[2])).abs() < SP_2);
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

/// Cards MOE-1385 and MOE-1411: whose the conversation is, and where the builds and the tests of its project run, of the same computers.
#[test]
fn the_menu_of_the_computers_has_the_owner_and_the_place_of_the_tasks() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    let open = |rt: &mut Runtime<State>| {
        rt.click("composer-machine");
        run(rt, 0.5);
    };
    let project = rt.state.model.session("s1").unwrap().cwd.clone();
    open(&mut rt);
    for key in ["machine-owner", "tasks-on-0", "tasks-on-1", "machine-set"] {
        assert!(part(&rt, key).is_some(), "{key}");
    }
    assert!(says(&rt, "Dona da sessão") && says(&rt, "Claude Code roda aqui"));
    assert!(says(&rt, "Tarefas e compilação") && says(&rt, "oficina"));
    let put = |machine: Option<&str>| Command::SetTaskPlace {
        project: project.clone(),
        machine: machine.map(Into::into),
    };
    // The one that is picked already is not asked for again.
    rt.click("tasks-on-0");
    run(&mut rt, 0.5);
    assert_eq!(host.wrote(), []);
    if part(&rt, "tasks-on-1").is_none() {
        open(&mut rt);
    }
    let pick = |rt: &mut Runtime<State>, key: &str| {
        rt.click(key);
        run(rt, 0.5);
        rt.click("set-sure-yes");
        run(rt, 0.5);
    };
    pick(&mut rt, "tasks-on-1");
    assert_eq!(host.wrote(), [put(Some("oficina"))]);
    assert!(says(&rt, "Este Mac · tarefas em oficina"));
    open(&mut rt);
    pick(&mut rt, "tasks-on-0");
    assert_eq!(host.wrote()[1..], [put(None)]);
    assert!(!says(&rt, "tarefas em oficina"));
    // From another device they are only told: the Host would refuse it.
    rt.update(|s, _| s.model.local = false);
    open(&mut rt);
    assert!(says(&rt, "Só dá para trocar no próprio computador"));
    rt.click("tasks-on-1");
    run(&mut rt, 0.5);
    assert_eq!(host.wrote().len(), 2);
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
    // What is sent is in the conversation at once, before the Host says anything (card MOE-823).
    rt.update(|s, _| s.surface = None);
    host.set(Scenario::HoldsWrites);
    rt.click("composer-send");
    rt.frame(FRAME);
    let id = rt.state.model.leaving("s1").next().unwrap().0;
    assert!(part(&rt, &format!("picture-open-leaving-pictures-{id}")).is_some());
    assert!(says(&rt, "[Arquivo]"), "the file is told");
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
    // A conversation about no project is one of the old ones, listed in the Hub.
    rt.update(|s, _| s.surface = Some(moe_ui::app::Surface::OldChats));
    run(&mut rt, 0.5);
    rt.click("old-chat-s0");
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
        let last = moe_ui::artifacts::all(s).pop().map(|(_, a)| a.id.clone());
        moe_ui::artifacts::show(s, last.expect("there is one"), None);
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
fn a_plan_comes_beside_the_conversation_and_is_answered_there() {
    let host = TestHost::new(Scenario::Plan);
    // As tall as the plan, so that all of it is in sight.
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 2000.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.click("session-s1");
    run(&mut rt, 1.8);
    assert!(
        says(&rt, "Nada começa antes do seu sim."),
        "it came by itself"
    );
    assert!(
        part(&rt, "artifact-go").is_none(),
        "a plan has its own answers"
    );
    // What it leaves to choose is picked where it is written, and the recommended one is picked already.
    let on = |rt: &Runtime<State>| {
        let (at, a) = moe_ui::artifacts::shown(&rt.state).unwrap();
        moe_ui::artifacts::picks(&rt.state, "s1", at, a)
    };
    assert!(says(&rt, "Avisar quem comprou?") && says(&rt, "Recomendado"));
    assert_eq!(on(&rt), [Some(0)]);
    rt.click("artifact-pick-0-1");
    run(&mut rt, 0.2);
    assert_eq!(on(&rt), [Some(1)]);
    rt.click("artifact-note");
    rt.key(KeyEvent::from(Key::Text("só os de maio".into())));
    run(&mut rt, 0.2);
    rt.click("artifact-start");
    run(&mut rt, 0.8);
    let said = "Pode começar #40. Com isto: só os de maio\n\nO que eu escolhi:\n- Avisar quem comprou? Avisar depois da troca";
    let answer = Command::AnswerPlan {
        session_id: "s1".into(),
        index: 5,
        go: true,
        message: said.into(),
        picks: vec!["Avisar depois da troca".into()],
    };
    assert_eq!(host.wrote(), [answer]);
    assert!(says(&rt, "Você aprovou às "));
    assert!(part(&rt, "artifact-start").is_none(), "a yes is given once");
    assert!(!says(&rt, "só os de maio"), "the Host has the words");
}

/// MOE-1589: the plan beside a conversation says which issue it is, and takes to its page.
#[test]
fn a_plan_says_which_issue_it_is_and_takes_to_its_page() {
    let host = TestHost::new(Scenario::Plan);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 2000.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.click("session-s1");
    run(&mut rt, 1.8);
    assert!(says(&rt, "Issue #40") && says(&rt, "Pode começar #40"));
    rt.click("artifact-issue");
    run(&mut rt, 1.0);
    assert_eq!(moe_ui::board::page(&rt.state), Some(40));
}

#[test]
fn a_plan_that_was_closed_stays_closed() {
    let host = TestHost::new(Scenario::Plan);
    let mut rt = opened(&host, "s1");
    run(&mut rt, 0.8);
    rt.update(|s, _| moe_ui::panel::close(s, moe_core::tiles::Pane::Artifact));
    run(&mut rt, 0.8);
    assert!(part(&rt, "artifact-start").is_none());
    // Where there is no room beside the conversation it does not cover it.
    let mut state = window(vec![host.named("Exemplo")]);
    let scenes = app(window(vec![host.named("Exemplo")])).spec.scenes;
    scenes.iter().find(|s| s.0 == "plan-review").unwrap().1(&mut state);
    let mut rt = app(state).headless_runtime((390.0, 800.0), Env::new(false, 1.0));
    run(&mut rt, 1.0);
    assert!(part(&rt, "artifact-start").is_none());
    assert!(says(&rt, "Espera por você"));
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

#[test]
fn without_the_panel_of_the_system_it_says_so_and_asks_for_nothing() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    rt.update(|s, _| s.picker = Some(|| false));
    rt.click("composer-attach");
    run(&mut rt, 0.3);
    assert!(says(&rt, "não abriu a janela de escolher arquivos"));
}

/// A browser's picker answers with handles. What is read comes back from a thread, so it is waited for.
fn picked(rt: &mut Runtime<State>, files: Vec<FileHandle>, words: &str) {
    rt.resolve_file_dialog_handles(Some(files)).unwrap();
    for _ in 0..500 {
        run(rt, FRAME);
        // Its name is there while it is read, when nothing can be sent yet.
        let draft = rt.state.model.draft();
        if says(rt, words) && draft.is_none_or(|d| d.reading.is_empty()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("never said {words}");
}

fn asking(host: &TestHost) -> Runtime<State> {
    let mut rt = opened(host, "s1");
    rt.update(|s, _| s.handles = true);
    rt.click("composer-attach");
    run(&mut rt, 0.1);
    rt
}

#[test]
fn a_picked_handle_is_attached_and_one_too_large_is_refused_in_words() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = asking(&host);
    let small = FileHandle::from_bytes("nota.txt", b"oi".to_vec());
    picked(&mut rt, vec![small], "nota.txt");
    rt.click("composer-send");
    run(&mut rt, 0.3);
    let uploaded =
        |c: &Command| matches!(c, Command::UploadFile { name, .. } if name == "nota.txt");
    assert!(host.wrote().iter().any(uploaded));

    rt.click("composer-attach");
    run(&mut rt, 0.1);
    let large = FileHandle::from_bytes("grande.bin", vec![0; FILE_MAX_BYTES + 1]);
    picked(&mut rt, vec![large], "grande.bin: tem mais de 8 MB");
}

#[test]
fn what_was_picked_for_one_conversation_does_not_go_to_another() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = asking(&host);
    rt.click("session-s2");
    run(&mut rt, 1.0);
    let file = FileHandle::from_bytes("nota.txt", b"oi".to_vec());
    rt.resolve_file_dialog_handles(Some(vec![file])).unwrap();
    run(&mut rt, 0.3);
    assert!(!says(&rt, "nota.txt"));
    rt.click("session-s1");
    run(&mut rt, 1.0);
    assert!(!says(&rt, "nota.txt"));
}

#[test]
fn what_is_sent_to_an_agent_that_starts_says_that_it_waits_for_it() {
    let host = TestHost::new(Scenario::Starting);
    let mut rt = opened(&host, "s0");
    write(&mut rt, "s0", "comece por aqui");
    rt.click("composer-send");
    run(&mut rt, 1.0);
    assert!(part(&rt, "queued-100").is_some(), "{:?}", rt.elements());
    let all = format!("{:?}", rt.elements());
    assert!(all.contains("Esperando para iniciar o agente") && !all.contains("Na fila"));
    // It goes by itself when the agent is there.
    assert!(part(&rt, "queue-now-100").is_none() && part(&rt, "queue-remove-100").is_some());
}

#[test]
fn what_is_sent_to_a_sleeping_agent_waits_in_the_conversation() {
    let host = TestHost::new(Scenario::Asleep);
    let mut rt = opened(&host, "s1");
    write(&mut rt, "s1", "depois do limite");
    rt.click("composer-send");
    run(&mut rt, 1.0);
    assert!(part(&rt, "queued-100").is_some(), "{:?}", rt.elements());
    let all = rt.elements();
    let says = |words: &str| {
        all.iter()
            .any(|e| format!("{:?} {:?}", e.label, e.text).contains(words))
    };
    assert!(says("Vai às ") && !says("Na fila"), "it says when it goes");
    // There is nothing to send it into; it can still be changed or deleted.
    assert!(part(&rt, "queue-now-100").is_none());
    assert!(part(&rt, "queue-edit-100").is_some() && part(&rt, "queue-remove-100").is_some());
}
