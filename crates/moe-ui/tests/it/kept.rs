//! Coming back to a page as it was left (MOE-1274), and the code in the search (MOE-1277).

use moe_core::say::TranscriptView;
use moe_proto::{Event as HostEvent, ViewInfo};
use moe_ui::actions::find;
use moe_ui::app::{State, app};
use moe_ui::board::Only;
use moe_ui::files::Shelf;
use moe_ui::fixture::{Scenario, TestHost, window};
use moe_ui::kept;
use moe_ui::model::{Event, step};
use rune::{Env, Key, KeyEvent, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const A: &str = "/exemplo/proj-a";
const B: &str = "/exemplo/proj-b";

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn opened(set: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut state = window(vec![TestHost::new(Scenario::Board).named("Exemplo")]);
    set(&mut state);
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(true, 1.0));
    run(&mut rt, 0.5);
    rt
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    run(rt, 0.5);
}

fn there(rt: &Runtime<State>, key: &str) -> bool {
    let all = rt.elements();
    all.iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn key_of(rt: &Runtime<State>, starts: &str) -> String {
    let all = rt.elements();
    let mut keys = all.iter().filter_map(|e| e.key.clone());
    keys.find(|k| k.starts_with(starts))
        .unwrap_or_else(|| panic!("no {starts}"))
}

#[test]
fn each_project_comes_back_to_the_page_it_was_left_on_and_so_does_the_next_run() {
    let mut rt = opened(|_| ());
    click(&mut rt, &format!("rail-{A}"));
    click(&mut rt, "go-inbox");
    click(&mut rt, &format!("rail-{B}"));
    let part = key_of(&rt, "part-docs");
    click(&mut rt, &part);
    click(&mut rt, "go-decisions");
    assert_eq!(rt.state.files.shelf, Some(Shelf::Decisions));
    click(&mut rt, &format!("rail-{A}"));
    assert!(rt.state.inbox && rt.state.files.shelf.is_none());
    click(&mut rt, &format!("rail-{B}"));
    assert_eq!(rt.state.files.shelf, Some(Shelf::Decisions));
    rt.update(|s, _| (s.board.columns, s.board.only) = (true, Only::Urgent));
    run(&mut rt, 0.1);
    rt.update(|s, _| s.model.view = TranscriptView::Scripts);
    let left = rt.state.seen().pages.expect("the list is there");

    let mut rt = opened(|s| kept::read(s, &left));
    assert!(rt.state.board.columns && rt.state.board.only == Only::Urgent);
    assert_eq!(rt.state.model.view, TranscriptView::Scripts);
    click(&mut rt, &format!("rail-{B}"));
    assert_eq!(rt.state.files.shelf, Some(Shelf::Decisions));
    assert!(
        key_of(&rt, "go-logbook").contains("logbook"),
        "the part is still open"
    );
    // MOE-1589: the pages of plans and specifications are gone, and what was left on one is on the issues, where they are now.
    for gone in ["plans", "specs"] {
        let kept = format!(r#"{{"pages":{{"x":{{"on":"shelf","shelf":"{gone}"}}}}}}"#);
        let rt = opened(|s| kept::read(s, &kept));
        assert_eq!(rt.state.pages.get("x"), Some(&kept::Page::Board), "{gone}");
    }
    // What another version wrote, or nobody, is as the first time.
    for broken in ["", "{", "[]", r#"{"pages":{"x":{"on":"moon"}},"only":99}"#] {
        let rt = opened(|s| kept::read(s, broken));
        assert!(rt.state.pages.is_empty() && !rt.state.board.columns);
    }
}

#[test]
fn what_is_paused_is_open_until_it_is_folded_and_then_stays_so() {
    let columns = |kept: &str| {
        let mut rt = opened(|s| {
            kept::read(s, kept);
            s.board.columns = true;
        });
        click(&mut rt, &format!("board-in-{A}"));
        assert!(there(&rt, "paused-lane"));
        rt
    };
    // What an earlier Moe wrote for everybody is not a choice.
    let mut rt = columns(r#"{"paused":false,"turned":[]}"#);
    assert!(there(&rt, "card-at-15"));
    rt.update(|s, tx| find("board-paused").expect("it is there").press(s, tx));
    run(&mut rt, 0.5);
    assert!(!there(&rt, "card-at-15"));
    let left = rt.state.seen().pages.expect("the list is there");
    assert!(!there(&columns(&left), "card-at-15"));
}

#[test]
fn a_function_is_found_by_its_name_and_opens_at_its_line() {
    let mut rt = opened(|_| ());
    click(&mut rt, &format!("rail-{A}"));
    click(&mut rt, "search");
    rt.key(KeyEvent::from(Key::Text("soma".into())));
    run(&mut rt, 1.5);
    let at = key_of(&rt, "commands-option-symbol:");
    assert_eq!(at, "commands-option-symbol:src/loja.rs:12");
    click(&mut rt, &at);
    assert_eq!(rt.state.files.shelf, Some(Shelf::Source));
    assert_eq!(rt.state.files.path.as_deref(), Some("src/loja.rs"));
    // The caret went there, or to the end of a file that is shorter by now.
    assert!(rt.state.files.line.is_none() && rt.state.code.text.focus > 0);
}

#[test]
fn a_run_that_fell_is_said_once_the_list_is_there_and_until_it_is_closed() {
    let mut rt = opened(|s| s.fell = Some("01:02".into()));
    run(&mut rt, 30.0);
    let all = rt.elements();
    let said = |words: &str| {
        all.iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
    };
    assert!(said("fechou sozinho às 01:02"));
    let close = key_of(&rt, "dismiss-");
    click(&mut rt, &close);
    assert!(rt.state.model.notices.is_empty() && rt.state.fell.is_none());
}

/// Cards MOE-1351 and MOE-1352: a tab and a result are a press away in the list of their project, over the board and the documents, and the
/// places come back.
#[test]
fn a_tab_and_a_result_open_from_the_list_of_their_project() {
    let mut rt = opened(|_| ());
    click(&mut rt, &format!("rail-{A}"));
    click(&mut rt, "view-live-1");
    assert!(there(&rt, "view-screen") && there(&rt, "view-address"));
    click(&mut rt, "view-list");
    assert!(there(&rt, "views-list") && there(&rt, "view-1") && !there(&rt, "view-saved-1"));
    // The part of the code makes room for the ones under it.
    rt.update(|s, tx| {
        for part in ["part-code", "part-results"] {
            step(&mut s.model, tx.clock(), Event::Fold(part.into()));
        }
    });
    run(&mut rt, 0.5);
    click(&mut rt, "view-saved-1");
    assert!(there(&rt, "view-saved-page") && there(&rt, "picture-open-view-step"));
    click(&mut rt, "go-inbox");
    assert!(rt.state.inbox && !there(&rt, "view-saved-page"));
    click(&mut rt, "view-saved-2");
    assert!(!rt.state.inbox && there(&rt, "view-saved-page"));
    click(&mut rt, "view-list");
    assert!(there(&rt, "results-list") && !there(&rt, "view-saved-page"));
    click(&mut rt, "view-saved-2");
    click(&mut rt, "view-talk");
    assert_eq!(rt.state.model.open.as_deref(), Some("s0"));
    assert!(!rt.state.views.page, "the conversation it was saved in");
}

/// Card MOE-1373: the page a program of another project serves opens over the Hub in its own project, without the members of the Hub, and closing
/// it or going back is the Hub again.
#[test]
fn a_page_opened_over_the_hub_is_of_its_project_and_goes_back_to_the_hub() {
    let host = TestHost::new(Scenario::Hub);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1400.0, 800.0), Env::new(true, 1.0));
    run(&mut rt, 0.5);
    click(&mut rt, &format!("rail-{A}"));
    for ends in ["view-close", "back"] {
        click(&mut rt, "rail-hub");
        assert!(there(&rt, "members"), "{ends}: the Hub has its members");
        let page = |no, title: &str| ViewInfo {
            view: no,
            url: "http://localhost:5181/".into(),
            title: title.into(),
            project: Some(B.into()),
            served: true,
            ..ViewInfo::default()
        };
        let views = vec![page(if ends == "back" { 7 } else { 6 }, "loja")];
        host.emit(HostEvent::ViewsChanged { views: Vec::new() });
        run(&mut rt, 0.2);
        host.emit(HostEvent::ViewsChanged { views });
        run(&mut rt, 0.5);
        let open = key_of(&rt, "open-view-");
        click(&mut rt, &open);
        assert!(rt.state.views.page && !there(&rt, "members"), "{ends}");
        assert_eq!(rt.state.model.focused(), Some(B), "{ends}: in its project");
        click(&mut rt, ends);
        assert!(
            !rt.state.views.page && there(&rt, "members"),
            "{ends}: back"
        );
        assert_eq!(rt.state.model.focused(), Some(A), "{ends}");
    }
}

/// Card MOE-1312: a design of the project opens from the page of a new tab as a view, which is in the list of the project and has the way to
/// save it.
#[test]
fn a_design_opens_as_a_view_from_the_new_tab() {
    let host = TestHost::new(Scenario::Beside).at_rest();
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(true, 1.0));
    run(&mut rt, 0.5);
    click(&mut rt, &format!("rail-{A}"));
    click(&mut rt, "view-new-in");
    run(&mut rt, 0.5);
    click(&mut rt, "design-open-design/loja.figcraft");
    assert_eq!(rt.state.views.open, Some(7));
    host.emit(moe_proto::Event::ViewsChanged {
        views: vec![moe_proto::ViewInfo {
            view: 7,
            title: "loja".into(),
            kind: moe_proto::ViewKind::App,
            project: Some(A.into()),
            design: Some("design/loja.figcraft".into()),
            ..moe_proto::ViewInfo::default()
        }],
    });
    run(&mut rt, 0.5);
    assert!(there(&rt, "view-screen") && there(&rt, "view-live-7"));
    assert!(!there(&rt, "view-address"), "it has no address to show");
    click(&mut rt, "design-save-design/loja.figcraft");
    let save = moe_proto::Command::SaveDesignFile {
        project: A.into(),
        path: "design/loja.figcraft".into(),
        copy: false,
    };
    assert!(host.wrote().contains(&save), "{:?}", host.wrote());
    click(&mut rt, &format!("rail-{B}"));
    assert!(!there(&rt, "view-live-7"), "it is of its project");
}

