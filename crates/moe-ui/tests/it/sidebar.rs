//! The sidebar by mouse and by keyboard: finding and opening a session, closing and moving rows, and what is said of a write that was done,
//! refused, lost or slow.

use moe_proto::client::Link;
use moe_proto::{Command, Event, LayoutOp, SessionStatus, Slot};
use moe_ui::app::{Connection, State, app};
use moe_ui::bare::Bare;
use moe_ui::fixture::{Scenario, TestHost, window};
use moe_ui::load::Load;
use moe_ui::model::{Event as Do, Patience};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const A: &str = "project-/exemplo/proj-a";
const C: &str = "project-/exemplo/proj-c";
/// The caret of a row, which alone closes it with the pointer.
const FOLD_A: &str = "fold-/exemplo/proj-a";
const FOLD_C: &str = "fold-/exemplo/proj-c";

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

/// Card MOE-1315: the ⋯ of a project at rest was drawn over the time of its last answer.
#[test]
fn the_time_of_a_still_project_is_beside_its_menu_and_never_under_it() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    for n in 0..48 {
        let mut one = moe_ui::fixture::session(n);
        one.status = SessionStatus::Idle;
        // The time in the row of a project is the one of its orchestrator.
        if let Some(place) = one.place.as_mut().filter(|_| n == 0) {
            place.role = "coordinator".into();
        }
        host.emit(Event::SessionUpserted { session: one });
    }
    run(&mut rt, 1.0);
    let look = |rt: &Runtime<State>| {
        let all = rt.elements();
        let is_more = |e: &&ElementInfo| {
            let key = e.key.as_deref().unwrap_or_default();
            !e.exiting && key.starts_with("project-more-")
        };
        let mut times = 0;
        for more in all.iter().filter(is_more) {
            let [x, y, w, h] = more.rect;
            // What the page beside the list says at the same height is not of the row.
            let row = |e: &&ElementInfo| {
                let mid = e.rect[1] + e.rect[3] / 2.0;
                let of_row = e.rect[0] < x + w && y < mid && mid < y + h;
                !e.exiting && e.text.is_some() && of_row
            };
            for words in all.iter().filter(row) {
                let end = words.rect[0] + words.rect[2];
                assert!(end <= x + 0.5, "{:?} is under {:?}", words.text, more.key);
                times += usize::from(x - end < h);
            }
        }
        times
    };
    assert!(look(&rt) > 0, "no project says when it last answered");
    // The same with the pointer on a row.
    let [x, y, _, h] = get(&rt, A).unwrap().rect;
    rt.pointer_move(x + h, y + h / 2.0);
    run(&mut rt, 1.0);
    look(&rt);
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
fn the_keyboard_moves_a_session_and_the_notice_puts_it_back() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    walk_to(&mut rt, "session-s0");
    alt(&mut rt, Key::Down);
    assert!(before(&rt, "session-s1", "session-s0"));
    assert_eq!(focused(&rt).as_deref(), Some("session-s0"), "it goes along");
    assert_eq!(says(&rt, "Sessão movida"), 1);
    run(&mut rt, 0.5);
    let mut keys = rt.elements().into_iter().filter_map(|e| e.key);
    let undo = keys.find(|k| k.starts_with("undo-")).expect("no undo");
    rt.click(&undo);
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
    // By its name: under the pointer its buttons are over the other half.
    let y = middle(&rt, C).1;
    let x = get(&rt, C).unwrap().rect[0] + 60.0;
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
fn a_click_on_the_name_of_a_group_closes_it() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    // Closed, the project above leaves the group on screen.
    rt.click(FOLD_A);
    run(&mut rt, 0.3);
    rt.click("section-0");
    run(&mut rt, 0.3);
    let edit = LayoutOp::ToggleFold(Slot::Group(0));
    assert_eq!(host.wrote()[1..], [Command::EditSidebar { edit }]);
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
    let mut rt = open_in(moe_kit::WINDOW_MIN, vec![host.named("a")]);
    let side = get(&rt, "sidebar").unwrap().rect;
    let parts = [
        "sidebar-toggle",
        "back",
        "forward",
        "filter",
        "search",
        "more",
    ];
    for key in parts.into_iter().map(String::from).chain(rows(&rt)) {
        let [x, _, w, _] = get(&rt, &key).unwrap_or_else(|| panic!("no {key}")).rect;
        // Without a Mac's window buttons it is at the corner, over the column of the projects.
        let corner = key == "sidebar-toggle" && !cfg!(target_os = "macos");
        let from = if corner { 0.0 } else { side[0] };
        assert!(
            x >= from && x + w <= side[0] + side[2] + 0.5,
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
    assert!(get(&rt, "home").unwrap().rect[2] > 300.0);
    let had = get(&rt, "home").unwrap().rect[2];
    command(&mut rt, 'b');
    run(&mut rt, 1.0);
    assert!(get(&rt, "sidebar").is_none() && get(&rt, "search").is_some());
    assert!(get(&rt, "home").unwrap().rect[2] > had);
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

/// The window with nothing drawn, and the keyboard on the first session.
fn bare(host: &TestHost) -> Bare {
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.at_row = Some("session-s0".into());
    w
}

fn alt_down(w: &mut Bare) {
    let mods = Mods {
        alt: true,
        ..Mods::default()
    };
    w.key(Key::Down, mods);
}

/// Whether the first session is above the second.
fn in_order(w: &Bare) -> bool {
    let rows = w.rows();
    let at = |key: &str| rows.iter().position(|r| r == key).unwrap();
    at("session-s0") < at("session-s1")
}

#[test]
fn closing_a_row_is_saved_where_the_host_keeps_it() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host);
    let path = |p: &str| format!("/exemplo/{p}");
    for (key, arrow) in [
        (A.to_string(), Key::Left),
        ("section-0".into(), Key::Left),
        (format!("project-{}", path("proj-d")), Key::Right),
    ] {
        w.at_row = Some(key);
        w.key(arrow, Mods::default());
    }
    let edit = |edit| Command::EditSidebar { edit };
    let wanted = [
        edit(LayoutOp::SetOpened(path("proj-a"), false)),
        edit(LayoutOp::ToggleFold(Slot::Group(0))),
        edit(LayoutOp::SetOpened(path("proj-d"), true)),
    ];
    assert_eq!(host.wrote(), wanted);
    assert!(w.model.notices.is_empty(), "nothing to say about it");
    // Another window has it as this one left it.
    let other = bare(&host).rows();
    assert_eq!(other, w.rows());
    let has = |key: &str| other.iter().any(|r| r == key);
    assert!(!has("session-s0") && has("nothing-project-/exemplo/proj-d"));
}

