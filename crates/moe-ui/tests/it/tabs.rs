//! Any place of Moe in a tab (MOE-1573), by the keys and the presses of a person. The rules are in docs/state-machines/columns.md, and the ones of
//! two conversations side by side are in columns.rs.

use moe_core::tiles::Pane;
use moe_kit::check::broken;
use moe_proto::Command;
use moe_ui::actions::find;
use moe_ui::app::State;
use moe_ui::files::Shelf;
use moe_ui::fixture::{Scenario, TestHost};
use moe_ui::kept;
use moe_ui::parts::part;
use rune::{Key, Mods, Runtime};

use super::columns::{
    SIDE, at, draft, drawn, get, key, keys, middle, open, press, press_at, press_with, rect, run,
    says, types,
};

const A: &str = "/exemplo/proj-a";
const WIDE: (f32, f32) = (2560.0, 1440.0);

fn there(rt: &Runtime<State>, key: &str) -> bool {
    get(rt, key).is_some()
}

/// The project has its orchestrator.
fn orchestrated() -> TestHost {
    leads(Scenario::Ready)
}

fn leads(scenario: Scenario) -> TestHost {
    let host = TestHost::new(scenario);
    host.write(&Command::PromoteOrchestrator {
        session_id: "s1".into(),
        replace: false,
    });
    host
}

/// The list of one project, with the parts that have its places open.
fn project(host: &TestHost, size: (f32, f32)) -> Runtime<State> {
    let mut rt = at(host, size, |_| ());
    press(&mut rt, &format!("rail-{A}"));
    run(&mut rt, 0.5);
    if open(&rt).is_empty() {
        let all = rt.elements();
        let talk = |k: &String| k.starts_with("session-s");
        let mut keys = all.iter().filter_map(|e| e.key.clone());
        let talk = keys.find(talk).expect("it has a conversation");
        press(&mut rt, &talk);
    }
    for (row, part) in [("go-source", "part-code"), ("go-terminal", "part-")] {
        if there(&rt, row) {
            continue;
        }
        let all = rt.elements();
        let keys = all.iter().filter(|e| !e.exiting);
        let keys: Vec<_> = keys.filter_map(|e| e.key.clone()).collect();
        for of in keys.iter().filter(|k| k.starts_with(part)) {
            if !there(&rt, row) {
                press(&mut rt, of);
            }
        }
    }
    rt
}

/// A conversation, the issues and the code of a project, in this order; the code is the active one.
fn three(host: &TestHost) -> Runtime<State> {
    let mut rt = project(host, WIDE);
    press_with(&mut rt, "go-board", Mods::CMD);
    press_with(&mut rt, "go-source", Mods::CMD);
    assert_eq!(keys(&rt).len(), 3, "{:?}", keys(&rt));
    assert_eq!(rt.state.files.shelf, Some(Shelf::Source));
    rt
}

/// A press at the top of the tab at this place, where nothing is done.
fn enter(rt: &mut Runtime<State>, n: usize) {
    let [x, y, w, _] = rect(rt, &format!("column-{}", drawn(rt)[n]));
    press_at(rt, (x + w * 0.5, y + 4.0));
}

fn places(rt: &Runtime<State>) -> Vec<&'static str> {
    let named = [
        ("talk-column", "talk"),
        ("board-page", "issues"),
        ("files", "code"),
    ];
    let all = rt.elements();
    let of = |column: &str| {
        let [x, _, w, _] = rect(rt, &format!("column-{column}"));
        let inside = |k: &str| {
            let mut all = all.iter().filter(|e| !e.exiting);
            all.any(|e| e.key.as_deref() == Some(k) && e.rect[0] > x - 2.0 && e.rect[0] < x + w)
        };
        named.iter().find(|n| inside(n.0)).map_or("", |n| n.1)
    };
    drawn(rt).iter().map(|c| of(c)).collect()
}

