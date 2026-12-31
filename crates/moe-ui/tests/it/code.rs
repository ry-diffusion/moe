//! The page of the code (card MOE-1505): the files as a tree, a tab for each open one, whose copy of the project it is, and a conversation beside it.

use moe_proto::Command;
use moe_ui::code::Follows;
use moe_ui::files::Shelf;
use moe_ui::fixture::{Scenario, TestHost, window};
use moe_ui::{app::State, app::app};
use rune::{Env, Key, KeyEvent, Mods, Runtime, WheelEvent};
use rune_kit::diff::DiffMode;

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
fn a_block_is_closed_and_opens_for_what_is_looked_for_in_it() {
    let (_host, mut rt) = page();
    click(&mut rt, "folder-in-src");
    click(&mut rt, "file-in-src/loja.rs");
    let turn = |rt: &mut Runtime<State>, words: &str| {
        let all = rt.elements();
        let it = all.iter().find(|e| e.label.as_deref() == Some(words));
        let r = it.unwrap_or_else(|| panic!("no {words}")).rect;
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        run(rt, 0.5);
    };
    turn(&mut rt, "Recolher o bloco da linha 2");
    assert!(rt.state.code.folds[0].collapsed);
    turn(&mut rt, "Abrir o bloco da linha 2");
    turn(&mut rt, "Recolher o bloco da linha 2");
    click(&mut rt, "code-find");
    for c in "preco".chars() {
        rt.key(KeyEvent::from(Key::Text(c.into())));
        rt.frame(FRAME);
    }
    run(&mut rt, 0.3);
    assert!(says(&rt, "1 / 1") && !rt.state.code.folds[0].collapsed);
}

fn write(rt: &mut Runtime<State>, words: &str) {
    for c in words.chars() {
        rt.key(KeyEvent::from(match c {
            '\n' => Key::Enter,
            c => Key::Text(c.to_string().into()),
        }));
        rt.frame(FRAME);
    }
    run(rt, 0.3);
}

fn command(rt: &mut Runtime<State>, letter: &str) {
    let mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Text(letter.into()),
        mods,
    });
    run(rt, 0.5);
}

/// `loja.rs` is open, with the keyboard in it.
fn shop() -> (TestHost, Runtime<State>) {
    let (host, mut rt) = page();
    click(&mut rt, "folder-in-src");
    click(&mut rt, "file-in-src/loja.rs");
    // The first thing that takes the keyboard in it is what folds a block.
    rt.focus_by_role("textbox", "loja.rs");
    rt.update(|s, _| s.code.text.set_caret(0));
    run(&mut rt, 0.3);
    (host, rt)
}

fn saved(host: &TestHost) -> Vec<(String, String)> {
    let all = host.wrote().into_iter();
    let one = |c| match c {
        Command::SaveSourceFile { opened, text, .. } => Some((opened, text)),
        _ => None,
    };
    all.filter_map(one).collect()
}

const SHOP: &str = "/// A loja.\npub fn total(itens: &[Item]) -> u64 {\n    itens.iter().map(|i| i.preco).sum()\n}\n";

#[test]
fn what_is_written_is_saved_and_the_mark_goes() {
    let (host, mut rt) = shop();
    assert!(!there(&rt, "code-save"));
    write(&mut rt, "// Oi\n");
    let mine = format!("// Oi\n{SHOP}");
    assert_eq!(rt.state.code.text.text, mine);
    assert!(there(&rt, "code-save") && says(&rt, "loja.rs •"));
    command(&mut rt, "s");
    assert_eq!(saved(&host), [(SHOP.into(), mine.clone())]);
    assert!(!there(&rt, "code-save") && !says(&rt, "loja.rs •"));
    // What is written after goes from what was saved, and the caret stayed.
    assert_eq!(rt.state.code.text.focus, "// Oi\n".len());
    write(&mut rt, "// E aqui\n");
    command(&mut rt, "s");
    let more = format!("// Oi\n// E aqui\n{SHOP}");
    assert_eq!(saved(&host)[1], (mine, more));
    // With nothing to save, the keys do nothing.
    command(&mut rt, "s");
    assert_eq!(saved(&host).len(), 2);
}

