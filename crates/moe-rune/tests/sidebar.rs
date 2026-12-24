//! The sidebar by mouse and by keyboard: finding and opening a session, closing and moving rows, and what is said of a write that was done,
//! refused, lost or slow.

use moe_proto::client::Link;
use moe_proto::{Command, Event, LayoutOp, SessionStatus, Slot};
use moe_rune::app::{Connection, State, app};
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::tree::Tab;
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const A: &str = "project-/exemplo/proj-a";
const C: &str = "project-/exemplo/proj-c";
/// The caret of a row, which alone closes it with the pointer.
const FOLD_A: &str = "fold-/exemplo/proj-a";
const FOLD_C: &str = "fold-/exemplo/proj-c";
const FOLD_D: &str = "fold-/exemplo/proj-d";

fn open_in(size: (f32, f32), connections: Vec<Connection>) -> Runtime<State> {
    let mut rt = app(window(connections)).headless_runtime(size, Env::new(false, 1.0));
    run(&mut rt, 0.5);
    rt
}

fn open(host: &TestHost) -> Runtime<State> {
    open_in((1200.0, 1100.0), vec![host.named("a")])
}

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn get(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let there = |e: &ElementInfo| !e.exiting && e.key.as_deref() == Some(key);
    rt.elements().into_iter().find(there)
}

/// How many parts on screen say this.
fn says(rt: &Runtime<State>, words: &str) -> usize {
    let said =
        |e: &&ElementInfo| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(words));
    rt.elements().iter().filter(said).count()
}

/// The keys of the rows on screen, from the top.
fn rows(rt: &Runtime<State>) -> Vec<String> {
    let mut all: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "treeitem")
        .filter_map(|e| Some((e.rect[1], e.key?)))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|r| r.1).collect()
}

fn before(rt: &Runtime<State>, a: &str, b: &str) -> bool {
    let rows = rows(rt);
    let at = |key: &str| {
        rows.iter()
            .position(|r| r == key)
            .unwrap_or_else(|| panic!("no {key} in {rows:?}"))
    };
    at(a) < at(b)
}

fn press_with(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    run(rt, 0.2);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    press_with(rt, key, Mods::default());
}

fn alt(rt: &mut Runtime<State>, key: Key) {
    let mods = Mods {
        alt: true,
        ..Mods::default()
    };
    press_with(rt, key, mods);
}

fn command(rt: &mut Runtime<State>, c: char) {
    let mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    press_with(rt, Key::Command(c), mods);
}

fn typed(rt: &mut Runtime<State>, words: &str) {
    for c in words.chars() {
        rt.key(KeyEvent::from(Key::Text(c.into())));
        rt.frame(FRAME);
    }
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Goes with the keyboard alone to the row keyed `key`.
fn walk_to(rt: &mut Runtime<State>, key: &str) {
    let in_tree = |rt: &Runtime<State>| {
        let at = rt.elements().into_iter().find(|e| e.focused);
        at.is_some_and(|e| e.role == "treeitem")
    };
    for _ in 0..20 {
        if in_tree(rt) {
            break;
        }
        press(rt, Key::Tab);
    }
    assert!(in_tree(rt), "Tab never reaches the list");
    press(rt, Key::Home);
    for _ in 0..60 {
        if focused(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Down);
    }
    panic!("the arrows never reach {key}: {:?}", focused(rt));
}

fn middle(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = get(rt, key).unwrap_or_else(|| panic!("no {key}")).rect;
    (x + w / 2.0, y + h / 2.0)
}

fn down() -> Link {
    Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    }
}

fn up() -> Link {
    Link::Connected { head_seq: 1 }
}

#[test]
fn a_session_is_opened_with_the_keyboard_alone_and_rows_open_and_close_with_the_arrows() {
    let mut rt = open(&TestHost::new(Scenario::Ready));
    walk_to(&mut rt, "session-s1");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.model.open.as_deref(), Some("s1"));
    press(&mut rt, Key::Left);
    assert_eq!(focused(&rt).as_deref(), Some(A), "to what it is under");
    press(&mut rt, Key::Left);
    assert!(get(&rt, "session-s1").is_none());
    assert_eq!(focused(&rt).as_deref(), Some(A));
    press(&mut rt, Key::Right);
    assert!(get(&rt, "session-s1").is_some());
}

#[test]
fn what_waits_for_the_person_says_so_and_what_finished_until_it_is_opened() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    assert_eq!(says(&rt, "precisa de você"), 1);
    host.emit(Event::StatusChanged {
        session_id: "s0".into(),
        status: SessionStatus::Idle,
    });
    run(&mut rt, 0.2);
    let label = |rt: &Runtime<State>| get(rt, "session-s0").unwrap().label.unwrap();
    assert!(label(&rt).contains("terminou"), "{}", label(&rt));
    rt.click("session-s0");
    run(&mut rt, 0.2);
    assert!(label(&rt).contains("parada"), "{}", label(&rt));
}