/// MOE-1621: Cmd+T opens a tab that asks. What is picked opens in it, Escape leaves all as it was, and the last one closed comes back.
#[test]
fn a_new_tab_asks_what_to_open_and_a_closed_one_comes_back() {
    let host = orchestrated();
    let mut rt = three(&host);
    let new = |rt: &mut Runtime<State>| key(rt, Key::Command('t'), Mods::CMD);
    new(&mut rt);
    assert_eq!(keys(&rt).len(), 4);
    assert!(there(&rt, "tab-query") && there(&rt, "tab-page-board"));
    whole(&rt, "it asks");
    key(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(
        (keys(&rt).len(), rt.state.files.shelf),
        (3, Some(Shelf::Source))
    );

    new(&mut rt);
    types(&mut rt, "Testar a conex");
    assert!(
        !there(&rt, "tab-page-board"),
        "what is found takes the room"
    );
    key(&mut rt, Key::Enter, Mods::NONE);
    run(&mut rt, 0.5);
    let found = open(&rt).to_string();
    assert!(!found.is_empty() && keys(&rt).contains(&found.as_str()));
    assert_eq!((keys(&rt).len(), there(&rt, "tab-query")), (4, false));

    key(&mut rt, Key::Command('w'), Mods::CMD);
    assert!(keys(&rt).len() == 3 && !keys(&rt).contains(&found.as_str()));
    key(&mut rt, Key::Command('t'), Mods::CMD | Mods::SHIFT);
    assert_eq!((keys(&rt).len(), open(&rt)), (4, found.as_str()));

    // A conversation that is in a tab already is gone to, and the one that asked has nothing more to say.
    key(&mut rt, Key::Command('w'), Mods::CMD);
    let first = open_talk(&rt);
    let title = rt
        .state
        .model
        .session(&first)
        .expect("it is there")
        .title
        .clone();
    new(&mut rt);
    types(&mut rt, &title);
    key(&mut rt, Key::Enter, Mods::NONE);
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt).len(), open(&rt)), (3, first.as_str()));
}

/// The menu of a row opens it in a new tab or in this one, and the page of an issue has a tab too.
#[test]
fn the_menu_of_a_row_asks_where_it_opens() {
    let host = leads(Scenario::Board);
    let mut rt = project(&host, WIDE);
    let menu = |rt: &mut Runtime<State>, row: &str, pick: &str| {
        let (x, y) = middle(rect(rt, row));
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        run(rt, 0.4);
        press(rt, pick);
        run(rt, 0.5);
    };
    menu(&mut rt, "go-board", "place-tab");
    assert_eq!(places(&rt), ["talk", "issues"]);
    menu(&mut rt, "go-source", "place-here");
    assert_eq!(places(&rt), ["talk", "code"]);
    press(&mut rt, "go-board");
    run(&mut rt, 0.5);
    press_with(&mut rt, "card-at-41", Mods::CMD);
    run(&mut rt, 0.5);
    assert_eq!(keys(&rt).len(), 3);
    assert_eq!(moe_ui::board::page(&rt.state), Some(41));
    assert!(places(&rt).contains(&"issues"), "the list is still beside");
}

/// An issue that waits in the inbox is edited from its own tab, with another page beside it.
#[test]
fn an_issue_is_edited_from_its_tab() {
    let host = leads(Scenario::Board);
    let mut rt = project(&host, WIDE);
    press(&mut rt, "go-board");
    run(&mut rt, 0.5);
    press_with(&mut rt, "card-at-41", Mods::CMD);
    run(&mut rt, 0.5);
    press(&mut rt, "open-card-edit");
    run(&mut rt, 1.0);
    press(&mut rt, "card-title");
    types(&mut rt, " hoje");
    press(&mut rt, "card-edit-save");
    run(&mut rt, 1.0);
    let title = |rt: &Runtime<State>| rt.state.model.card_of(41).map(|c| c.title.clone());
    assert!(title(&rt).is_some_and(|t| t.ends_with(" hoje")));
    assert!(!there(&rt, "edit-card-dialog"));
}