#[test]
fn what_an_agent_wrote_meanwhile_is_put_together_with_it() {
    let (host, mut rt) = shop();
    write(&mut rt, "// Oi\n");
    // The page did not hear of it: the save is refused, and asked again with the two together.
    host.code_ends("// Dela\n");
    command(&mut rt, "s");
    let both = format!("// Oi\n{SHOP}// Dela\n");
    assert_eq!(rt.state.code.text.text, both);
    assert!(rt.state.code.clash.is_none());
    assert!(rt.state.model.notices.is_empty(), "nobody has to know");
    let theirs = format!("{SHOP}// Dela\n");
    assert_eq!(saved(&host)[1], (theirs, both));
    assert!(!there(&rt, "code-save"));
}

#[test]
fn a_file_is_saved_while_the_person_looks_at_another() {
    let (host, mut rt) = shop();
    write(&mut rt, "// Oi\n");
    host.set(Scenario::HoldsWrites);
    let mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Text("s".into()),
        mods,
    });
    rt.frame(FRAME);
    click(&mut rt, "file-in-Cargo.toml");
    host.set(Scenario::Board);
    host.release(false);
    run(&mut rt, 1.0);
    assert_eq!(open(&rt), Some("Cargo.toml"));
    let place = rt.state.model.sheets.file.as_ref().map(|f| f.0.1.as_str());
    assert_eq!(place, Some("Cargo.toml"), "the other one stays");
    assert_eq!(saved(&host).len(), 1);
    assert!(rt.state.unsaved.is_empty() && !says(&rt, "loja.rs •"));
}

#[test]
fn where_both_changed_the_same_lines_the_person_says_whose_stay() {
    let (host, mut rt) = shop();
    let end = SHOP.len();
    rt.update(move |s, _| s.code.text.set_caret(end));
    write(&mut rt, "// Minha\n");
    host.code_ends("// Dela\n");
    command(&mut rt, "s");
    assert!(there(&rt, "code-keep-both") && !there(&rt, "code-save"));
    assert!(
        rt.state.code.text.text.ends_with("// Minha\n"),
        "nothing is lost"
    );
    assert!(
        says(&rt, "// Minha") && says(&rt, "// Dela"),
        "both are seen"
    );
    command(&mut rt, "s");
    assert_eq!(saved(&host).len(), 1, "it is decided first");
    click(&mut rt, "code-keep-both");
    assert!(!there(&rt, "code-keep-both"));
    command(&mut rt, "s");
    let both = format!("{SHOP}// Minha\n// Dela\n");
    assert_eq!(saved(&host)[1].1, both);
}

#[test]
fn a_tab_with_something_that_is_not_saved_asks_before_it_closes() {
    let (_host, mut rt) = shop();
    write(&mut rt, "// Oi\n");
    // It is still there after another file and another page.
    click(&mut rt, "file-in-Cargo.toml");
    click(&mut rt, "code-tab-src/loja.rs");
    assert!(rt.state.code.text.text.starts_with("// Oi\n"));
    click(&mut rt, "code-tab-close");
    click(&mut rt, "code-shut-no");
    assert_eq!(open(&rt), Some("src/loja.rs"));
    click(&mut rt, "code-tab-close");
    click(&mut rt, "code-shut-yes");
    assert_eq!(open(&rt), Some("Cargo.toml"));
    click(&mut rt, "file-in-src/loja.rs");
    assert_eq!(rt.state.code.text.text, SHOP);
    assert!(!there(&rt, "code-save"));
}

#[test]
fn what_is_not_saved_is_there_in_the_next_run() {
    let (_host, mut rt) = shop();
    write(&mut rt, "// Oi\n");
    run(&mut rt, 3.0);
    let kept = rt.state.seen().unsaved.expect("it is kept");
    let (_host, mut rt) = page();
    moe_ui::code::read_unsaved(&mut rt.state, &kept);
    click(&mut rt, "folder-in-src");
    click(&mut rt, "file-in-src/loja.rs");
    assert_eq!(rt.state.code.text.text, format!("// Oi\n{SHOP}"));
    assert!(there(&rt, "code-save"));
}