#[test]
fn closing_a_row_is_saved_where_the_host_keeps_it() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    rt.click(FOLD_A);
    run(&mut rt, 0.3);
    assert!(get(&rt, "session-s0").is_none());
    rt.click("section-0");
    run(&mut rt, 0.3);
    rt.click(FOLD_D);
    run(&mut rt, 0.3);
    let edits: Vec<_> = host
        .wrote()
        .into_iter()
        .map(|c| match c {
            Command::EditSidebar { edit } => edit,
            other => panic!("{other:?}"),
        })
        .collect();
    let path = |p: &str| format!("/exemplo/{p}");
    let wanted = [
        LayoutOp::SetOpened(path("proj-a"), false),
        LayoutOp::ToggleFold(Slot::Group(0)),
        LayoutOp::SetOpened(path("proj-d"), true),
    ];
    assert_eq!(edits, wanted);
    assert!(rt.state.model.notices.is_empty(), "nothing to say about it");
    // Another window has it as this one left it.
    let other = open(&host);
    assert!(
        get(&other, "session-s0").is_none()
            && get(&other, "nothing-project-/exemplo/proj-d").is_some()
    );
}

#[test]
fn the_keyboard_moves_a_session_and_the_notice_puts_it_back() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    walk_to(&mut rt, "session-s0");
    alt(&mut rt, Key::Down);
    assert!(before(&rt, "session-s1", "session-s0"));
    assert_eq!(focused(&rt).as_deref(), Some("session-s0"), "it goes along");
    assert_eq!(says(&rt, "Sessão movida"), 1);
    run(&mut rt, 0.5);
    command(&mut rt, 'z');
    run(&mut rt, 1.0);
    assert!(before(&rt, "session-s0", "session-s1"));
    assert_eq!(host.wrote().len(), 2);
    assert_eq!(says(&rt, "Sessão movida"), 0);
}

#[test]
fn a_project_is_dragged_to_another_place_and_the_notice_leaves_by_itself() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    // Closed, all of them are on screen.
    for key in [FOLD_A, "fold-/exemplo/proj-b", FOLD_C] {
        rt.click(key);
        run(&mut rt, 0.3);
    }
    let (x, y) = middle(&rt, C);
    let [_, top, _, h] = get(&rt, A).unwrap().rect;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for step in 1..=10 {
        let part = step as f32 / 10.0;
        rt.pointer_move(x, y + (top + h / 4.0 - y) * part);
        rt.frame(FRAME);
    }
    rt.pointer_up(x, top + h / 4.0);
    run(&mut rt, 0.5);
    assert!(before(&rt, C, A), "{:?}", rows(&rt));
    assert_eq!(says(&rt, "Projeto movido"), 1);
    assert_eq!(host.wrote().len(), 4, "three were closed, one was moved");
    rt.pointer_move(900.0, 200.0);
    run(&mut rt, 10.0);
    assert_eq!(says(&rt, "Projeto movido"), 0);
}

#[test]
fn a_refused_move_goes_back_and_says_why_until_it_is_closed() {
    let host = TestHost::new(Scenario::Refuses);
    let mut rt = open(&host);
    walk_to(&mut rt, "session-s0");
    alt(&mut rt, Key::Down);
    assert!(before(&rt, "session-s0", "session-s1"));
    run(&mut rt, 20.0);
    assert_eq!(says(&rt, "A sessão não foi movida"), 1);
    assert_eq!(says(&rt, "Esse projeto saiu da lista."), 1);
    assert_eq!(host.wrote().len(), 1, "it is not sent again");
}

#[test]
fn a_move_whose_answer_was_lost_is_never_sent_again_and_the_lists_are_read_again() {
    let host = TestHost::new(Scenario::HoldsWrites);
    host.link(up());
    let mut rt = open(&host);
    walk_to(&mut rt, "session-s0");
    alt(&mut rt, Key::Down);
    assert!(before(&rt, "session-s1", "session-s0"), "at once");
    run(&mut rt, 11.0);
    assert_eq!(says(&rt, "O Moe ainda não confirmou"), 1);
    host.link(down());
    run(&mut rt, 0.2);
    assert!(before(&rt, "session-s0", "session-s1"));
    assert_eq!(says(&rt, "Confira na lista"), 1);
    assert_eq!(says(&rt, "O Moe ainda não confirmou"), 0);
    host.link(up());
    run(&mut rt, 1.0);
    assert!(host.wrote().is_empty());
    assert!(rt.state.model.pending.is_empty());
}