#[test]
fn a_refused_move_goes_back_and_says_why_until_it_is_closed() {
    let host = TestHost::new(Scenario::Refuses);
    let mut w = bare(&host);
    alt_down(&mut w);
    assert!(in_order(&w));
    w.wait(20.0);
    assert_eq!(w.told("A sessão não foi movida"), 1);
    assert_eq!(w.told("Esse projeto saiu da lista."), 1);
    assert_eq!(host.wrote().len(), 1, "it is not sent again");
}

#[test]
fn a_move_whose_answer_was_lost_is_never_sent_again_and_the_lists_are_read_again() {
    let host = TestHost::new(Scenario::HoldsWrites);
    host.link(up());
    let mut w = bare(&host);
    alt_down(&mut w);
    assert!(!in_order(&w), "at once");
    w.wait(11.0);
    assert_eq!(w.model.pending[0].patience, Patience::Slow);
    host.link(down());
    w.turn();
    assert!(in_order(&w));
    assert_eq!(w.told("Confira na lista"), 1);
    // It had arrived after all, and only the list says so.
    host.write(&Command::MoveSession {
        session_id: "s0".into(),
        before: "s2".into(),
    });
    host.link(up());
    w.turn();
    assert!(host.wrote().is_empty() && w.model.pending.is_empty());
    assert!(!in_order(&w), "the list was not read again");
}

