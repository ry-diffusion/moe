//! What a conversation shows, each kind of item in its states, and that what is being read stays where it is. The words are the ones the
//! current interface shows for the same items (`moe-ui`: `items.rs`, `tools.rs`, `task_card.rs`), written here so that neither can drift.

use moe_core::last_view::ScrollMark;
use moe_kit::SP_3;
use moe_proto::{Command, Event, Item, QueuedAction, SessionStatus};
use moe_ui::app::{State, app};
use moe_ui::fixture::{ITEMS, Scenario, TestHost, window as state_of};
use moe_ui::watch::Place;
use rune::{Env, Runtime, TouchPhase};

const FRAME: f64 = 1.0 / 60.0;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn opened(host: &TestHost, page: usize, high: f32) -> Runtime<State> {
    let mut state = state_of(vec![host.named("Exemplo")]);
    state.model.page = page;
    let mut rt = app(state).headless_runtime((1200.0, high), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.click("session-s0");
    run(&mut rt, 1.0);
    rt
}

fn dump(rt: &Runtime<State>) -> String {
    let one = |e: &rune::ElementInfo| format!("{:?} {:?} {:?}\n", e.key, e.label, e.text);
    rt.elements().iter().map(one).collect()
}

/// Tall enough for the whole conversation of a scenario.
fn whole(scenario: Scenario) -> Runtime<State> {
    opened(&TestHost::new(scenario), ITEMS, 6000.0)
}

fn says(rt: &Runtime<State>, all: &[&str]) {
    let there = dump(rt);
    for what in all {
        assert!(there.contains(what), "{what} missing:\n{there}");
    }
}

fn says_none(rt: &Runtime<State>, all: &[&str]) {
    let there = dump(rt);
    for what in all {
        assert!(!there.contains(what), "{what} is there:\n{there}");
    }
}

/// Card MOE-1429: what the agent wrote that a command is for names the thought before several of them, and what it is thinking about after.
#[test]
fn a_thought_and_the_activity_say_the_step_they_are_of() {
    let rt = whole(Scenario::Thinking);
    let step = "Ver o que há na vitrine";
    let of = |key: &str| {
        let all = rt.elements();
        let inside = all.iter().filter(|e| e.path.contains(key));
        inside.filter(|e| e.text.as_deref() == Some(step)).count()
    };
    assert_eq!((of("thought-4"), of("thinking")), (1, 1), "{}", dump(&rt));
    // One with no step after it keeps its own first line.
    says(&rt, &["Pensou por 4s", "Uma saudação."]);
}

#[test]
fn tools_diffs_pictures_and_subagents_say_what_they_say_today() {
    let mut rt = whole(Scenario::Steps);
    // Closed: what was done, never what came of it.
    says(&rt, &["Executou 1 comando, leu loja.rs"]);
    says(&rt, &["Editou", "src/loja.rs", "+3", "−1"]);
    says(&rt, &["Mate terminou", "Procurar os usos", "Passos · 3"]);
    says(
        &rt,
        &[
            "Falha ao executar",
            "Falhou",
            "Executando",
            "cargo test --all",
        ],
    );
    says_none(
        &rt,
        &["Entrada", "Saída", "erro: não compila", "Achei dois"],
    );
    for part in [
        "steps-1", "tool-1", "tool-4", "tool-6", "tool-8", "tool-11", "steps-13", "tool-13",
        "tool-14", "tool-16",
    ] {
        rt.click(part);
        run(&mut rt, 0.5);
    }
    says(&rt, &["Entrada", "~/…/proj-a $ ls", "Saída", "Cargo.toml"]);
    // A change has the number of each line and what is around it.
    says(
        &rt,
        &[
            "98",
            "fn total() -> u32 {",
            "-     let frete = 7;",
            "100",
            "+     let taxa = 2;",
            "102",
        ],
    );
    says(&rt, &["src/novo.rs", "+ fn novo() {}"]);
    says(&rt, &["Imagem 1"]);
    says(&rt, &["Grep", "Bash", "Achei dois lugares."]);
    says(&rt, &["erro: não compila", "Aguardando o resultado"]);
    // A script is its code, with no line of a shell around it, and what it read is there (MOE-1483, MOE-1481).
    says(&rt, &["const loja = await file(", "fn loja() {"]);
    says_none(&rt, &["$ const"]);
    // Closed again, all of it goes.
    rt.click("tool-11");
    run(&mut rt, 0.5);
    says_none(&rt, &["erro: não compila"]);
}

#[test]
fn runs_and_what_was_done_on_the_board_are_cards() {
    let rt = whole(Scenario::Cards);
    says(
        &rt,
        &["EXA-12 movido", "Medir a rolagem da lista", "Verificando"],
    );
    says(&rt, &["Não deu pra mover issue", "Movendo EXA-12…"]);
    says(&rt, &["Fazendo", "Pronta", "conferido"]);
    says(
        &rt,
        &["Testando", "1116/2232", "1m 12s", "-p proj-a", "Clippy"],
    );
    says(&rt, &["Na fila de Test: 2º (atrás do PRB-31)", "+2"]);
    says(
        &rt,
        &[
            "2212 passaram, 20 pulados",
            "error[E0308]: mismatched types",
            "e mais 1",
        ],
    );
    says(&rt, &["nextest terminou em 3m 31s"]);
}

#[test]
fn everything_else_says_what_it_says_today() {
    let mut rt = whole(Scenario::Things);
    says(
        &rt,
        &[
            "Primeira parte",
            "Instruções do orquestrador",
            "Mostrar mais",
        ],
    );
    says(
        &rt,
        &["dados.csv", "Pensou por 1min 5s", "Pensei no caminho."],
    );
    says(&rt, &["Mudar", "1/3 etapas", "Vendas", "Flowchart", "Fim."]);
    says(
        &rt,
        &["Permitir · cargo test", "Azul", "Aguardando a sua resposta"],
    );
    says(
        &rt,
        &[
            "arquivos mudaram sem checagem",
            "Botão",
            "Carrinho › Botão",
            "Detalhes indisponíveis, só a prévia",
            "Visitas, seg: 3, ter: 9, qua: 5",
            "Origem, busca: 60, rede: 30, outros: 10",
            "painel",
            "As telas",
            "nota.pdf",
        ],
    );
    says(
        &rt,
        &["Revisor", "Está certo.", "Passou de claude para codex"],
    );
    says(&rt, &["Sessão compactada · economizou 130.0k tokens"]);
    says(
        &rt,
        &[
            "Limite de uso atingido",
            "Volta às 21:00.",
            "Erro de conexão",
        ],
    );
    says(
        &rt,
        &["Guardando tudo o que importa para o Codex continuar…"],
    );
    // A picture that did not come is a card like the other files.
    says(&rt, &["sumiu.png"]);
    says_none(&rt, &["Com calma.", "E em outro.", "Conferir tudo"]);
    for part in ["told-1", "more-2", "thought-3", "plan-4"] {
        rt.click(part);
        run(&mut rt, 0.5);
    }
    says(
        &rt,
        &[
            "Com calma.",
            "Mostrar menos",
            "E em outro.",
            "Conferir tudo",
        ],
    );
}

#[test]
fn the_agent_at_work_says_so_and_with_reduce_motion_it_stands_still() {
    for reduced in [false, true] {
        let host = TestHost::new(Scenario::Thinking);
        let mut state = state_of(vec![host.named("Exemplo")]);
        state.reduce_motion = reduced;
        let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
        run(&mut rt, 0.1);
        rt.click("session-s0");
        run(&mut rt, 1.0);
        says(&rt, &["\"thinking\""]);
        // The word changes in both, but its wake is seconds away: what moves asks for the next frame.
        let next = rt.wake_deadline().map(|at| at - rt.clock());
        let moves = rt.animating() || next.is_some_and(|secs| secs < 0.1);
        assert_eq!(moves, !reduced, "the next frame in {next:?}");
        let words = Item::Agent {
            text: "Já vou".into(),
            images: vec![],
        };
        host.emit(Event::ItemAppended {
            session_id: "s0".into(),
            index: 7,
            item: words,
        });
        run(&mut rt, 1.0);
        says(&rt, &["Já vou"]);
        says_none(&rt, &["\"thinking\""]);
    }
}

#[test]
fn an_agent_that_starts_says_so_under_the_last_item_and_in_an_empty_conversation() {
    const STARTS: &str = "Iniciando Claude Code…";
    let status = |host: &TestHost, status| {
        host.emit(Event::StatusChanged {
            session_id: "s0".into(),
            status,
        });
    };
    for scenario in [Scenario::Starting, Scenario::ConversationEmpty] {
        let host = TestHost::new(scenario);
        let mut rt = opened(&host, ITEMS, 800.0);
        for (now, starts) in [
            (SessionStatus::Closed, false),
            (SessionStatus::Connecting, true),
            (SessionStatus::Closed, false),
        ] {
            status(&host, now);
            run(&mut rt, 1.0);
            let check = if starts { says } else { says_none };
            check(&rt, &[STARTS, "\"thinking\""]);
        }
    }
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let all = rt.elements();
    let found = all.iter().find(|e| e.key.as_deref() == Some(key));
    found
        .unwrap_or_else(|| panic!("no {key}:\n{}", dump(rt)))
        .rect
}

/// A row in the middle of what is on screen.
fn being_read(rt: &Runtime<State>) -> String {
    let [_, top, _, high] = rect(rt, "talk-s0");
    let middle = top + high / 2.0;
    let all = rt.elements();
    let row = all.iter().find(|e| {
        let is_row = e.key.as_deref().is_some_and(|k| k.starts_with("item-"));
        is_row && e.rect[1] <= middle && e.rect[1] + e.rect[3] >= middle
    });
    row.and_then(|e| e.key.clone()).unwrap()
}

fn scroll(rt: &mut Runtime<State>, by: f32) {
    let [x, y, w, _] = rect(rt, "talk-s0");
    rt.wheel(x + w / 2.0, y + 100.0, by);
    run(rt, 1.5);
}

fn said(text: String) -> Item {
    Item::Agent {
        text,
        images: vec![],
    }
}

#[test]
fn the_text_being_read_stays_where_it_is_while_live_text_arrives() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, 200, 800.0);
    scroll(&mut rt, 1500.0);
    let row = being_read(&rt);
    let was = rect(&rt, &row);
    for n in 1..40 {
        host.emit(Event::ItemUpdated {
            session_id: "s0".into(),
            index: ITEMS - 1,
            item: said("Mais uma linha que chega ao vivo. ".repeat(n)),
        });
        run(&mut rt, 0.03);
        assert_eq!(rect(&rt, &row), was, "after {n} pieces");
    }
    for n in 0..5 {
        host.emit(Event::ItemAppended {
            session_id: "s0".into(),
            index: ITEMS + n,
            item: Item::Chapter {
                title: format!("Parte {n}"),
            },
        });
        run(&mut rt, 0.03);
        assert_eq!(rect(&rt, &row), was, "after row {n}");
    }
}

