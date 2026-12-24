//! What a conversation shows, each kind of item in its states, and that what is being read stays where it is. The words are the ones the
//! current interface shows for the same items (`moe-ui`: `items.rs`, `tools.rs`, `task_card.rs`), written here so that neither can drift.

use moe_proto::{Event, Item};
use moe_rune::app::{State, app};
use moe_rune::fixture::{ITEMS, Scenario, TestHost, window as state_of};
use rune::{Env, Runtime};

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

#[test]
fn tools_diffs_pictures_and_subagents_say_what_they_say_today() {
    let mut rt = whole(Scenario::Steps);
    // Closed: what was done, never what came of it.
    says(&rt, &["Executou 1 comando, leu loja.rs"]);
    says(&rt, &["Editou", "src/loja.rs", "+3", "−1"]);
    says(
        &rt,
        &["Executou subagente", "Procurar os usos", "Passos · 3"],
    );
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
        "steps-1", "tool-1", "tool-4", "tool-6", "tool-8", "tool-11", "tool-13",
    ] {
        rt.click(part);
        run(&mut rt, 0.5);
    }
    says(&rt, &["Entrada", "~/…/proj-a $ ls", "Saída", "Cargo.toml"]);
    says(&rt, &["- b", "+ c", "+ d", "src/novo.rs", "+ fn novo() {}"]);
    says(&rt, &["Imagem 1"]);
    says(&rt, &["Grep", "Bash", "Achei dois lugares."]);
    says(&rt, &["erro: não compila", "Aguardando o resultado"]);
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
    says(&rt, &["Não deu pra mover card", "Movendo EXA-12…"]);
    says(&rt, &["Fazendo", "Pronto pra integrar", "conferido"]);
    says(
        &rt,
        &["Testing", "1116/2232", "1m 12s", "-p proj-a", "Clippy"],
    );
    says(&rt, &["Na fila de Test: 2º (atrás do PRB-31)", "+2"]);
    says(
        &rt,
        &[
            "2212 passed, 20 skipped",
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
    says(&rt, &["Mudar", "1/3 etapas", "Vendas", "mermaid", "Fim."]);
    says(
        &rt,
        &["Permitir · cargo test", "Azul", "Aguardando a sua resposta"],
    );
    says(
        &rt,
        &[
            "arquivos mudaram sem checagem",
            "painel",
            "As telas",
            "nota.pdf",
        ],
    );
    says(
        &rt,
        &["Revisor", "Está certo.", "Migrado de claude pra codex"],
    );
    says(&rt, &["Sessão compactada · economizou 130.0k tokens"]);
    says(
        &rt,
        &["Limite de uso atingido", "resets 9pm", "Erro de conexão"],
    );
    says(&rt, &["Compactando sessão…"]);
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
            index: 4,
            item: words,
        });
        run(&mut rt, 1.0);
        says(&rt, &["Já vou"]);
        says_none(&rt, &["\"thinking\""]);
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
    assert_eq!(rect(&rt, &row), was, "{row} moved");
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

#[test]
fn a_picture_shows_when_it_is_decoded_with_nothing_else_changing() {
    let host = TestHost::new(Scenario::Thinking);
    let mut rt = opened(&host, ITEMS, 800.0);
    host.emit(Event::ItemAppended {
        session_id: "s0".into(),
        index: 4,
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
