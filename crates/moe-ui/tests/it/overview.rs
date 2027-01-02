//! What goes on in a project (MOE-1584): the line that is always in sight and the page it opens, by the keys and the presses of a person. When
//! the page opens and stays closed is in docs/state-machines/columns.md.

use moe_kit::check::broken;
use moe_proto::client::Link;
use moe_proto::{Command, Event, Lane};
use moe_ui::actions::find;
use moe_ui::app::{State, app};
use moe_ui::files::Shelf;
use moe_ui::fixture::overview::{Goes, host, host_of_two};
use moe_ui::fixture::{Scenario, TestHost, window};
use moe_ui::kept;
use moe_ui::parts::part;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::columns::{at, get, key, keys, open, press, press_with, rect, run, says};

const A: &str = "/exemplo/proj-a";
const B: &str = "/exemplo/proj-b";
/// The page is beside and the conversation has a narrow bar.
const DESK: (f32, f32) = (1920.0, 1080.0);
/// Three tabs fit.
const WIDE: (f32, f32) = (2560.0, 1440.0);
/// Two do.
const LAPTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn there(rt: &Runtime<State>, key: &str) -> bool {
    get(rt, key).is_some()
}

fn whole(rt: &Runtime<State>, at: &str) {
    let found = broken(rt, part);
    assert!(found.is_empty(), "{at}: {found:#?}");
}

/// The conversation `s0`, with the list of its project.
fn talk(rt: &mut Runtime<State>) {
    press(rt, &format!("rail-{A}"));
    run(rt, 0.5);
    if open(rt) != "s0" {
        press(rt, "session-s0");
        run(rt, 0.5);
    }
}

/// The same where it was never open.
fn first(host: &TestHost, size: (f32, f32)) -> Runtime<State> {
    let state = window(vec![host.named("a")]);
    let mut rt = app(state).headless_runtime(size, Env::new(true, 1.0));
    run(&mut rt, 0.5);
    talk(&mut rt);
    rt
}

/// The same where it was open once.
fn been(host: &TestHost, size: (f32, f32)) -> Runtime<State> {
    let mut rt = at(host, size, |_| ());
    talk(&mut rt);
    rt
}

fn diaries(host: &TestHost) -> usize {
    let asks = |c: &&Command| matches!(c, Command::GetDiary { .. });
    host.sent().iter().filter(asks).count()
}

/// How many tabs are an overview, by what is drawn.
fn pages(rt: &Runtime<State>) -> usize {
    let all = rt.elements();
    let is = |e: &&rune::ElementInfo| !e.exiting && e.key.as_deref() == Some("overview-needs");
    all.iter().filter(is).count()
}

fn moves(host: &TestHost, id: i64, lane: Lane) {
    let mut all = moe_ui::fixture::board::all(false).into_iter();
    let mut card = all.find(|c| c.id == id).expect("it is there");
    card.lane = lane;
    host.emit(Event::CardChanged { card });
}

#[test]
fn a_press_on_the_line_opens_it_beside_and_another_one_goes_to_it() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    assert!(says(&rt, "2 trabalhando") && says(&rt, "3 esperam por você"));
    assert!(there(&rt, "overview-line") && there(&rt, "overview-line-list"));
    assert_eq!(diaries(&host), 0, "the line asks for nothing");
    let asked = host.sent().len();
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt).len(), pages(&rt)), (2, 1));
    assert_eq!(rt.state.files.shelf, Some(Shelf::Overview));
    whole(&rt, "the page beside");
    let sent = host.sent();
    // Any tab of a project asks for its list of Views, whatever is in it.
    let views = |c: &&Command| matches!(c, Command::ListSavedViews { .. });
    let new: Vec<_> = sent[asked..].iter().filter(|c| !views(c)).collect();
    assert_eq!(new.len(), 1, "only the diary: {new:?}");
    assert_eq!(diaries(&host), 1);

    // To the conversation, and again: it goes to the one that is there.
    press(&mut rt, "overview-agent-s0");
    run(&mut rt, 0.5);
    assert_eq!((open(&rt), rt.state.files.shelf), ("s0", None));
    press(&mut rt, "overview-line-list");
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt).len(), pages(&rt)), (2, 1));
    assert_eq!(rt.state.files.shelf, Some(Shelf::Overview));
    assert_eq!(diaries(&host), 1, "it was not opened again");
}

