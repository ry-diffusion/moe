//! The page of the code (card MOE-1505): the files as a tree, a tab for each open one, whose copy of the project it is, and a conversation beside it.

use moe_rune::files::Shelf;
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::{app::State, app::app};
use rune::{Env, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const A: &str = "/exemplo/proj-a";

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

fn says(rt: &Runtime<State>, words: &str) -> bool {
    let all = rt.elements();
    all.iter()
        .any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
}

fn page() -> (TestHost, Runtime<State>) {
    let host = TestHost::new(Scenario::Board);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1600.0, 1000.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    click(&mut rt, &format!("rail-{A}"));
    if !there(&rt, "go-source") {
        let all = rt.elements();
        let mut keys = all.iter().filter_map(|e| e.key.clone());
        let part = keys.find(|k| k.starts_with("part-code"));
        click(&mut rt, &part.expect("the part is there"));
    }
    click(&mut rt, "go-source");
    (host, rt)
}

fn open(rt: &Runtime<State>) -> Option<&str> {
    rt.state.files.path.as_deref()
}

#[test]
fn a_file_is_reached_by_its_folders_and_each_open_one_has_a_tab() {
    let (_host, mut rt) = page();
    assert!(there(&rt, "folder-in-src") && !there(&rt, "file-in-src/loja.rs"));
    click(&mut rt, "folder-in-src");
    click(&mut rt, "file-in-src/loja.rs");
    assert_eq!(open(&rt), Some("src/loja.rs"));
    assert!(rt.state.code.text.text.contains("pub fn total"));
    click(&mut rt, "file-in-Cargo.toml");
    assert!(there(&rt, "code-tab-src/loja.rs") && there(&rt, "code-tab-Cargo.toml"));
    click(&mut rt, "code-tab-src/loja.rs");
    assert_eq!(open(&rt), Some("src/loja.rs"));
    // The one beside it comes, and with none left the page is still there.
    click(&mut rt, "code-tab-close");
    assert_eq!(open(&rt), Some("Cargo.toml"));
    click(&mut rt, "code-tab-close");
    assert_eq!(
        (open(&rt), rt.state.files.shelf),
        (None, Some(Shelf::Source))
    );
    click(&mut rt, "folder-in-src");
    assert!(!there(&rt, "file-in-src/loja.rs"));
}

#[test]
fn a_copy_shows_what_its_agent_changed_and_the_open_file_is_the_one_of_that_copy() {
    let (_host, mut rt) = page();
    click(&mut rt, "folder-in-src");
    click(&mut rt, "file-in-src/loja.rs");
    assert!(!says(&rt, "arquivos mudaram"));
    click(&mut rt, "code-copy");
    click(&mut rt, "tree-card-12");
    assert_eq!(rt.state.code.copy.as_deref(), Some("card-12"));
    assert_eq!(open(&rt), Some("src/loja.rs"));
    let place = rt.state.model.sheets.file.as_ref().map(|f| f.0.clone());
    assert_eq!(place, Some((Some("card-12".into()), "src/loja.rs".into())));
    assert!(says(&rt, "2 arquivos mudaram") && there(&rt, "code-card"));
    click(&mut rt, "code-copy");
    click(&mut rt, "tree-proj-a");
    assert!(rt.state.code.copy.is_none() && !says(&rt, "arquivos mudaram"));
}

#[test]
fn the_line_that_was_looked_for_comes_in_sight_with_the_caret_in_it() {
    let (_host, mut rt) = page();
    click(&mut rt, "go-symbols");
    click(&mut rt, "symbol-total");
    click(&mut rt, "symbol-used-Pedido::fechar-line");
    assert_eq!(open(&rt), Some("src/loja/pedido.rs"));
    assert!(says(&rt, "Linha 47, coluna 1"));
    let all = rt.elements();
    let at = all.iter().find(|e| e.key.as_deref() == Some("code-at"));
    let [_, y, _, h] = at.expect("the line is there").rect;
    assert!(y > 200.0 && y + h < 900.0, "{y}");
}

#[test]
fn the_conversation_comes_beside_the_file_and_not_in_its_place() {
    let (_host, mut rt) = page();
    click(&mut rt, "folder-in-src");
    click(&mut rt, "file-in-src/loja.rs");
    click(&mut rt, "code-talk");
    assert!(there(&rt, "talk-aside") && there(&rt, "composer-send") && there(&rt, "files-list"));
    assert_eq!(
        (open(&rt), rt.state.files.shelf),
        (Some("src/loja.rs"), Some(Shelf::Source))
    );
    click(&mut rt, "code-talk");
    assert!(!there(&rt, "talk-aside"));
    // What was open is still there when one comes back.
    click(&mut rt, "files-close");
    assert!(!there(&rt, "files-list"));
    click(&mut rt, "go-source");
    assert!(there(&rt, "code-tab-src/loja.rs"));
}