#[test]
fn an_older_page_comes_in_above_without_moving_what_is_read() {
    let host = TestHost::new(Scenario::OlderNoAnswer);
    let mut rt = opened(&host, 40, 800.0);
    scroll(&mut rt, 1_000_000.0);
    says(&rt, &["conversation-older"]);
    let row = being_read(&rt);
    let was = rect(&rt, &row);
    host.set(Scenario::Ready);
    host.release(false);
    run(&mut rt, 1.0);
    // The layout rounds to 1/64 of a pixel.
    let is = rect(&rt, &row);
    let still = is.iter().zip(was).all(|(is, was)| (is - was).abs() < 0.05);
    assert!(still, "{row} moved: {was:?} {is:?}");
    let above = |e: &rune::ElementInfo| {
        let n = e.key.as_deref().and_then(|k| k.strip_prefix("item-"));
        n.and_then(|n| n.parse::<usize>().ok())
    };
    scroll(&mut rt, 1_000.0);
    let first = rt.elements().iter().filter_map(above).min();
    assert!(first.is_some_and(|n| n < ITEMS - 40), "{first:?}");
}

#[test]
fn older_messages_that_do_not_come_say_so_and_can_be_asked_for_again() {
    let host = TestHost::new(Scenario::OlderFails);
    let mut rt = opened(&host, 40, 800.0);
    scroll(&mut rt, 1_000_000.0);
    says(&rt, &["older-failed", "falha de exemplo"]);
    host.set(Scenario::Ready);
    // Not `click`: it ends every movement first, and that takes the conversation back to its end.
    let [x, y, w, h] = rect(&rt, "older-retry");
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    run(&mut rt, 1.0);
    says_none(&rt, &["older-failed"]);
}