/// MOE-1621: on a phone one tab shows at a time. A finger that stays on a line opens it in another, and a button has the list of them.
#[test]
fn a_phone_has_one_tab_at_a_time_and_a_button_with_all() {
    let host = leads(Scenario::Board);
    let mut rt = project(&host, WIDE);
    let talk = open(&rt).to_string();
    rt.set_viewport((390.0, 844.0), 1.0);
    run(&mut rt, 0.5);
    assert!(!there(&rt, "tabs"), "there is one");
    let new = find("tab-new").expect("it is there");
    rt.update(|s, tx| new.press(s, tx));
    run(&mut rt, 0.5);
    assert!(there(&rt, "tab-query") && there(&rt, "tabs"));
    whole(&rt, "it asks");
    press(&mut rt, "tab-page-board");
    run(&mut rt, 0.5);
    assert!(rt.state.model.board.is_some() && !there(&rt, "tab-query"));
    press(&mut rt, "tabs");
    run(&mut rt, 0.4);
    whole(&rt, "the list of them");
    press(&mut rt, "tab-go-0");
    run(&mut rt, 0.5);
    assert_eq!(
        (open(&rt), rt.state.model.board.is_some()),
        (talk.as_str(), false)
    );
    press(&mut rt, "tabs");
    run(&mut rt, 0.4);
    press(&mut rt, "tabs-column-close");
    run(&mut rt, 0.5);
    assert!(
        rt.state.model.board.is_some() && !there(&rt, "tabs"),
        "one is left"
    );
}

/// Each frame of something that moves drew the pages beside again, whole: 20 times what a frame costs with one page (MOE-1573).
#[test]
fn a_tab_beside_is_drawn_again_when_something_changed_and_by_no_other_frame() {
    let host = orchestrated();
    let mut rt = three(&host);
    run(&mut rt, 1.0);
    let drawn = |rt: &Runtime<State>| moe_ui::columns::pages_drawn(&rt.state);
    let before = drawn(&rt);
    run(&mut rt, 2.0);
    let still = drawn(&rt) - before;
    assert!(still <= 4, "{still} pages in 120 frames of nothing");

    // What the Host says of an issue is seen in the tab of the issues, which is not the active one.
    let mut all = moe_ui::fixture::board::all(false).into_iter();
    let mut card = all.find(|c| c.id == 41).expect("it is there");
    card.title = "Outro nome para ela".into();
    assert!(!says(&rt, &card.title));
    let title = card.title.clone();
    host.emit(moe_proto::Event::CardChanged { card });
    run(&mut rt, 0.5);
    assert!(says(&rt, &title));
    assert_eq!(
        rt.state.files.shelf,
        Some(Shelf::Source),
        "the code is the active one"
    );
    let after = drawn(&rt) - before - still;
    assert!((1..=8).contains(&after), "{after} pages for one change");
}

fn open_talk(rt: &Runtime<State>) -> String {
    let all = keys(rt);
    let talk = all.iter().find(|k| !k.starts_with("page-"));
    talk.expect("one is a conversation").to_string()
}

fn whole(rt: &Runtime<State>, at: &str) {
    let found = broken(rt, part);
    assert!(found.is_empty(), "{at}: {found:#?}");
}

#[test]
fn three_places_are_side_by_side_and_each_keeps_what_was_written_in_it() {
    let host = TestHost::new(Scenario::Board);
    let mut rt = three(&host);
    assert_eq!(places(&rt), ["talk", "issues", "code"]);
    whole(&rt, "three");
    let first = open_talk(&rt);
    assert!(
        there(&rt, &format!("column-close-{first}")),
        "the conversation has the top of a tab that is not active, with its name"
    );
    press(&mut rt, "file-in-Cargo.toml");
    assert_eq!(rt.state.files.path.as_deref(), Some("Cargo.toml"));
    assert_eq!(places(&rt), ["talk", "issues", "code"]);
    // One press in the field of the issues makes that the active one, and the words go there.
    press(&mut rt, "ask-text");
    assert_eq!(rt.state.model.board.as_deref(), Some(A));
    assert!(rt.state.files.shelf.is_none(), "the code is of the other");
    types(&mut rt, "um pedido");
    assert_eq!(rt.state.board.ask.text, "um pedido");
    let talk = open_talk(&rt);
    press(&mut rt, &format!("composer-text-{talk}"));
    types(&mut rt, "uma conversa");
    assert_eq!(draft(&rt, &talk), "uma conversa");
    assert!(rt.state.model.board.is_none());
    enter(&mut rt, 1);
    assert_eq!(rt.state.board.ask.text, "um pedido");
    enter(&mut rt, 2);
    assert_eq!(rt.state.files.path.as_deref(), Some("Cargo.toml"));
    assert_eq!(draft(&rt, &talk), "uma conversa");
}