/// Card MOE-1402: a result opens at the step that failed, with why, and the arrows walk the steps from there.
#[test]
fn a_result_opens_where_it_broke_and_is_walked_with_the_arrows() {
    let mut rt = opened(|_| ());
    click(&mut rt, &format!("rail-{A}"));
    rt.update(|s, tx| {
        for part in ["part-code", "part-results"] {
            step(&mut s.model, tx.clock(), Event::Fold(part.into()));
        }
    });
    run(&mut rt, 0.5);
    click(&mut rt, "view-saved-1");
    run(&mut rt, 1.0);
    let says = |rt: &Runtime<State>, words: &str| {
        let all = rt.elements();
        all.iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
    };
    assert!(
        says(&rt, "Falhou no passo 29 de 29")
            && says(&rt, "R$ 100,00")
            && says(&rt, "loja.spec.ts:41")
    );
    let seen = |rt: &Runtime<State>, key: &str| {
        let all = rt.elements();
        let e = all.iter().find(|e| e.key.as_deref() == Some(key));
        e.is_some_and(|e| e.visible[3] > 0.0)
    };
    assert!(seen(&rt, "step-29"), "the list is at the step");
    // In a small window the list is under the picture, and the page does not go there by itself.
    rt.set_viewport((390.0, 844.0), 1.0);
    run(&mut rt, 0.5);
    rt.update(|s, tx| moe_ui::views::show(s, tx.clock(), moe_ui::tree::ViewId::Saved(1)));
    run(&mut rt, 1.0);
    assert!(says(&rt, "Falhou no passo 29 de 29") && !seen(&rt, "step-29"));
    rt.set_viewport((1400.0, 800.0), 1.0);
    run(&mut rt, 0.5);
    rt.update(|_, tx| tx.focus("step-29", true));
    run(&mut rt, 0.2);
    let to = |rt: &mut Runtime<State>, key| {
        rt.key(KeyEvent::from(key));
        run(rt, 0.5);
        rt.state.views.step
    };
    assert_eq!(to(&mut rt, Key::Down), Some(28), "it is the last");
    assert_eq!(to(&mut rt, Key::Up), Some(27));
    assert!(!says(&rt, "Por que falhou"));
    assert_eq!(to(&mut rt, Key::Home), Some(0));
    assert_eq!(to(&mut rt, Key::Down), Some(1), "the keyboard went with it");
    assert!(seen(&rt, "step-2") && says(&rt, "Passo 2 de 29"));
    click(&mut rt, "step-before");
    assert_eq!(rt.state.views.step, Some(0));
    click(&mut rt, "step-3");
    assert_eq!(rt.state.views.step, Some(2));
    // One that passed says so, and shows how it ended.
    click(&mut rt, "view-saved-2");
    run(&mut rt, 1.0);
    assert!(
        says(&rt, "Passou") && says(&rt, "2 passos · 1 conferência") && says(&rt, "Passo 2 de 2")
    );
    assert!(!says(&rt, "Por que falhou") && says(&rt, "o Moe não executou"));
}

