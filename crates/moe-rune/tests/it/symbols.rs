//! The map of the symbols of a project (card MOE-1444): it is made when it is asked for, and one goes from a symbol to who uses it and back.

use moe_proto::{Command, MapState, SymbolKind};
use moe_rune::files::Shelf;
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::{app::State, app::app};
use rune::{Env, Key, KeyEvent, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const A: &str = "/exemplo/proj-a";
const B: &str = "/exemplo/proj-b";

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    run(rt, 0.6);
}

fn there(rt: &Runtime<State>, key: &str) -> bool {
    let all = rt.elements();
    all.iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn page_of(project: &str) -> (TestHost, Runtime<State>) {
    let host = TestHost::new(Scenario::Board);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1300.0, 1400.0), Env::new(true, 1.0));
    run(&mut rt, 0.5);
    click(&mut rt, &format!("rail-{project}"));
    if !there(&rt, "go-symbols") {
        let all = rt.elements();
        let mut keys = all.iter().filter_map(|e| e.key.clone());
        let part = keys.find(|k| k.starts_with("part-code"));
        click(&mut rt, &part.expect("the part is there"));
    }
    click(&mut rt, "go-symbols");
    (host, rt)
}

fn open(rt: &Runtime<State>) -> (Option<Shelf>, Option<&str>) {
    (rt.state.files.shelf, rt.state.files.path.as_deref())
}

#[test]
fn one_goes_to_who_uses_a_symbol_and_to_its_line_and_comes_back_the_same_way() {
    let (_host, mut rt) = page_of(A);
    click(&mut rt, "symbol-total");
    click(&mut rt, "symbol-used-Pedido::fechar");
    assert_eq!(open(&rt), (Some(Shelf::Symbols), Some("Pedido::fechar")));
    click(&mut rt, "symbol-back");
    assert_eq!(open(&rt), (Some(Shelf::Symbols), Some("total")));
    click(&mut rt, "symbol-used-Pedido::fechar-line");
    assert_eq!(open(&rt), (Some(Shelf::Source), Some("src/loja/pedido.rs")));
    // The caret goes to the line, or to the end of a file that is shorter by now.
    assert!(rt.state.files.line.is_none() && rt.state.code.text.focus > 0);
    click(&mut rt, "symbol-back");
    assert_eq!(open(&rt), (Some(Shelf::Symbols), Some("total")));
    assert!(there(&rt, "symbol-used-vitrine"));
}

#[test]
fn a_part_of_the_project_shows_only_who_is_in_it() {
    let (_host, mut rt) = page_of(A);
    click(&mut rt, "symbol-Item");
    let in_file = |rt: &Runtime<State>, path: &str| there(rt, &format!("symbol-used-in-{path}"));
    assert!(in_file(&rt, "src/bin/relatorio.rs") && !in_file(&rt, "src/loja/vitrine.rs"));
    rt.wheel(1000.0, 700.0, -400.0);
    run(&mut rt, 0.6);
    click(&mut rt, "symbol-used-rest");
    assert!(in_file(&rt, "src/loja/vitrine.rs") && !there(&rt, "symbol-used-rest"));
    rt.wheel(1000.0, 700.0, 2000.0);
    run(&mut rt, 0.6);
    click(&mut rt, "symbol-part-src/loja");
    assert!(in_file(&rt, "src/loja/carrinho.rs") && !in_file(&rt, "src/bin/relatorio.rs"));
    assert!(!there(&rt, "symbol-tests") && !there(&rt, "symbol-maybe"));
    // Another symbol starts whole.
    click(&mut rt, "symbol-total");
    assert_eq!((&rt.state.files.part, rt.state.files.pages), (&None, 0));
}

#[test]
fn a_map_is_made_when_it_is_asked_for_and_the_page_follows_it_to_the_end() {
    let (host, mut rt) = page_of(B);
    assert!(there(&rt, "map-make") && !there(&rt, "symbols-search"));
    click(&mut rt, "map-make");
    let project = String::from(B);
    assert_eq!(host.wrote(), [Command::SetCodeMap { project, on: true }]);
    assert!(there(&rt, "map-stop") && !there(&rt, "map-make"));
    // Nothing tells the page: it asks again by itself.
    host.map_is(B, MapState::Ready { old: false });
    run(&mut rt, 1.5);
    assert!(there(&rt, "symbol-total") && !there(&rt, "map-stop"));
    click(&mut rt, "map-remove");
    assert!(there(&rt, "map-make"));
}

#[test]
fn the_page_of_a_symbol_follows_the_files_while_it_is_open() {
    let (host, mut rt) = page_of(A);
    click(&mut rt, "symbol-total");
    let says = |rt: &Runtime<State>, words: &str| {
        let all = rt.elements();
        all.iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.starts_with(words)))
    };
    assert!(says(&rt, "6 usos podem quebrar"));
    host.map_reads_again();
    run(&mut rt, 12.0);
    assert!(says(&rt, "5 usos podem quebrar"));
    // Nobody looks at it: nobody asks.
    click(&mut rt, "files-close");
    click(&mut rt, "files-close");
    run(&mut rt, 1.0);
    let map = rt.state.model.sheets.map.shown().map(|m| m.rev);
    host.map_reads_again();
    run(&mut rt, 15.0);
    let now = rt.state.model.sheets.map.shown().map(|m| m.rev);
    assert_eq!((map, now), (Some(1), Some(1)));
}

#[test]
fn the_names_that_are_shown_have_the_words_and_the_kind_that_were_asked_for() {
    let (_host, mut rt) = page_of(A);
    click(&mut rt, "symbols-of-struct");
    assert_eq!(rt.state.files.kind, Some(SymbolKind::Struct));
    assert!(there(&rt, "symbol-Item") && !there(&rt, "symbol-total"));
    click(&mut rt, "symbols-of-all");
    click(&mut rt, "symbols-search");
    rt.key(KeyEvent::from(Key::Text("pedido".into())));
    run(&mut rt, 1.0);
    assert!(there(&rt, "symbol-Pedido::fechar") && !there(&rt, "symbol-Item"));
    // The kinds say how many have the words, so none of them is a dead end.
    assert!(there(&rt, "symbols-of-enum") && !there(&rt, "symbols-of-value"));
}