#[test]
fn each_page_is_where_it_was_scrolled_when_its_tab_is_back_on_the_screen() {
    let host = TestHost::new(Scenario::Board);
    let mut rt = three(&host);
    let top = |rt: &Runtime<State>| {
        let all = rt.elements();
        let lane = |k: &str| k.starts_with("lane-");
        let first = all.iter().find(|e| e.key.as_deref().is_some_and(lane));
        first.expect("the issues are there").rect[1]
    };
    rt.set_viewport((2560.0, 700.0), 1.0);
    run(&mut rt, 0.5);
    let was = top(&rt);
    let (x, _) = middle(rect(&rt, &format!("column-{}", drawn(&rt)[1])));
    rt.pointer_move(x, 350.0);
    rt.wheel(x, 350.0, -220.0);
    run(&mut rt, 0.8);
    let now = top(&rt);
    assert!(now < was - 50.0, "it scrolls by itself: {was} {now}");
    for n in [1, 2] {
        enter(&mut rt, n);
        assert!((top(&rt) - now).abs() < 1.0, "a press moves nothing");
    }
    // With no room it waits, and comes back to where it was.
    rt.set_viewport((1000.0, 700.0), 1.0);
    run(&mut rt, 0.5);
    assert!(!there(&rt, "board-page"));
    rt.set_viewport((2560.0, 700.0), 1.0);
    run(&mut rt, 0.8);
    assert!((top(&rt) - now).abs() < 2.0, "{} {now}", top(&rt));
}

#[test]
fn the_keys_are_for_the_active_one_and_go_from_one_to_the_next() {
    let host = TestHost::new(Scenario::Board);
    let mut rt = three(&host);
    let talk = open_talk(&rt);
    key(&mut rt, Key::Left, SIDE);
    assert!(rt.state.model.board.is_some() && rt.state.files.shelf.is_none());
    types(&mut rt, "nada");
    assert_eq!(
        draft(&rt, &talk),
        "",
        "no box of another tab has the keyboard"
    );
    key(&mut rt, Key::Left, SIDE);
    types(&mut rt, "aqui");
    assert_eq!(draft(&rt, &talk), "aqui");
    key(&mut rt, Key::Right, SIDE);
    key(&mut rt, Key::Right, SIDE);
    assert_eq!(rt.state.files.shelf, Some(Shelf::Source));
    // The one that closes is the active one, and the one beside it is next.
    key(&mut rt, Key::Text("w".into()), Mods::CMD);
    assert_eq!(keys(&rt).len(), 2);
    assert!(rt.state.model.board.is_some());
    key(&mut rt, Key::Text("w".into()), Mods::CMD);
    assert!(keys(&rt).is_empty() && open(&rt) == talk);
    assert_eq!(draft(&rt, &talk), "aqui", "closing ends nothing");
    let wrote = format!("{:?}", host.wrote());
    assert!(
        !wrote.contains("Stop") && !wrote.contains("Delete"),
        "{wrote}"
    );
}

#[test]
fn the_x_of_a_page_that_is_not_active_closes_it_at_the_first_press() {
    let host = TestHost::new(Scenario::Board);
    let mut rt = three(&host);
    let issues = keys(&rt)[1].to_string();
    press(&mut rt, &format!("column-close-{issues}"));
    assert_eq!(keys(&rt).len(), 2);
    assert_eq!(rt.state.files.shelf, Some(Shelf::Source));
    assert_eq!(places(&rt), ["talk", "code"]);
}

#[test]
fn a_simple_press_changes_what_is_in_the_active_tab_and_nothing_else() {
    let host = orchestrated();
    let mut rt = three(&host);
    press(&mut rt, "go-symbols");
    assert_eq!(rt.state.files.shelf, Some(Shelf::Symbols));
    assert_eq!(keys(&rt).len(), 3);
    assert_eq!(places(&rt)[..2], ["talk", "issues"]);
    press(&mut rt, "go-terminal");
    assert!(moe_ui::panel::is_visible(&rt.state, Pane::Terminal));
    assert_eq!(keys(&rt).len(), 3, "its conversation stays in its own tab");
}