#[test]
fn opening_a_step_moves_nothing_above_it() {
    let host = TestHost::new(Scenario::Steps);
    let mut rt = opened(&host, ITEMS, 6000.0);
    let before = rect(&rt, "tool-6");
    rt.click("tool-8");
    for _ in 0..30 {
        rt.frame(FRAME);
        assert_eq!(rect(&rt, "tool-6"), before);
    }
}

#[test]
fn a_message_fits_in_the_smallest_window() {
    let host = TestHost::new(Scenario::Ready);
    let mut state = state_of(vec![host.named("Exemplo")]);
    state.model.page = 60;
    let (w, h) = moe_kit::WINDOW_MIN;
    let mut rt = app(state).headless_runtime((w, h), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.click("session-s0");
    run(&mut rt, 1.0);
    scroll(&mut rt, 300.0);
    let [left, _, wide, _] = rect(&rt, "talk-s0");
    let all = rt.elements();
    let mut messages = all.iter().filter(|e| {
        let said = e.text.as_deref();
        said.is_some_and(|t| t.starts_with("Pedido"))
    });
    let one = messages.next().expect("a message on screen");
    let [x, _, w, _] = one.rect;
    assert!(x >= left && x + w <= left + wide, "{:?}", one.rect);
}

/// What an engine says of a plan that ended came with two addresses in one line, and the line left the column (card MOE-1386).
#[test]
fn an_error_and_a_message_with_long_addresses_stay_in_the_column() {
    let host = TestHost::new(Scenario::Thinking);
    let mut state = state_of(vec![host.named("Exemplo")]);
    state.model.page = 60;
    let (w, _) = moe_kit::WINDOW_MIN;
    let mut rt = app(state).headless_runtime((w, 3000.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.click("session-s0");
    run(&mut rt, 1.0);
    let far = format!("https://exemplo.com/{}", "a/b-c".repeat(60));
    let note = format!("Confira o plano em https://exemplo.com/plano e o lugar em {far}");
    let asked = Item::User {
        text: format!("abre {far}"),
        images: vec![],
        files: vec![],
        at: 0,
        system: None,
    };
    let text = format!("O plano acabou · {note}");
    let all = [asked, Item::Error { text }, Item::Error { text: far }];
    for (at, item) in all.into_iter().enumerate() {
        host.emit(Event::ItemAppended {
            session_id: "s0".into(),
            index: 7 + at,
            item,
        });
    }
    run(&mut rt, 1.0);
    let [left, _, wide, _] = rect(&rt, "talk-s0");
    let all = rt.elements();
    let long = |e: &&rune::ElementInfo| e.text.as_deref().is_some_and(|t| t.contains("a/b-ca/b-c"));
    let long: Vec<_> = all.iter().filter(long).collect();
    assert!(long.len() >= 3, "{}", long.len());
    for one in long {
        let [x, _, w, h] = one.rect;
        assert!(x >= left && x + w <= left + wide, "{:?}", one.rect);
        assert!(h > 3.0 * 16.0, "one line does not hold it: {:?}", one.rect);
    }
}

#[test]
fn a_picture_shows_when_it_is_decoded_with_nothing_else_changing() {
    let host = TestHost::new(Scenario::Thinking);
    let mut rt = opened(&host, ITEMS, 800.0);
    host.emit(Event::ItemAppended {
        session_id: "s0".into(),
        index: 7,
        item: said("```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1200\" height=\"900\"><circle cx=\"600\" cy=\"450\" r=\"400\" fill=\"red\"/></svg>\n```".into()),
    });
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !dump(&rt).contains("Imagem 1") {
        assert!(std::time::Instant::now() < end, "{}", dump(&rt));
        // It is decoded on a thread of its own, in real time.
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.frame(FRAME);
    }
}

/// Presses it where it is, without ending every movement first as `click` does.
fn press(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    run(rt, 0.5);
}

#[test]
fn what_the_orchestrator_suggests_is_sent_from_its_row_and_only_once() {
    let host = TestHost::new(Scenario::Things);
    let mut rt = opened(&host, ITEMS, 6000.0);
    let there = |rt: &Runtime<State>| dump(rt).contains("orch-send-");
    assert!(there(&rt), "{}", dump(&rt));
    press(&mut rt, "orch-send-10");
    let sent = Command::SendSuggestion {
        session_id: "s0".into(),
        index: 10,
    };
    assert_eq!(host.wrote(), [sent]);
    // The other one was sent already, so it never had the button.
    assert!(!there(&rt), "{}", dump(&rt));
}

#[test]
fn what_waits_for_the_agent_is_under_the_last_item_and_can_be_sent_or_deleted() {
    let host = TestHost::new(Scenario::Queue);
    let mut rt = opened(&host, ITEMS, 800.0);
    says(
        &rt,
        &["Use a cor nova.", "Entra depois deste passo", "Na fila"],
    );
    says(
        &rt,
        &[
            "queued-pictures-8",
            "[2 arquivos]",
            "Depois confira a vitrine.",
        ],
    );
    // The picture itself is there, and not a word in its place.
    says_none(&rt, &["[Imagem]"]);
    // The agent has the first one already; what Moe wrote is not shown.
    says_none(&rt, &["queue-now-7", "nota interna"]);
    assert!(rect(&rt, "queued-7")[1] > rect(&rt, "thinking")[1]);
    press(&mut rt, "queue-now-8");
    says_none(&rt, &["queue-now-8", "Na fila"]);
    press(&mut rt, "queue-remove-8");
    says_none(&rt, &["Depois confira"]);
    let done: Vec<_> = (host.wrote().into_iter())
        .map(|c| match c {
            Command::ActOnQueued {
                message, action, ..
            } => (message, action),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        done,
        [(8, QueuedAction::SendNow), (8, QueuedAction::Remove)]
    );
}

#[test]
fn a_group_chat_says_who_wrote_each_message_once_for_each_run() {
    let host = TestHost::new(Scenario::Group);
    let state = state_of(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 1200.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    // A conversation about no project is one of the old ones, listed in the Hub.
    rt.update(|s, _| s.surface = Some(moe_ui::app::Surface::OldChats));
    run(&mut rt, 0.5);
    rt.click("old-chat-s0");
    run(&mut rt, 1.0);
    // The column of members names them too: it is turned away, to count only the messages.
    rt.click("group-members");
    // Nor the list of projects beside, which has their names.
    rt.update(|s, _| s.sidebar_hidden = true);
    run(&mut rt, 1.0);
    let there = dump(&rt);
    let named = |name: &str| there.matches(&format!("Some(\"{name}\")")).count();
    // Two in a row are one run; five minutes later it is another. The quote says whom it answers.
    assert_eq!(
        (named("Você") >= 2, named("Fujoshi"), named("Ana")),
        (true, 1, 1),
        "{there}"
    );
    assert_eq!(named("proj-a"), 2, "{there}");
    says(&rt, &["Pode manter.", "usou 3 ferramentas", "proj-z"]);
    says_none(&rt, &["↪"]);
    // The second message of the run touches the first.
    let (one, two) = (rect(&rt, "group-0"), rect(&rt, "group-1"));
    assert!((one[1] + one[3] - two[1]).abs() < 0.5, "{one:?} {two:?}");
    press(&mut rt, "group-tools-3");
    assert_eq!(rt.state.model.open.as_deref(), Some("s1"));
}

#[test]
fn a_step_can_be_seen_whole_in_a_dialog() {
    let mut rt = whole(Scenario::Steps);
    rt.click("tool-11");
    run(&mut rt, 0.5);
    rt.click("whole-11");
    run(&mut rt, 0.5);
    says(
        &rt,
        &["whole-part-11-0", "whole-part-11-1", "whole-copy-11-1"],
    );
    keeps_a_margin(&rt, "step-dialog", "whole-part-11-0");
    rt.key(rune::KeyEvent::from(rune::Key::Escape));
    run(&mut rt, 1.0);
    says_none(&rt, &["whole-part-11-0"]);
}

/// The words of a dialog do not touch its sides.
#[track_caller]
fn keeps_a_margin(rt: &Runtime<State>, dialog: &str, part: &str) {
    let ([x, _, w, _], [from, _, wide, _]) = (rect(rt, dialog), rect(rt, part));
    assert!(
        from >= x + SP_3 && from + wide <= x + w - SP_3,
        "{part} at {from}, {wide} wide, in {dialog} at {x}, {w} wide"
    );
}

#[test]
fn the_plan_keeps_a_margin_in_its_dialog() {
    let mut rt = whole(Scenario::Things);
    rt.click("conversation-plan");
    run(&mut rt, 1.0);
    keeps_a_margin(&rt, "plan-dialog", "chapter-0");
}

#[test]
fn what_shows_under_the_pointer_is_beside_your_message_and_leaves_no_line_under_it() {
    let rt = whole(Scenario::Things);
    let all = rt.elements();
    let copies = all.iter().filter_map(|e| {
        let at = e.key.as_deref()?.strip_prefix("copy-")?;
        let row = format!("item-{at}");
        let row = all.iter().find(|e| e.key.as_deref() == Some(&row))?;
        Some((e.rect, row.rect))
    });
    // An error has its button at its top; only a message has one at its end.
    let ends = copies.filter(|(copy, row)| copy[1] > row[1] + row[3] / 2.0);
    let left: Vec<f32> = ends
        .map(|(copy, row)| row[1] + row[3] - copy[1] - copy[3])
        .collect();
    assert!(!left.is_empty(), "{}", dump(&rt));
    assert!(left.iter().all(|l| l.abs() < 1.0), "{left:?}");
}

/// A window of a new run on the same Host, told what the last one kept.
fn restarted(host: &TestHost, page: usize, mark: Option<ScrollMark>) -> Runtime<State> {
    let mut state = state_of(vec![host.named("Exemplo")]);
    state.model.page = page;
    state.back_to = Some(Place::Session("s0".into()));
    if let Some(mark) = mark {
        state.reading.back_at("s0".into(), mark);
    }
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    run(&mut rt, 2.0);
    rt
}

/// The end is on the screen.
fn at_end(rt: &Runtime<State>) -> bool {
    let last = format!("item-{}", ITEMS - 1);
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(last.as_str()))
}

#[test]
fn a_restart_comes_back_to_what_was_being_read() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, 200, 800.0);
    assert!(rt.state.seen().scroll.is_none_or(|m| m.follow));
    scroll(&mut rt, 1500.0);
    let row = being_read(&rt);
    let was = rect(&rt, &row);
    let mark = rt.state.seen().scroll.expect("nothing kept");
    assert!(!mark.follow && mark.items == ITEMS, "{mark:?}");

    let mut again = restarted(&host, 200, Some(mark));
    let is = rect(&again, &row);
    assert!((is[1] - was[1]).abs() < 1.0, "{row}: {was:?} {is:?}");
    let kept = again.state.seen().scroll.expect("forgotten by the restart");
    assert_eq!((kept.item, kept.items), (mark.item, mark.items));
    // Reading on is kept over what the last run left.
    scroll(&mut again, 500.0);
    assert!(again.state.seen().scroll.expect("kept").item < mark.item);
}

#[test]
fn a_restart_fetches_the_older_pages_the_reader_was_in() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, 200, 800.0);
    scroll(&mut rt, 3000.0);
    let row = being_read(&rt);
    let was = rect(&rt, &row);
    let mark = rt.state.seen().scroll.expect("nothing kept");
    // The next run reads a page that stops after it.
    let page = (ITEMS - mark.item) / 2;
    let again = restarted(&host, page, Some(mark));
    let is = rect(&again, &row);
    assert!((is[1] - was[1]).abs() < 1.0, "{row}: {was:?} {is:?}");
}