#[test]
fn a_line_of_the_page_opens_in_the_other_tab_and_the_page_stays() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    press(&mut rt, "overview-agent-s1");
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt).len(), open(&rt), pages(&rt)), (2, "s1", 1));
    press(&mut rt, "overview-plan-79");
    run(&mut rt, 0.5);
    assert_eq!(moe_ui::board::page(&rt.state), Some(79));
    assert_eq!((keys(&rt).len(), pages(&rt)), (2, 1));
    // Another conversation of the project in the active tab does not touch it.
    press(&mut rt, "session-s0");
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt).len(), pages(&rt)), (2, 1));
}

#[test]
fn it_starts_open_once_where_three_tabs_fit_and_closed_it_stays_closed() {
    let host = host(Goes::Busy);
    let mut rt = first(&host, WIDE);
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt).len(), pages(&rt), diaries(&host)), (2, 1, 1));
    assert_eq!(
        (open(&rt), rt.state.files.shelf),
        ("s0", None),
        "the conversation is still the active one"
    );
    whole(&rt, "it opened by itself");
    let other = keys(&rt)
        .iter()
        .find(|k| k.starts_with("page-"))
        .expect("it has a tab")
        .to_string();
    press(&mut rt, &format!("column-close-{other}"));
    run(&mut rt, 0.5);
    press(&mut rt, "session-s2");
    run(&mut rt, 1.0);
    assert_eq!((keys(&rt).len(), pages(&rt)), (0, 0), "it stays closed");

    // And the next time Moe opens.
    let left = rt.state.seen().pages.expect("the list is there");
    let mut state = window(vec![host.named("a")]);
    kept::read(&mut state, &left);
    let mut rt = app(state).headless_runtime(WIDE, Env::new(true, 1.0));
    run(&mut rt, 0.5);
    talk(&mut rt);
    run(&mut rt, 1.0);
    assert_eq!((keys(&rt).len(), pages(&rt)), (0, 0));
    assert!(there(&rt, "overview-line"), "the line is how it comes back");
}

#[test]
fn with_room_for_two_nothing_opens_by_itself() {
    let host = host(Goes::Busy);
    let mut rt = first(&host, LAPTOP);
    run(&mut rt, 1.0);
    assert_eq!((keys(&rt).len(), diaries(&host)), (0, 0));
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt).len(), pages(&rt)), (2, 1));
    whole(&rt, "two tabs on a laptop");
}

#[test]
fn a_plan_is_put_off_from_its_line_and_reviewed_on_its_page() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    assert!(says(&rt, "Plano: Vitrine nova, com o estoque à vista"));
    assert!(says(&rt, "3 passos"));
    press(&mut rt, "overview-later-81");
    run(&mut rt, 0.5);
    let said = host.wrote().into_iter().find_map(|c| match c {
        Command::AnswerDraft { card, go, read, .. } => Some((card, go, read)),
        _ => None,
    });
    let (card, go, read) = said.expect("it was answered");
    assert_eq!((card, go), (81, Some(false)));
    assert!(
        read.contains("O que eu entendi"),
        "to the whole text: {read}"
    );
    assert_eq!(moe_ui::board::page(&rt.state), None, "nothing opened");

    press(&mut rt, "overview-answer-14");
    run(&mut rt, 0.5);
    assert_eq!(moe_ui::board::page(&rt.state), Some(14));
    assert_eq!(pages(&rt), 1);
}

#[test]
fn an_answer_that_is_refused_is_said_and_one_from_another_device_takes_the_plan_away() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    host.set(Scenario::Refuses);
    press(&mut rt, "overview-later-81");
    run(&mut rt, 0.5);
    assert_eq!(rt.state.model.notices.len(), 1, "it is said");
    assert!(there(&rt, "overview-later-81"), "and the plan still waits");

    let mut all = moe_ui::fixture::board::drafts().into_iter();
    let mut card = all.find(|c| c.id == 81).expect("it is there");
    card.answer = Some(moe_core::artifact::PlanAnswer {
        go: false,
        at: 1_767_200_000,
        said: None,
        picks: vec![],
    });
    host.emit(Event::CardChanged { card });
    run(&mut rt, 0.5);
    assert!(!there(&rt, "overview-issue-81"));
    assert!(says(&rt, "2 esperam por você"));
}