#[test]
fn a_file_in_two_tabs_has_what_was_written_in_either_of_them() {
    let host = TestHost::new(Scenario::Board);
    let mut rt = three(&host);
    press(&mut rt, "file-in-Cargo.toml");
    press_with(&mut rt, "go-source", Mods::CMD);
    press(&mut rt, "file-in-Cargo.toml");
    let text = |rt: &Runtime<State>| rt.state.code.text.text.clone();
    let was = text(&rt);
    assert!(keys(&rt).len() == 4 && !was.is_empty(), "{was}");
    let write = |rt: &mut Runtime<State>, n: usize, words: &str| {
        let tab = keys(rt)[n].to_string();
        let [x, y, w, _] = rect(rt, &format!("column-{tab}"));
        press_at(rt, (x + w * 0.7, y + 128.0));
        rt.update(|s, _| s.code.text.set_caret(0));
        types(rt, words);
    };
    write(&mut rt, 3, "# um");
    let one = text(&rt);
    assert!(one != was && one.contains("# um"), "{one}");
    // The caret is in the code, which has other uses for the arrows.
    let was = rt.state.model.columns.at;
    key(&mut rt, Key::Left, SIDE);
    assert_eq!(rt.state.model.columns.at, was - 1);
    assert_eq!(rt.state.files.path.as_deref(), Some("Cargo.toml"));
    assert_eq!(text(&rt), one, "it is there in the other tab");
    write(&mut rt, 2, "# dois");
    let both = text(&rt);
    assert!(both.contains("# um") && both.contains("# dois"), "{both}");
    key(&mut rt, Key::Right, SIDE);
    assert_eq!(text(&rt), both);
    // Saved in one of them it is saved in the other, and nothing goes back.
    key(&mut rt, Key::Text("s".into()), Mods::CMD);
    run(&mut rt, 0.5);
    key(&mut rt, Key::Left, SIDE);
    run(&mut rt, 0.5);
    assert!(text(&rt) == both && rt.state.unsaved.is_empty());
}

#[test]
fn an_issue_opens_inside_its_tab_and_an_arrow_goes_back() {
    let host = TestHost::new(Scenario::Board);
    let mut rt = three(&host);
    enter(&mut rt, 1);
    let all = rt.elements();
    let is = |k: &str| {
        let n = k.strip_prefix("card-at-");
        n.is_some_and(|n| n.parse::<i64>().is_ok())
    };
    let card = all.iter().filter(|e| !e.exiting);
    let card = card.filter_map(|e| e.key.clone()).find(|k| is(k));
    press(&mut rt, &card.expect("there is an issue"));
    assert!(moe_ui::board::page(&rt.state).is_some() && !there(&rt, "board-page"));
    assert_eq!(drawn(&rt).len(), 3, "the others are still in sight");
    press(&mut rt, "nav-up");
    assert!(moe_ui::board::page(&rt.state).is_none() && there(&rt, "board-page"));
    assert_eq!(drawn(&rt).len(), 3);
}

#[test]
fn a_narrow_window_has_the_active_one_and_a_wide_one_has_them_all_again() {
    let host = TestHost::new(Scenario::Board);
    let mut rt = three(&host);
    for size in [(1440.0, 900.0), (1000.0, 700.0), (390.0, 844.0), WIDE] {
        rt.set_viewport(size, 1.0);
        run(&mut rt, 0.6);
        whole(&rt, &format!("{size:?}"));
        assert_eq!(rt.state.files.shelf, Some(Shelf::Source), "{size:?}");
        assert_eq!(keys(&rt).len(), 3);
    }
    assert_eq!(places(&rt), ["talk", "issues", "code"]);
}

/// The pages that covered the window, in a tab and in all of it, as the window changes.
#[test]
fn each_page_is_whole_in_a_tab_and_in_the_window() {
    for page in ["go-board", "go-source", "go-changes", "go-tasks"] {
        for tab in [false, true] {
            let host = TestHost::new(Scenario::Ready);
            let mut rt = project(&host, WIDE);
            let mods = if tab { Mods::CMD } else { Mods::NONE };
            press_with(&mut rt, page, mods);
            let many = if tab { 2 } else { 0 };
            assert_eq!(keys(&rt).len(), many, "{page}");
            // The least that two have room in, and less.
            let sizes = [
                (1440.0, 900.0),
                (1180.0, 720.0),
                (960.0, 640.0),
                (390.0, 844.0),
                WIDE,
            ];
            for size in sizes {
                rt.set_viewport(size, 1.0);
                run(&mut rt, 0.6);
                whole(&rt, &format!("{page} {tab} {size:?}"));
            }
            assert_eq!(drawn(&rt).len(), many, "{page}");
        }
    }
}