#[test]
fn with_no_connection_nothing_is_sent_and_it_says_so() {
    let host = TestHost::new(Scenario::Ready);
    host.link(up());
    let mut rt = open(&host);
    walk_to(&mut rt, "session-s0");
    host.link(down());
    alt(&mut rt, Key::Down);
    assert!(before(&rt, "session-s0", "session-s1"));
    assert_eq!(says(&rt, "Nada foi enviado"), 1);
    host.link(up());
    run(&mut rt, 1.0);
    assert!(host.wrote().is_empty());
}

#[test]
fn from_another_computer_rows_close_here_and_the_order_stays() {
    let host = TestHost::new(Scenario::Ready);
    let far = Connection {
        open_host: None,
        ..host.named("a")
    };
    let mut rt = open_in((1200.0, 1500.0), vec![far]);
    for key in ["section-0", FOLD_C, FOLD_D] {
        rt.click(key);
        run(&mut rt, 0.3);
    }
    walk_to(&mut rt, "session-s0");
    alt(&mut rt, Key::Down);
    assert!(before(&rt, "session-s0", "session-s1"));
    assert!(host.wrote().is_empty());
    let why = moe_rune::actions::find("row-down").unwrap();
    let why = why.blocked(&rt.state).unwrap();
    assert!(why.contains("computador"), "{why}");
}

fn found(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .iter()
        .filter_map(|e| {
            Some(
                e.key
                    .as_deref()?
                    .strip_prefix("commands-option-")?
                    .to_string(),
            )
        })
        .collect()
}

#[test]
fn the_search_finds_sessions_by_name_first_then_projects_then_the_words_of_conversations() {
    let mut rt = open(&TestHost::new(Scenario::Ready));
    command(&mut rt, 'k');
    // What waits for the person is there before anything is typed.
    assert_eq!(found(&rt)[0], "session:s2");
    typed(&mut rt, "icones 17");
    run(&mut rt, 0.05);
    assert_eq!(found(&rt)[0], "session:s16");
    press(&mut rt, Key::Enter);
    run(&mut rt, 0.5);
    assert_eq!(rt.state.model.open.as_deref(), Some("s16"));
    assert!(get(&rt, "session-s16").is_some(), "{:?}", rows(&rt));
    command(&mut rt, 'k');
    typed(&mut rt, "pessoal");
    run(&mut rt, 0.05);
    // No session has the word in its own name, so the project is before the ones that are in it.
    assert_eq!(found(&rt)[0], "project:/exemplo/proj-c");
    command(&mut rt, 'k');
    command(&mut rt, 'k');
    typed(&mut rt, "guarda-chuva");
    run(&mut rt, 0.05);
    assert_eq!(says(&rt, "Buscando nas conversas"), 1);
    run(&mut rt, 0.5);
    assert_eq!(found(&rt), ["session:s3", "session:s9", "session:s30"]);
    assert_eq!(says(&rt, "arquivada"), 1);
    // An archived one opens where it can be seen.
    press(&mut rt, Key::Enter);
    run(&mut rt, 0.5);
    assert_eq!(rt.state.model.open.as_deref(), Some("s3"));
    assert!(get(&rt, "session-s3").is_some());
}

#[test]
fn a_late_answer_to_other_words_is_dropped_and_a_slow_or_failed_search_can_be_asked_again() {
    let host = TestHost::new(Scenario::SearchNoAnswer);
    let mut rt = open(&host);
    command(&mut rt, 'k');
    typed(&mut rt, "guarda");
    run(&mut rt, 0.5);
    typed(&mut rt, "-chuva");
    host.release(false);
    host.set(Scenario::Ready);
    rt.frame(FRAME);
    assert!(!found(&rt).contains(&"session:s9".to_string()));
    run(&mut rt, 0.5);
    assert_eq!(says(&rt, "trecho com guarda-chuva"), 3);
    host.set(Scenario::SearchNoAnswer);
    typed(&mut rt, "s");
    run(&mut rt, 11.0);
    assert_eq!(found(&rt), ["retry"]);
    host.set(Scenario::SearchFails);
    press(&mut rt, Key::Enter);
    assert_eq!(says(&rt, "falha de exemplo"), 1);
    host.set(Scenario::Ready);
    press(&mut rt, Key::Enter);
    assert!(found(&rt).contains(&"session:s9".to_string()));
}