#[test]
fn with_no_connection_nothing_is_sent_and_it_says_so() {
    let host = TestHost::new(Scenario::Ready);
    host.link(up());
    let mut w = bare(&host);
    host.link(down());
    w.turn();
    alt_down(&mut w);
    assert!(in_order(&w));
    assert_eq!(w.told("Nada foi enviado"), 1);
    host.link(up());
    w.turn();
    assert!(host.wrote().is_empty());
}

#[test]
fn from_another_computer_rows_close_here_and_the_order_stays() {
    let host = TestHost::new(Scenario::Ready);
    let far = Connection {
        open_host: None,
        peer: None,
        ..host.named("a")
    };
    let mut w = Bare::new(window(vec![far]));
    w.at_row = Some(C.into());
    let rows = w.rows().len();
    w.key(Key::Left, Mods::default());
    assert!(w.rows().len() < rows);
    w.at_row = Some("session-s0".into());
    alt_down(&mut w);
    assert!(in_order(&w));
    assert!(host.wrote().is_empty());
    let why = moe_ui::actions::find("row-down").unwrap();
    let why = why.blocked(&w).unwrap();
    assert!(why.contains("computador"), "{why}");
}

#[test]
fn the_search_finds_sessions_by_name_first_then_projects_then_the_words_of_conversations() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host);
    w.act("search");
    // What waits for the person is there before anything is typed.
    assert_eq!(w.lines()[0], "session:s2");
    w.look_for("icones 17");
    assert_eq!(w.lines()[0], "session:s16");
    w.in_search(Key::Enter);
    assert_eq!(w.model.open.as_deref(), Some("s16"));
    assert!(w.rows().contains(&"session-s16".to_string()));
    w.act("search");
    w.look_for("pessoal");
    // No session has the word in its own name, so the project is before the ones that are in it.
    assert_eq!(w.lines()[0], "project:/exemplo/proj-c");
    w.look_for("guarda-chuva");
    assert!(w.lines().is_empty(), "{:?}", w.lines());
    w.wait(0.5);
    assert_eq!(w.lines(), ["session:s3", "session:s9", "session:s30"]);
    // An archived one opens where it can be seen.
    w.in_search(Key::Enter);
    assert_eq!(w.model.open.as_deref(), Some("s3"));
    assert!(w.rows().contains(&"session-s3".to_string()));
}

#[test]
fn a_late_answer_to_other_words_is_dropped_and_a_slow_or_failed_search_can_be_asked_again() {
    let host = TestHost::new(Scenario::SearchNoAnswer);
    let mut w = bare(&host);
    let has = |w: &Bare| w.lines().contains(&"session:s9".to_string());
    w.act("search");
    w.look_for("guarda");
    w.wait(0.5);
    w.look_for("guarda-chuva");
    host.release(false);
    host.set(Scenario::Ready);
    w.turn();
    assert!(!has(&w));
    w.wait(0.5);
    assert!(has(&w));
    host.set(Scenario::SearchNoAnswer);
    w.look_for("guarda-chuvas");
    w.wait(0.5);
    w.wait(11.0);
    assert_eq!(w.lines(), ["retry"]);
    host.set(Scenario::SearchFails);
    w.in_search(Key::Enter);
    let load = |w: &Bare| {
        matches!(
            w.model.search.as_ref().unwrap().hits.load,
            Load::Failed { .. }
        )
    };
    assert!(load(&w));
    host.set(Scenario::Ready);
    w.in_search(Key::Enter);
    assert!(has(&w));
}

#[test]
fn a_filter_shows_only_its_sessions_and_the_way_back_goes_through_them() {
    let mut w = bare(&TestHost::new(Scenario::Ready));
    let has = |w: &Bare, key: &str| w.rows().iter().any(|r| r == key);
    w.act("filter-running");
    assert!(has(&w, "session-s0") && has(&w, "session-s5") && !has(&w, "session-s1"));
    w.act("filter-archived");
    assert_eq!(w.rows(), ["section-pinned", A, "session-s3"]);
    w.act("filter-all");
    for id in ["s3", "s6"] {
        w.send(Do::Open(id.into()));
    }
    w.act("nav-back");
    assert_eq!(w.model.open.as_deref(), Some("s3"));
    w.act("nav-forward");
    assert_eq!(w.model.open.as_deref(), Some("s6"));
}