#[test]
fn the_next_run_has_the_same_places_in_the_same_tabs() {
    let host = orchestrated();
    let mut rt = three(&host);
    press(&mut rt, "file-in-Cargo.toml");
    press_with(&mut rt, "go-terminal", Mods::CMD);
    enter(&mut rt, 2);
    assert_eq!(rt.state.files.path.as_deref(), Some("Cargo.toml"));
    let left = rt.state.seen();
    let pages = left.pages.expect("the list is there");
    let mut same = at(&host, WIDE, |s| {
        kept::read(s, &pages);
        s.back_to = left.place.clone();
    });
    run(&mut same, 1.0);
    assert_eq!(keys(&same).len(), 4);
    assert_eq!(same.state.files.path, rt.state.files.path);
    assert_eq!(same.state.files.shelf, Some(Shelf::Source));
    assert_eq!(places(&same)[..3], ["talk", "issues", "code"]);
    key(&mut same, Key::Right, SIDE);
    assert!(moe_ui::panel::is_visible(&same.state, Pane::Terminal));
}

#[test]
fn settings_have_the_whole_window_and_the_tabs_come_back() {
    let host = TestHost::new(Scenario::Board);
    let mut rt = three(&host);
    rt.update(|s, tx| find("settings").expect("it is there").press(s, tx));
    run(&mut rt, 0.5);
    assert!(drawn(&rt).is_empty());
    press(&mut rt, "set-back");
    run(&mut rt, 0.5);
    assert_eq!(places(&rt), ["talk", "issues", "code"]);
}

#[test]
fn one_view_is_live_at_a_time_and_the_other_says_why_it_rests() {
    let host = TestHost::new(Scenario::Views);
    let mut rt = project(&host, WIDE);
    let all = rt.elements();
    let mut views: Vec<String> = all.iter().filter_map(|e| e.key.clone()).collect();
    views.retain(|k| k.starts_with("view-live-"));
    views.sort();
    views.dedup();
    assert!(views.len() > 1, "{views:?}");
    press_with(&mut rt, &views[0], Mods::CMD);
    press_with(&mut rt, &views[1], Mods::CMD);
    assert_eq!(keys(&rt).len(), 3);
    assert!(says(&rt, "Ao vivo só na aba"));
    let of = |rt: &Runtime<State>| rt.state.views.open;
    let was = of(&rt);
    enter(&mut rt, 1);
    assert_ne!(of(&rt), was);
    assert!(says(&rt, "Ao vivo só na aba"), "now the one that was live");
}

/// `cargo nextest run -p moe-ui --run-ignored only -E 'test(measure_the_tabs)' --no-capture`
#[test]
#[ignore = "a measurement, not a check"]
fn measure_the_tabs() {
    let memory = || {
        let me = std::process::id().to_string();
        let mut ps = std::process::Command::new("ps");
        let said = ps.args(["-o", "rss=", "-p", &me]).output();
        let said = said.expect("the system says it").stdout;
        let said = String::from_utf8_lossy(&said).trim().parse::<u64>();
        said.expect("a number") / 1024
    };
    for many in [1, 3, 6] {
        let host = orchestrated();
        let mut rt = project(&host, (1920.0, 1080.0));
        for page in [
            "go-board",
            "go-source",
            "go-changes",
            "go-symbols",
            "go-tasks",
        ]
        .iter()
        .take(many - 1)
        {
            press_with(&mut rt, page, Mods::CMD);
        }
        run(&mut rt, 1.0);
        let mut frames = Vec::new();
        for n in 0..240 {
            // Something changes in each frame, or nothing would be drawn.
            rt.update(|s, _| s.sidebar_hidden = n % 2 == 0);
            let since = std::time::Instant::now();
            rt.frame(1.0 / 60.0);
            frames.push(since.elapsed().as_secs_f64() * 1000.0);
        }
        frames.sort_by(f64::total_cmp);
        let at = |part: usize| frames[frames.len() * part / 100];
        println!(
            "{many} open, {} in sight: {:.2} ms in the middle, {:.2} at 95%, {:.2} at 99%, {} MB in all",
            drawn(&rt).len().max(1),
            at(50),
            at(95),
            at(99),
            memory()
        );
    }
}