#[test]
fn the_deliveries_are_asked_for_again_only_when_an_issue_ends() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    press(&mut rt, "overview-line");
    run(&mut rt, 1.0);
    moves(&host, 16, Lane::Validating);
    run(&mut rt, 1.0);
    assert_eq!(diaries(&host), 1);
    moves(&host, 16, Lane::Done);
    run(&mut rt, 1.0);
    assert_eq!(diaries(&host), 2);
    // Also while it is beside, and not the active one.
    press(&mut rt, "overview-agent-s0");
    run(&mut rt, 0.5);
    moves(&host, 13, Lane::Done);
    run(&mut rt, 1.0);
    assert_eq!(diaries(&host), 3);
    run(&mut rt, 5.0);
    assert_eq!(diaries(&host), 3, "and by no clock");
}

#[test]
fn who_listens_hears_it_when_somebody_starts_to_wait() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, LAPTOP);
    run(&mut rt, 1.0);
    let heard = |rt: &mut Runtime<State>| {
        let all = rt.take_announcements().into_iter().map(|a| a.0);
        all.filter(|a| a.contains("por você")).collect::<Vec<_>>()
    };
    assert!(heard(&mut rt).is_empty(), "what was there is no news");
    moves(&host, 41, Lane::NeedsYou);
    run(&mut rt, 1.0);
    assert_eq!(heard(&mut rt), ["4 esperam por você"]);
    moves(&host, 41, Lane::Inbox);
    run(&mut rt, 1.0);
    assert!(
        heard(&mut rt).is_empty(),
        "one that is answered is not said"
    );
}

#[test]
fn the_keyboard_alone_opens_it_goes_through_it_and_comes_back() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    key(&mut rt, Key::Command('g'), Mods::CMD);
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt).len(), pages(&rt)), (2, 1));
    let on = rt.elements().into_iter().find(|e| e.focused);
    let on = on.and_then(|e| e.key).unwrap_or_default();
    assert_eq!(on, "overview-answer-s2", "the keyboard is on the page");
    let mut met = vec![on];
    for _ in 0..80 {
        rt.key(KeyEvent::from(Key::Tab));
        run(&mut rt, 0.05);
        let all = rt.elements();
        let on = all.iter().find(|e| e.focused && !e.exiting);
        let on = on.and_then(|e| e.key.clone()).unwrap_or_default();
        if on == "overview-agent-s1" {
            met.push(on);
            break;
        }
        met.push(on);
    }
    let wants = [
        "overview-answer-s2",
        "overview-answer-14",
        "overview-later-81",
        "overview-review-81",
        "overview-agent-s1",
    ];
    for want in wants {
        assert!(met.iter().any(|m| m == want), "{want}: {met:?}");
    }
    key(&mut rt, Key::Enter, Mods::NONE);
    run(&mut rt, 0.5);
    assert_eq!((open(&rt), pages(&rt)), ("s1", 1));
}

#[test]
fn on_a_phone_the_line_is_a_pill_and_the_page_has_a_way_back() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    rt.set_viewport(PHONE, 1.0);
    run(&mut rt, 0.5);
    let pill = rect(&rt, "overview-line-phone");
    assert!(pill[3] >= 44.0, "a finger presses it: {pill:?}");
    let waits = rt.elements().into_iter().find(|e| {
        !e.exiting && e.text.as_deref() == Some("3 esperam por você") && e.visible[3] > 1.0
    });
    let waits = waits.expect("it says so");
    assert!(
        (waits.visible[2] - waits.rect[2]).abs() < 0.5,
        "it is whole: {waits:?}"
    );
    whole(&rt, "the pill");
    host.link(Link::Absent);
    run(&mut rt, 1.0);
    let pill = rect(&rt, "overview-line-phone");
    assert!(pill[0] >= 0.0 && pill[0] + pill[2] <= PHONE.0, "{pill:?}");
    assert!(says(&rt, "3 esperam por você"));
    assert!(says(&rt, "visto há menos de 1 min"));
    whole(&rt, "the pill with no connection");
    host.link(Link::Connected { head_seq: 1 });
    run(&mut rt, 3.0);
    press(&mut rt, "overview-line-phone");
    run(&mut rt, 0.5);
    assert!(pages(&rt) == 1 && keys(&rt).is_empty());
    whole(&rt, "the page on a phone");
    let back = find("nav-back").expect("it is there");
    rt.update(|s, tx| back.press(s, tx));
    run(&mut rt, 0.5);
    assert_eq!((pages(&rt), open(&rt)), (0, "s0"));
}