#[test]
fn a_document_is_written_as_its_text_and_read_as_its_words() {
    let (host, mut rt) = page();
    click(&mut rt, "folder-in-docs");
    click(&mut rt, "folder-in-docs/specs");
    click(&mut rt, "file-in-docs/specs/carrinho.md");
    assert!(!there(&rt, "code-of-docs/specs/carrinho.md"));
    click(&mut rt, "code-raw");
    rt.update(|s, tx| {
        s.code.text.set_caret(0);
        tx.focus("code-of-docs/specs/carrinho.md", true);
    });
    write(&mut rt, "Um aviso novo.\n\n");
    click(&mut rt, "code-raw");
    assert!(says(&rt, "Um aviso novo."), "before it is saved too");
    click(&mut rt, "code-raw");
    command(&mut rt, "s");
    assert!(
        saved(&host)[0]
            .1
            .starts_with("Um aviso novo.\n\n# Os preços")
    );
}

#[test]
fn the_line_that_is_written_stays_in_sight() {
    let (_host, mut rt) = shop();
    write(&mut rt, &"\n".repeat(90));
    run(&mut rt, 1.0);
    let all = rt.elements();
    let at = all.iter().find(|e| e.key.as_deref() == Some("code-at"));
    let [_, y, _, h] = at.expect("the line is there").rect;
    assert!(y > 60.0 && y + h < 1000.0, "{y}");
}

#[test]
fn who_works_in_a_copy_is_seen_in_the_file_of_the_project_too() {
    let (_host, mut rt) = page();
    click(&mut rt, "folder-in-src");
    click(&mut rt, "file-in-src/loja.rs");
    assert!(rt.state.code.copy.is_none() && says(&rt, "Lia · em outra cópia"));
    // In that copy it is just her.
    click(&mut rt, "code-copy");
    click(&mut rt, "tree-card-12");
    assert!(says(&rt, "Lia") && !says(&rt, "em outra cópia"));
}