/// Card MOE-1354: a result goes only after a question, and leaves every list; no is no.
#[test]
fn a_result_is_deleted_after_a_question() {
    let mut rt = opened(|_| ());
    click(&mut rt, &format!("rail-{A}"));
    let ids = |rt: &Runtime<State>| {
        let all = rt.state.model.saved_views().iter();
        all.map(|v| v.id).collect::<Vec<_>>()
    };
    let had = ids(&rt);
    let show = |rt: &mut Runtime<State>| {
        let id = moe_ui::tree::ViewId::Saved(had[0]);
        rt.update(|s, tx| moe_ui::views::show(s, tx.clock(), id));
        run(rt, 0.5);
        click(rt, "view-remove");
    };
    show(&mut rt);
    assert!(there(&rt, "doubt-yes"));
    click(&mut rt, "doubt-no");
    assert!(ids(&rt) == had && there(&rt, "view-saved-page"));
    show(&mut rt);
    click(&mut rt, "doubt-yes");
    assert_eq!(ids(&rt), had[1..]);
    assert!(!there(&rt, "view-saved-page") && there(&rt, "results-list"));
    assert!(!there(&rt, &format!("view-saved-{}", had[0])));
}

/// A new tab asks for its address, says what it does not open, and is looked at when it is there.
#[test]
fn a_new_tab_opens_at_the_address_that_is_typed() {
    let mut rt = opened(|_| ());
    click(&mut rt, &format!("rail-{A}"));
    click(&mut rt, "view-new-in");
    assert!(there(&rt, "view-new-page"));
    let goes = |rt: &mut Runtime<State>, to: &str| {
        rt.update(|s, tx| {
            s.views.address.replace_text(to);
            moe_ui::views::go_new(s, tx.clock());
        });
        run(rt, 0.5);
    };
    goes(&mut rt, "https://example.com");
    assert!(rt.state.views.refused && there(&rt, "view-new-page"));
    goes(&mut rt, "localhost:9000");
    assert!(there(&rt, "view-screen") && !there(&rt, "view-new-page"));
    assert_eq!(rt.state.views.open, Some(4));
}