#[test]
fn nothing_going_on_is_said_once_and_the_list_keeps_its_room() {
    let host = host(Goes::Quiet);
    let mut rt = been(&host, LAPTOP);
    assert!(there(&rt, "overview-line") && says(&rt, "Ninguém trabalhando"));
    assert!(!there(&rt, "overview-line-list"));
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    whole(&rt, "nobody works");
    assert!(there(&rt, "overview-ask") && !there(&rt, "overview-agents"));
    // At midnight what was delivered is of yesterday.
    assert!(there(&rt, "overview-today") || there(&rt, "overview-last"));
    rt.set_viewport(PHONE, 1.0);
    run(&mut rt, 0.5);
    assert!(!there(&rt, "overview-line-phone"), "it takes no room");
}

#[test]
fn an_empty_project_has_no_empty_parts() {
    let host = host(Goes::Empty);
    let mut rt = been(&host, LAPTOP);
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    for part in ["needs", "agents", "plans", "today", "last"] {
        assert!(!there(&rt, &format!("overview-{part}")), "{part}");
    }
    assert!(there(&rt, "overview-none"));
    whole(&rt, "an empty project");
}

#[test]
fn an_agent_with_no_news_is_said_as_a_fact_and_is_first() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    assert!(says(&rt, "sem novidade há 11 min") && says(&rt, "há 4 min"));
    let of = |id: &str| rect(&rt, &format!("overview-agent-{id}"))[1];
    assert!(of("s1") < of("s0"));
    assert!(says(&rt, "Estou medindo a lista na janela menor"));
    assert!(says(&rt, "1 de 4"));
}

#[test]
fn more_agents_than_fit_are_shown_when_asked_for() {
    let host = host(Goes::Many);
    let mut rt = been(&host, WIDE);
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    let many = |rt: &Runtime<State>| {
        let all = rt.elements();
        let is = |k: &str| k.starts_with("overview-agent-");
        let all = all.iter().filter(|e| !e.exiting);
        all.filter(|e| e.key.as_deref().is_some_and(is)).count()
    };
    assert_eq!(many(&rt), 8);
    press(&mut rt, "overview-more");
    run(&mut rt, 0.5);
    assert_eq!(many(&rt), 14);
}

#[test]
fn with_no_connection_all_of_it_has_its_age_and_nothing_says_now() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    let asked = diaries(&host);
    host.link(Link::Absent);
    run(&mut rt, 1.0);
    assert!(says(&rt, "como estava há menos de 1 min"));
    assert!(says(&rt, "Quem trabalhava"));
    let all = rt.elements();
    let now = all.iter().filter(|e| !e.exiting).filter(|e| {
        e.text
            .as_deref()
            .is_some_and(|t| t == "Agora" || t == "agora")
    });
    assert_eq!(now.count(), 0);
    press(&mut rt, "overview-later-81");
    run(&mut rt, 0.5);
    let answered = |c: &Command| matches!(c, Command::AnswerDraft { .. });
    assert!(!host.wrote().iter().any(answered), "it is turned off");
    assert_eq!(diaries(&host), asked);
}

#[test]
fn turned_off_there_is_no_line_and_no_page() {
    let host = host(Goes::Busy);
    let mut rt = at(&host, WIDE, |s| {
        s.overview.off = true;
        s.overview.opened.clear();
    });
    talk(&mut rt);
    run(&mut rt, 1.0);
    for key in ["overview-line", "overview-line-list", "go-overview"] {
        assert!(!there(&rt, key), "{key}");
    }
    assert!(keys(&rt).is_empty());
    let left = rt.state.seen().pages.expect("the list is there");
    let mut state = window(vec![host.named("a")]);
    kept::read(&mut state, &left);
    assert!(state.overview.off, "and it is so the next time");
    // The list says how many work, as before.
    assert!(says(&rt, "2 trabalhando"));
}

#[test]
fn a_new_tab_has_it_first() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    key(&mut rt, Key::Command('t'), Mods::CMD);
    let first = rect(&rt, "tab-page-overview");
    let next = rect(&rt, "tab-page-board");
    assert!((first[1], first[0]) < (next[1], next[0]));
    press(&mut rt, "tab-page-overview");
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt).len(), pages(&rt)), (2, 1));
    // From the list, in a tab of its own only when it is asked for.
    key(&mut rt, Key::Command('t'), Mods::CMD);
    press(&mut rt, "tab-page-overview");
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt).len(), pages(&rt)), (2, 1), "it is there already");
    press_with(&mut rt, "go-board", Mods::CMD);
    assert_eq!(keys(&rt).len(), 3);
}