#[test]
fn a_file_that_changed_is_shown_beside_what_it_was() {
    let (_host, mut rt) = page();
    click(&mut rt, "folder-in-src");
    click(&mut rt, "file-in-src/loja.rs");
    assert!(!there(&rt, "code-compare"), "nothing of it changed here");
    click(&mut rt, "code-copy");
    click(&mut rt, "tree-card-12");
    assert!(there(&rt, "code-compare") && !there(&rt, "code-diff"));
    click(&mut rt, "code-compare");
    assert!(there(&rt, "code-diff") && says(&rt, "i.valor") && says(&rt, "i.preco"));
    assert_eq!(rt.state.code.diff.mode(), DiffMode::Split, "there is room");
    // The search is of the whole text, and that is what it shows.
    click(&mut rt, "code-find");
    assert!(there(&rt, "code-find-words") && !there(&rt, "code-diff"));
    click(&mut rt, "code-find-close");
    // A file that did not change is read as it is, and the next one that did is compared again.
    click(&mut rt, "code-compare");
    click(&mut rt, "code-copy");
    click(&mut rt, "tree-proj-a");
    assert!(!there(&rt, "code-diff") && there(&rt, "code-find"));
    click(&mut rt, "code-copy");
    click(&mut rt, "tree-card-12");
    assert!(there(&rt, "code-diff") && says(&rt, "i.valor"));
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

/// The agent of this session is there now.
fn is_at(host: &TestHost, session: usize, path: &str, line: u32, writes: u32) {
    let mut one = moe_ui::fixture::session(session);
    let code = one.place.as_mut().and_then(|p| p.code.as_mut());
    let code = code.expect("it is in the code");
    (code.path, code.from, code.to, code.writes) = (path.into(), line, line + 1, writes);
    host.change(one);
}

#[test]
fn the_page_goes_with_an_agent_until_the_person_looks_at_something_else() {
    let (host, mut rt) = page();
    click(&mut rt, "code-who-s6");
    assert_eq!(
        (rt.state.code.copy.as_deref(), open(&rt)),
        (Some("card-12"), Some("src/loja.rs"))
    );
    assert!(there(&rt, "code-there-s6") && says(&rt, "Linha 2, coluna 1"));
    is_at(&host, 6, "src/loja/pedido.rs", 90, 1);
    run(&mut rt, 1.0);
    assert_eq!(open(&rt), Some("src/loja/pedido.rs"));
    assert!(there(&rt, "code-there-s6") && says(&rt, "Linha 90, coluna 1"));
    // A file it only passed by leaves no tab.
    assert_eq!(rt.state.code.tabs, ["src/loja/pedido.rs"]);
    rt.wheel_event(WheelEvent::new(0.0, -400.0).at(900.0, 500.0));
    run(&mut rt, 0.5);
    is_at(&host, 6, "src/loja.rs", 2, 1);
    run(&mut rt, 1.0);
    assert_eq!(open(&rt), Some("src/loja/pedido.rs"));
    // It is in another file now, and in this one no more.
    assert!(!there(&rt, "code-there-s6") && there(&rt, "code-who-s6"));
}

/// It wrote these lines, at this time.
fn edits(host: &TestHost, session: usize, path: &str, line: u32, when: i64) {
    let mut one = moe_ui::fixture::session(session);
    let at = moe_proto::CodeAt {
        copy: None,
        path: path.into(),
        from: line,
        to: line,
        wrote: true,
        writes: 1,
    };
    one.place.as_mut().unwrap().edited = Some((at, when));
    host.change(one);
}

#[test]
fn the_page_goes_to_the_last_edit_of_any_agent_and_stays_a_moment_at_each() {
    let (host, mut rt) = page();
    click(&mut rt, "code-follow-all");
    assert_eq!(
        (rt.state.code.copy.as_deref(), open(&rt)),
        (Some("card-12"), Some("src/loja.rs"))
    );
    run(&mut rt, 2.0);
    edits(&host, 1, "src/loja/pedido.rs", 80, 100);
    run(&mut rt, 0.6);
    assert_eq!(
        (&rt.state.code.copy, open(&rt)),
        (&None, Some("src/loja/pedido.rs"))
    );
    assert!(says(&rt, "Linha 80, coluna 1") && says(&rt, "Seguindo todos os agentes"));
    // Another one writes right after it: this one is read first.
    edits(&host, 2, "Cargo.toml", 1, 101);
    run(&mut rt, 0.6);
    assert_eq!(open(&rt), Some("src/loja/pedido.rs"));
    run(&mut rt, 2.0);
    assert_eq!(open(&rt), Some("Cargo.toml"));
    click(&mut rt, "code-follow");
    edits(&host, 1, "src/loja/pedido.rs", 10, 102);
    run(&mut rt, 3.0);
    assert_eq!(open(&rt), Some("Cargo.toml"));
}

#[test]
fn the_agents_a_step_started_say_what_they_do_and_are_followed_from_there() {
    let host = TestHost::new(Scenario::Helpers);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1600.0, 1000.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    click(&mut rt, "session-s0");
    assert!(says(&rt, "Davi") && says(&rt, "Procura quem usa o preço · 2 min"));
    assert!(says(&rt, "espera você · 2 min") && says(&rt, "terminou"));
    assert!(says(&rt, "Seguir") && !says(&rt, "Seguir todos"));
    // One that ended goes nowhere.
    assert!(there(&rt, "helper-h2") && !there(&rt, "helper-follow-h2"));
    click(&mut rt, "helper-follow-h0");
    assert_eq!(open(&rt), Some("src/loja/pedido.rs"));
    assert!(says(&rt, "Seguindo Davi") && says(&rt, "Linha 47, coluna 1"));
    click(&mut rt, "code-follow");
    assert!(rt.state.code.follows == Follows::Nobody && says(&rt, "Seguir todos"));
    click(&mut rt, "files-close");
    click(&mut rt, "helper-h1");
    assert_eq!(rt.state.model.open.as_deref(), Some("h1"));
}

#[test]
fn words_are_looked_for_in_the_file_and_each_one_is_shown() {
    let (_host, mut rt) = page();
    click(&mut rt, "folder-in-src");
    click(&mut rt, "file-in-src/loja.rs");
    // The key of the search is of what is on the screen: here the file, and not the conversation.
    rt.key(KeyEvent {
        key: Key::Command('f'),
        mods: Mods::CMD,
    });
    run(&mut rt, 0.3);
    for c in "ITENS".chars() {
        rt.key(KeyEvent::from(Key::Text(c.into())));
        rt.frame(FRAME);
    }
    run(&mut rt, 0.3);
    assert!(says(&rt, "1 / 2") && says(&rt, "Linha 2"));
    assert_eq!(rt.state.code.text.selected(), "itens");
    rt.key(KeyEvent::from(Key::Enter));
    run(&mut rt, 0.3);
    assert!(says(&rt, "2 / 2") && says(&rt, "Linha 3"));
    // After the last comes the first, and the buttons do the same.
    click(&mut rt, "code-find-next");
    assert!(says(&rt, "1 / 2"));
    click(&mut rt, "code-find-before");
    assert!(says(&rt, "2 / 2"));
    // Another file: the same words, of it, from the first.
    click(&mut rt, "file-in-Cargo.toml");
    assert!(says(&rt, "1 / 2") && rt.state.code.text.selected().is_empty());
    click(&mut rt, "code-find-next");
    assert!(says(&rt, "1 / 2") && rt.state.code.text.selected() == "itens");
    click(&mut rt, "code-find-close");
    assert!(!there(&rt, "code-find-words") && there(&rt, "code-find"));
}

#[test]
fn the_lines_that_are_selected_go_to_the_box_of_the_conversation() {
    let (_host, mut rt) = page();
    click(&mut rt, "folder-in-src");
    click(&mut rt, "file-in-src/loja.rs");
    assert!(!there(&rt, "code-ask"), "nothing is selected");
    let ends: Vec<usize> = {
        let text = &rt.state.code.text.text;
        text.match_indices('\n').map(|(at, _)| at + 1).collect()
    };
    let select = |rt: &mut Runtime<State>, a: usize, b: usize| {
        rt.update(move |s, _| s.code.text.set_selection(a, b));
        run(rt, 0.3);
    };
    // All of the second line, with its end: the third is not in it.
    select(&mut rt, ends[0], ends[1]);
    assert!(says(&rt, "Perguntar sobre a linha 2"));
    select(&mut rt, ends[0], ends[1] + 3);
    assert!(says(&rt, "Perguntar sobre as linhas 2 a 3"));
    click(&mut rt, "code-ask");
    assert!(rt.state.code.talk && there(&rt, "files-file"));
    let said = &rt.state.model.draft().unwrap().text.text;
    assert_eq!(said, "`src/loja.rs:2-3`: ");
}

#[test]
fn the_person_changes_the_files_of_a_contract() {
    let host = TestHost::new(Scenario::Helpers);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1600.0, 1000.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    click(&mut rt, "session-h0");
    assert!(says(
        &rt,
        "Mate · pode mudar src/loja, docs/specs/carrinho.md"
    ));
    click(&mut rt, "contract-line");
    let ask = |rt: &mut Runtime<State>, more: &str| {
        click(rt, "contract-change");
        for c in more.chars() {
            rt.key(KeyEvent::from(Key::Text(c.into())));
            rt.frame(FRAME);
        }
        run(rt, 0.2);
    };
    // One that is not of the project is said, and nothing goes.
    ask(&mut rt, ", ../fora");
    assert!(says(&rt, "Um deles não é um arquivo ou pasta do projeto."));
    click(&mut rt, "contract-cancel");
    ask(&mut rt, ", src/b.rs, ");
    click(&mut rt, "contract-save");
    let files = ["src/loja", "docs/specs/carrinho.md", "src/b.rs"];
    let sent = Command::SetContract {
        session_id: "h0".into(),
        files: files.map(Into::into).into(),
    };
    assert_eq!(host.wrote(), [sent]);
    run(&mut rt, 0.5);
    let now = "Pode mudar: src/loja, docs/specs/carrinho.md, src/b.rs";
    assert!(says(&rt, now) && rt.state.surface.is_none());
}

#[test]
fn what_an_agent_writes_is_read_again_and_the_caret_stays() {
    let (host, mut rt) = page();
    click(&mut rt, "code-who-s6");
    rt.update(|s, _| s.code.follows = Follows::Nobody);
    run(&mut rt, 1.5);
    let caret = rt.state.code.text.focus;
    host.code_ends("// o fim\n");
    run(&mut rt, 3.0);
    assert!(
        !rt.state.code.text.text.contains("o fim"),
        "nobody said it wrote"
    );
    is_at(&host, 6, "src/loja.rs", 3, 2);
    run(&mut rt, 2.0);
    assert!(rt.state.code.text.text.ends_with("// o fim\n"));
    assert_eq!((rt.state.code.text.focus, caret > 0), (caret, true));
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