#[test]
fn with_nothing_to_go_back_to_the_conversation_opens_at_its_end() {
    let host = TestHost::new(Scenario::Ready);
    let good = ScrollMark {
        item: ITEMS - 60,
        offset: 0.0,
        items: ITEMS,
        follow: false,
    };
    assert!(!at_end(&restarted(&host, 200, Some(good))));
    let lost = [
        None,
        Some(ScrollMark {
            follow: true,
            ..good
        }),
        // It grew since.
        Some(ScrollMark {
            items: ITEMS - 1,
            ..good
        }),
        Some(ScrollMark {
            item: ITEMS + 7,
            ..good
        }),
    ];
    for mark in lost {
        assert!(at_end(&restarted(&host, 200, mark)), "{mark:?}");
    }
}

/// MOE-1306: the card of a View says how it went and who says so, and its pictures are walked step by step.
#[test]
fn a_view_is_drawn_with_its_steps_and_their_pictures_are_walked() {
    let mut rt = whole(Scenario::Views);
    says(
        &rt,
        &[
            "Compra com cupom",
            "2 passaram",
            "1 falhou",
            "4 passos",
            "Relato do Claude Code; o Moe não executou",
            "1. Abrir a loja",
            "3. Esperar o frete",
            "Falhou",
        ],
    );
    rt.click("picture-open-view-1-0");
    run(&mut rt, 1.0);
    says(&rt, &["1 de 3"]);
    rt.click("picture-next");
    run(&mut rt, 1.0);
    says(&rt, &["2 de 3", "2. Pôr um item no carrinho"]);
}