#[test]
fn a_session_can_be_found_and_opened_with_the_mouse_alone_in_every_list() {
    let mut rt = open(&TestHost::new(Scenario::Ready));
    rt.click("filter");
    run(&mut rt, 0.5);
    rt.click("filter-archived");
    run(&mut rt, 0.5);
    assert_eq!(rows(&rt), ["section-pinned", A, "session-s3"]);
    rt.click("session-s3");
    run(&mut rt, 0.2);
    assert_eq!(rt.state.model.open.as_deref(), Some("s3"));
    rt.click("filter");
    run(&mut rt, 0.5);
    rt.click("filter-all");
    run(&mut rt, 0.5);
    command(&mut rt, 'e');
    assert_eq!(rt.state.model.tab, Tab::Chats);
    assert_eq!(rows(&rt), ["session-s4"]);
    command(&mut rt, 'e');
    rt.click("session-s6");
    run(&mut rt, 0.2);
    assert_eq!(rt.state.model.open.as_deref(), Some("s6"));
    rt.click("back");
    run(&mut rt, 0.2);
    assert_eq!(rt.state.model.open.as_deref(), Some("s3"));
    rt.click("forward");
    run(&mut rt, 0.2);
    assert_eq!(rt.state.model.open.as_deref(), Some("s6"));
}

#[test]
fn projects_that_do_not_load_say_so_and_leave_the_sessions_by_folder() {
    let host = TestHost::new(Scenario::ProjectsFail);
    let mut rt = open(&host);
    assert!(get(&rt, "projects-failed").is_some() && get(&rt, "session-s0").is_some());
    host.set(Scenario::Ready);
    rt.click("projects-retry");
    run(&mut rt, 0.3);
    assert!(get(&rt, "projects-failed").is_none() && get(&rt, "section-pinned").is_some());
}

#[test]
fn the_summary_shows_when_the_pointer_rests_and_from_the_conversations_menu() {
    let mut rt = open(&TestHost::new(Scenario::Ready));
    let (x, y) = middle(&rt, "session-s1");
    rt.pointer_move(x, y);
    run(&mut rt, 0.2);
    assert_eq!(says(&rt, "arquivos mudados"), 0, "a pass shows nothing");
    rt.pointer_move(x + 1.0, y);
    run(&mut rt, 1.0);
    assert_eq!(says(&rt, "3 arquivos mudados"), 1);
    assert_eq!(says(&rt, "Medir de novo"), 1);
    rt.pointer_move(900.0, 500.0);
    run(&mut rt, 1.0);
    assert_eq!(says(&rt, "arquivos mudados"), 0);
    rt.click("session-s1");
    run(&mut rt, 0.2);
    command(&mut rt, 'i');
    run(&mut rt, 0.5);
    assert_eq!(says(&rt, "3 arquivos mudados"), 1);
    press(&mut rt, Key::Escape);
    run(&mut rt, 0.5);
    assert_eq!(says(&rt, "arquivos mudados"), 0);
}

#[test]
fn the_smallest_window_keeps_every_row_and_button_inside_and_the_sidebar_can_go() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in((720.0, 480.0), vec![host.named("a")]);
    let side = get(&rt, "sidebar").unwrap().rect;
    let parts = [
        "sidebar-toggle",
        "back",
        "forward",
        "filter",
        "search",
        "tabs",
        "help",
        "more",
    ];
    for key in parts.into_iter().map(String::from).chain(rows(&rt)) {
        let [x, _, w, _] = get(&rt, &key).unwrap_or_else(|| panic!("no {key}")).rect;
        assert!(
            x >= side[0] && x + w <= side[0] + side[2] + 0.5,
            "{key}: {x} {w}"
        );
    }
    for f in ["waiting", "running", "idle", "archived", "all"] {
        rt.click("filter");
        run(&mut rt, 0.5);
        rt.click(&format!("filter-{f}"));
        run(&mut rt, 0.5);
        let [x, _, w, _] = get(&rt, "filter").unwrap().rect;
        assert!(x + w <= side[0] + side[2], "{f}: {x} {w}");
    }
    assert!(get(&rt, "conversation").unwrap().rect[2] > 300.0);
    let had = get(&rt, "conversation").unwrap().rect[2];
    command(&mut rt, 'b');
    run(&mut rt, 1.0);
    assert!(get(&rt, "sidebar").is_none() && get(&rt, "search").is_some());
    assert!(get(&rt, "conversation").unwrap().rect[2] > had);
    // What is said about the connection is still said.
    host.link(down());
    run(&mut rt, 0.2);
    assert_eq!(says(&rt, "Sem conexão com o Moe"), 1);
    rt.click("sidebar-toggle");
    run(&mut rt, 0.5);
    assert!(get(&rt, "sidebar").is_some());
}

#[test]
fn being_offline_is_said_once() {
    let host = TestHost::new(Scenario::Ready);
    host.link(down());
    let mut rt = open(&host);
    run(&mut rt, 1.0);
    assert_eq!(says(&rt, "Sem conexão"), 1);
    assert!(!rt.animating(), "nothing moves while it waits");
    host.link(up());
    run(&mut rt, 0.3);
    assert_eq!(says(&rt, "Sem conexão"), 0);
    assert!(get(&rt, "session-s0").is_some());
}