#[test]
fn two_projects_side_by_side_have_each_its_own_deliveries() {
    let host = host_of_two();
    let mut rt = been(&host, WIDE);
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    // The other project comes in the tab of the conversation, and the page of this one stays beside.
    press(&mut rt, "overview-agent-s0");
    run(&mut rt, 0.5);
    press_with(&mut rt, &format!("rail-{B}"), Mods::CMD);
    run(&mut rt, 0.5);
    press_with(&mut rt, "go-overview", Mods::CMD);
    run(&mut rt, 1.0);
    let all = rt.elements();
    let said = |words: &str| {
        let is = |e: &&rune::ElementInfo| !e.exiting && e.text.as_deref() == Some(words);
        all.iter().filter(is).count()
    };
    assert_eq!(said("Entregue hoje"), 2, "both pages are there");
    assert_eq!(said("Traduzir os avisos"), 1, "in the page of its project");
    let asked = host.sent().into_iter().filter_map(|c| match c {
        Command::GetDiary { project } => Some(project),
        _ => None,
    });
    assert_eq!(asked.collect::<Vec<_>>(), [A, B], "once each");
    drop(all);
    run(&mut rt, 3.0);
    assert_eq!(diaries(&host), 2, "and by no clock");
    whole(&rt, "two overviews");
}

#[test]
fn beside_the_page_the_title_and_the_line_are_whole_and_the_line_has_its_age() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    let whole_title = rect(&rt, "title")[2];
    rt.set_viewport(DESK, 1.0);
    run(&mut rt, 0.5);
    press(&mut rt, "overview-line");
    run(&mut rt, 0.5);
    press(&mut rt, "overview-agent-s0");
    run(&mut rt, 0.5);
    assert_eq!((open(&rt), pages(&rt)), ("s0", 1));
    let title = rect(&rt, "title");
    assert!(title[2] >= whole_title - 1.0, "{title:?} of {whole_title}");
    let on_line = |rt: &Runtime<State>, words: &str| {
        let line = rect(rt, "overview-line");
        let all = rt.elements();
        let is = |e: &&rune::ElementInfo| {
            let inside = e.rect[0] >= line[0] && e.rect[0] + e.rect[2] <= line[0] + line[2] + 0.5;
            let inside = inside && e.rect[1] >= line[1] && e.rect[1] < line[1] + line[3];
            !e.exiting && inside && e.text.as_deref() == Some(words)
        };
        assert!(all.iter().any(|e| is(&e)), "{words}: {line:?}");
    };
    // The bar has room for what waits for the person, and the rest is read out.
    on_line(&rt, "3 esperam");
    let read = |rt: &Runtime<State>| {
        let all = rt.elements();
        let line = all.iter().find(|e| e.key.as_deref() == Some("overview-line"));
        line.and_then(|e| e.label.clone()).unwrap_or_default()
    };
    for words in ["2 trabalhando", "3 esperam por você"] {
        assert!(read(&rt).contains(words), "{}", read(&rt));
    }
    whole(&rt, "a narrow bar");
    host.link(Link::Absent);
    run(&mut rt, 1.0);
    for words in ["3 esperam", "visto há menos de 1 min"] {
        on_line(&rt, words);
    }
    whole(&rt, "a narrow bar with no connection");
}

#[test]
fn the_page_of_the_projects_on_a_phone_says_how_old_it_is() {
    let host = host(Goes::Busy);
    let mut rt = been(&host, WIDE);
    rt.set_viewport(PHONE, 1.0);
    run(&mut rt, 0.5);
    press(&mut rt, "nav-up");
    press(&mut rt, "nav-projects");
    run(&mut rt, 0.5);
    if !there(&rt, "projects-overview") {
        press(&mut rt, &format!("projects-one-{A}"));
        run(&mut rt, 0.5);
    }
    assert!(says(&rt, "3 esperam por você · 2 trabalhando"));
    host.link(Link::Absent);
    run(&mut rt, 1.0);
    assert!(says(
        &rt,
        "3 esperam por você · como estava há menos de 1 min"
    ));
    whole(&rt, "the page of the project with no connection");
}