/// Card MOE-1389: nothing an agent said could be picked, with the mouse or with a finger.
#[test]
fn a_piece_of_a_message_is_picked_with_the_mouse_and_with_a_held_finger() {
    let _ = state_of(vec![]);
    let word = |label| rune::labels::label(label);
    let words = [rune::Label::Copy, rune::Label::SelectAll].map(word);
    assert_eq!(words, ["Copiar", "Selecionar tudo"], "the menu over it");
    // What an agent said, and what the person did.
    for (words, far) in [("Nem em", 0.0), ("Pedido 4995", 400.0)] {
        for finger in [false, true] {
            let host = TestHost::new(Scenario::Ready);
            let mut state = state_of(vec![host.named("Exemplo")]);
            state.model.page = 60;
            let size = moe_kit::WINDOW_MIN;
            let mut rt = app(state).headless_runtime(size, Env::new(false, 1.0));
            run(&mut rt, 0.1);
            rt.click("session-s0");
            run(&mut rt, 1.0);
            scroll(&mut rt, far);
            let all = rt.elements();
            let it = |t: &str| t.starts_with(words);
            let mut all = all.iter().filter(|e| e.text.as_deref().is_some_and(it));
            let [x, y, w, _] = all.next().unwrap_or_else(|| panic!("no {words}")).rect;
            let line = y + 12.0;
            let picked = if finger {
                // It takes the word under it, and there are ends to stretch it by.
                rt.touch(1, TouchPhase::Started, x + 8.0, line, 10.0);
                run(&mut rt, 0.8);
                rt.touch(1, TouchPhase::Ended, x + 8.0, line, 10.8);
                run(&mut rt, 0.2);
                let ends = rt.touch_selection_snapshot().expect("its ends");
                let shown = ends.start.visible && ends.end.is_some_and(|e| e.visible);
                assert!(ends.can_copy && shown, "{ends:?}");
                rt.selected_text()
            } else {
                rt.pointer_move(x + 2.0, line);
                rt.pointer_down(x + 2.0, line);
                for n in 1..=5_u8 {
                    rt.pointer_move(x + w * f32::from(n) / 10.0, line);
                    run(&mut rt, 0.02);
                }
                rt.pointer_up(x + w / 2.0, line);
                rt.selected_text()
            };
            let picked = picked.unwrap_or_default();
            assert!(
                picked.starts_with(&words[..3]) && (finger || picked.len() > 8),
                "{words}, finger {finger}: {picked:?}"
            );
        }
    }
}
