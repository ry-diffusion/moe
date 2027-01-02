//! The page of an issue in parts (MOE-1592): it is off until it is asked for, what is chosen stays chosen, and what the person does from
//! it, with the pointer and with the keys alone.

use moe_proto::Command;
use moe_proto::client::Link;
use moe_ui::actions::find;
use moe_ui::app::{State, Surface, app};
use moe_ui::fixture::{Scenario, TestHost, issue_page, issue_page_beside, state, window};
use moe_ui::kept;
use moe_ui::pr::Part;
use rune::{Env, Key, KeyEvent, Runtime};

const CARD: i64 = 12;
const PHONE: (f32, f32) = (390.0, 844.0);
const TALL: (f32, f32) = (1200.0, 3000.0);

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs * 60.0) as usize {
        rt.frame(1.0 / 60.0);
    }
}

/// A scene of the drawer, which is how each state of an issue is had.
fn scene(name: &str, size: (f32, f32)) -> Runtime<State> {
    let scenes = app(state(Scenario::Ready)).spec.scenes;
    let mut s = state(Scenario::Ready);
    scenes
        .iter()
        .find(|x| x.0 == name)
        .expect("there is the scene")
        .1(&mut s);
    let mut rt = app(s).headless_runtime(size, Env::new(false, 1.0));
    run(&mut rt, 3.0);
    rt
}

fn there(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    // Fluent puts marks around what it was given.
    let plain = |t: &str| t.replace(['\u{2068}', '\u{2069}'], "");
    let said = |t: &Option<String>| t.as_deref().is_some_and(|t| plain(t).contains(words));
    rt.elements()
        .iter()
        .any(|e| said(&e.text) || said(&e.label))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    assert!(there(rt, key), "no {key}");
    rt.click(key);
    run(rt, 1.0);
}

fn write(rt: &mut Runtime<State>, words: &str) {
    rt.key(KeyEvent::from(Key::Text(words.into())));
    run(rt, 0.5);
}

/// Tabs until the focus is on this, and presses it with the space bar, as every button of the app is pressed from the keys.
fn press_with_keys(rt: &mut Runtime<State>, key: &str) {
    let on = |rt: &Runtime<State>| {
        let all = rt.elements();
        all.iter()
            .any(|e| e.focused && e.key.as_deref() == Some(key))
    };
    for _ in 0..300 {
        if on(rt) {
            break;
        }
        rt.key(KeyEvent::from(Key::Tab));
        rt.frame(1.0 / 60.0);
    }
    assert!(on(rt), "Tab never reaches {key}");
    rt.key(KeyEvent::from(Key::Text(" ".into())));
    run(rt, 1.0);
}

#[test]
fn an_issue_with_no_review_has_the_page_it_had() {
    let host = TestHost::new(Scenario::Board);
    let s = window(vec![host.named("Exemplo")]);
    let mut rt = app(s).headless_runtime(TALL, Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.update(|s, tx| {
        s.at_row = Some("project-/exemplo/proj-a".into());
        find("board-open").expect("it is there").press(s, tx);
    });
    run(&mut rt, 1.0);
    press(&mut rt, &format!("card-at-{CARD}"));
    assert!(!there(&rt, "issue-tabs") && !there(&rt, "issue-turn"));
    rt.update(|s, tx| find("issue-parts").expect("it is there").press(s, tx));
    run(&mut rt, 1.0);
    // With no round of review there is nothing to part, with the parts on or off.
    assert!(!there(&rt, "issue-tabs"));
}

#[test]
fn what_was_handed_over_is_of_who_did_it_and_not_a_change_of_state() {
    let rt = scene("issue-talk", (1200.0, 3000.0));
    assert!(says(&rt, "O cupom entra no carrinho") && says(&rt, "Fazendo → Verificando"));
    assert!(!says(&rt, "Mudou de estado"), "both moves of it have who made them");
    assert!(says(&rt, "Orquestrador") && says(&rt, "Entrada → Fazendo"));
}

#[test]
fn the_chosen_part_stays_when_the_issue_is_closed_and_opened() {
    let mut rt = scene("issue-talk", TALL);
    assert!(!there(&rt, "issue-integrate"));
    press(&mut rt, "segment2");
    assert!(there(&rt, "issue-integrate"));
    press(&mut rt, "card-close");
    assert!(!there(&rt, "issue-tabs"));
    press(&mut rt, &format!("card-at-{CARD}"));
    assert!(there(&rt, "issue-integrate"), "it opened on another part");
    // And what the window kept says it to the next one.
    let mut s = state(Scenario::Ready);
    kept::read(&mut s, r#"{"issue_parts":true,"issue_part":{"12":"code"}}"#);
    assert!(s.model.issue_parts);
}

#[test]
fn integrating_what_cannot_be_says_what_is_missing() {
    let mut rt = scene("issue-review", TALL);
    assert!(says(&rt, "Para integrar faltam 4 coisas"));
    press(&mut rt, "issue-integrate");
    assert_eq!(rt.state.surface, None, "it asked to integrate");
    let told = rt.elements();
    assert!(
        told.iter()
            .any(|e| e.key.as_deref() == Some("issue-why") && e.role == "alert")
    );
}

#[test]
fn a_ready_one_asks_before_it_integrates() {
    let mut rt = scene("issue-ready", TALL);
    press(&mut rt, "issue-integrate");
    assert_eq!(rt.state.surface, Some(Surface::CardIntegrate));
}

#[test]
fn a_phone_holds_the_button_and_the_list_is_one_press_away() {
    let mut rt = scene("issue-review", PHONE);
    assert!(there(&rt, "issue-integrate") && !there(&rt, "issue-held-list"));
    press(&mut rt, "issue-box-title");
    assert!(there(&rt, "issue-held-list") && there(&rt, "issue-check-review"));
}

#[test]
fn from_another_computer_the_button_says_where_to_press() {
    let mut rt = scene("issue-remote", TALL);
    assert!(says(&rt, "Só dá para fazer no computador onde o Moe roda."));
    press(&mut rt, "issue-integrate");
    assert_eq!(rt.state.surface, None);
}

#[test]
fn a_refusal_asks_why_and_the_issue_is_a_draft_again() {
    let mut rt = scene("issue-ready", TALL);
    press(&mut rt, "open-card-refuse");
    assert_eq!(rt.state.surface, Some(Surface::CardRefuse));
    press(&mut rt, "card-refuse-yes");
    assert_eq!(
        rt.state.surface,
        Some(Surface::CardRefuse),
        "it was refused with no reason"
    );
    press(&mut rt, "card-refuse-why");
    write(&mut rt, "O caminho é outro.");
    press(&mut rt, "card-refuse-yes");
    assert!(!there(&rt, "card-refuse-why"));
}

#[test]
fn asking_for_a_change_gives_it_back_to_be_done() {
    let mut rt = scene("issue-ready", TALL);
    press(&mut rt, "open-card-ask-change");
    write(&mut rt, "O mínimo é sobre os produtos.");
    press(&mut rt, "issue-change-send");
    assert!(says(&rt, "Fazendo"), "it did not go back");
    assert!(!there(&rt, "issue-change-send"));
}

#[test]
fn the_rounds_and_the_buttons_are_reached_and_pressed_with_the_keys() {
    let mut rt = scene("issue-review", TALL);
    press_with_keys(&mut rt, "issue-fold-1");
    assert!(
        there(&rt, "issue-test-1-test"),
        "the older round did not open"
    );
    let mut rt = scene("issue-ready", TALL);
    press_with_keys(&mut rt, "issue-integrate");
    assert_eq!(rt.state.surface, Some(Surface::CardIntegrate));
}

#[test]
fn the_parts_are_walked_with_the_arrows_and_commenting_goes_to_the_conversation() {
    let mut rt = scene("issue-review", TALL);
    for _ in 0..300 {
        if rt
            .elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("segment2"))
        {
            break;
        }
        rt.key(KeyEvent::from(Key::Tab));
        rt.frame(1.0 / 60.0);
    }
    rt.key(KeyEvent::from(Key::Left));
    run(&mut rt, 1.0);
    assert!(
        there(&rt, "issue-code"),
        "the arrow did not change the part"
    );
    rt.update(|s, tx| find("card-decide").expect("it is there").press(s, tx));
    run(&mut rt, 1.0);
    assert!(!there(&rt, "issue-code") && there(&rt, "card-activity"));
}

#[test]
fn a_comment_is_written_on_a_line_with_the_keys_alone() {
    let mut rt = scene("issue-code", TALL);
    let first = rt.elements().iter().find_map(|e| {
        let key = e.key.as_deref()?;
        key.starts_with("issue-comment-").then(|| key.to_string())
    });
    press_with_keys(&mut rt, &first.expect("a line takes a comment"));
    assert!(there(&rt, "issue-line-save"), "the box did not open");
    write(&mut rt, "Falta o caso do zero.");
    assert!(
        says(&rt, "Falta o caso do zero."),
        "the words did not reach the box"
    );
    press_with_keys(&mut rt, "issue-line-save");
    assert!(!there(&rt, "issue-line-save"));
    assert!(
        says(&rt, "Falta o caso do zero."),
        "the comment is not on the line"
    );
}

/// A state of the page with the Host that answers it, which a test can make refuse.
fn with_host(state: &str, part: Part) -> (TestHost, Runtime<State>) {
    let mut s = window(vec![TestHost::new(Scenario::Ready).named("Exemplo")]);
    let host = issue_page(&mut s, state, part);
    let mut rt = app(s).headless_runtime(TALL, Env::new(false, 1.0));
    run(&mut rt, 3.0);
    (host, rt)
}

fn first_comment_button(rt: &Runtime<State>) -> String {
    let first = rt.elements().iter().find_map(|e| {
        let key = e.key.as_deref()?;
        key.starts_with("issue-comment-").then(|| key.to_string())
    });
    first.expect("a line takes a comment")
}

#[test]
fn a_comment_the_host_refuses_stays_in_its_box_and_says_which_words_it_was_on() {
    let (host, mut rt) = with_host("waiting", Part::Code);
    let line = first_comment_button(&rt);
    press(&mut rt, &line);
    write(&mut rt, "Falta o caso do zero.");
    host.set(Scenario::Refuses);
    press(&mut rt, "issue-line-save");
    assert!(there(&rt, "issue-line-save") && says(&rt, "Falta o caso do zero."));
    let quoted = host.sent().into_iter().any(|c| {
        matches!(c, Command::CommentCard { quote: Some(q), line: Some(_), .. } if !q.is_empty())
    });
    assert!(quoted, "the words of the line did not go with it");
    host.set(Scenario::Board);
    press(&mut rt, "issue-line-save");
    assert!(!there(&rt, "issue-line-save"), "it was taken");
}

#[test]
fn a_change_the_host_refuses_keeps_what_was_asked() {
    let (host, mut rt) = with_host("ready", Part::Review);
    press(&mut rt, "open-card-ask-change");
    write(&mut rt, "O mínimo é sobre os produtos.");
    host.set(Scenario::Refuses);
    press(&mut rt, "issue-change-send");
    assert!(there(&rt, "issue-change-send") && says(&rt, "O mínimo é sobre os produtos."));
}

#[test]
fn a_refusal_the_host_does_not_take_is_still_written_when_asked_again() {
    let (host, mut rt) = with_host("ready", Part::Review);
    press(&mut rt, "open-card-refuse");
    press(&mut rt, "card-refuse-why");
    write(&mut rt, "O caminho é outro.");
    host.set(Scenario::Refuses);
    press(&mut rt, "card-refuse-yes");
    press(&mut rt, "open-card-refuse");
    assert!(says(&rt, "O caminho é outro."));
}

#[test]
fn with_no_link_the_refusal_stays_open_with_its_words() {
    let (host, mut rt) = with_host("ready", Part::Review);
    press(&mut rt, "open-card-refuse");
    press(&mut rt, "card-refuse-why");
    write(&mut rt, "O caminho é outro.");
    host.link(Link::Absent);
    run(&mut rt, 1.0);
    rt.key(KeyEvent::from(Key::Enter));
    run(&mut rt, 1.0);
    assert_eq!(rt.state.surface, Some(Surface::CardRefuse));
    assert!(says(&rt, "O caminho é outro."));
}

#[test]
fn asking_for_a_change_from_another_part_opens_the_one_with_the_box() {
    let (_host, mut rt) = with_host("ready", Part::Talk);
    rt.update(|s, tx| find("card-ask-change").expect("it is there").press(s, tx));
    run(&mut rt, 1.0);
    assert!(there(&rt, "issue-change-send"));
}

#[test]
fn an_issue_opened_again_on_its_code_shows_it_again() {
    let (_host, mut rt) = with_host("waiting", Part::Code);
    first_comment_button(&rt);
    press(&mut rt, "card-close");
    press(&mut rt, &format!("card-at-{CARD}"));
    first_comment_button(&rt);
}

#[test]
fn the_name_of_who_makes_it_opens_their_conversation_beside_and_the_narrow_page_still_integrates() {
    let (_host, mut rt) = with_host("waiting", Part::Review);
    rt.set_viewport((1200.0, 900.0), 1.0);
    run(&mut rt, 1.0);
    assert!(!there(&rt, "composer"));
    press(&mut rt, "issue-worker");
    assert!(there(&rt, "composer"), "no conversation beside");
    assert!(there(&rt, "issue-integrate"), "the button left the screen");
    press(&mut rt, "issue-box-title");
    assert!(there(&rt, "issue-held-list"), "the list does not open");
}

/// How many rows of the code are built.
fn lines(rt: &Runtime<State>) -> usize {
    rt.elements()
        .iter()
        .filter(|e| {
            // The line itself, and not the row that would hold it.
            let drawn = e
                .key
                .as_deref()
                .is_some_and(|k| k.starts_with("issue-diff-"));
            drawn && !e.exiting
        })
        .count()
}

/// Gives the keyboard to the conversation beside the issue.
fn to_the_talk(rt: &mut Runtime<State>) {
    press(rt, "composer");
    assert_eq!(
        moe_ui::board::page(&rt.state),
        None,
        "the issue is still active"
    );
}

#[test]
fn an_issue_in_a_column_that_is_not_the_active_one_has_all_its_parts() {
    let mut rt = scene("issue-beside", (1300.0, 900.0));
    press(&mut rt, "issue-log-2-test");
    to_the_talk(&mut rt);
    assert!(there(&rt, "issue-integrate"), "the box to integrate");
    assert!(
        there(&rt, "issue-fold-2") && there(&rt, "issue-log-text"),
        "the review and the log"
    );
    press(&mut rt, "segment1");
    let before = lines(&rt);
    assert!(before > 5, "{before} lines of code");
    let line = first_comment_button(&rt);
    press(&mut rt, &line);
    assert!(there(&rt, "issue-line-save"), "the box did not open");
    to_the_talk(&mut rt);
    assert!(lines(&rt) > 5, "the code emptied");
    assert!(there(&rt, "issue-line-save"), "the box of the line left");
    press(&mut rt, "segment0");
    to_the_talk(&mut rt);
    assert!(there(&rt, "card-activity"), "the conversation of the issue");
    press(&mut rt, "segment1");
    assert!(lines(&rt) > 5, "back on it");
}

#[test]
fn what_is_said_of_an_issue_reaches_its_column_while_another_is_the_active_one() {
    let mut s = window(vec![TestHost::new(Scenario::Ready).named("Exemplo")]);
    let host = issue_page_beside(&mut s, "reviewing");
    let mut rt = app(s).headless_runtime((1300.0, 900.0), Env::new(false, 1.0));
    run(&mut rt, 3.0);
    to_the_talk(&mut rt);
    assert!(says(&rt, "ainda revisa."), "the round is open");
    let logs = || {
        let all = host.sent();
        all.iter()
            .filter(|c| matches!(c, Command::GetCardLog { .. }))
            .count()
    };
    let read = logs();

    host.verdict_of_issue("approved");
    run(&mut rt, 2.0);
    assert!(says(&rt, "aprovaram."), "the top line is stale");
    assert!(logs() > read, "its log was not read again");

    host.write(&Command::CommentCard {
        card: CARD,
        text: "Chegou agora.".into(),
        reply_to: None,
        file: None,
        line: None,
        quote: None,
    });
    run(&mut rt, 2.0);
    press(&mut rt, "segment0");
    to_the_talk(&mut rt);
    assert!(says(&rt, "Chegou agora."), "the comment did not arrive");
}

#[test]
fn a_diff_of_five_thousand_lines_opens_and_only_what_is_seen_is_built() {
    let from = std::time::Instant::now();
    let rt = scene("issue-large", (1200.0, 800.0));
    let took = from.elapsed();
    let built = rt
        .elements()
        .iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("issue-line-"))
        })
        .count();
    assert!(built > 10 && built < 200, "{built} lines built");
    // For the log of the run: the window, the page, the file and 180 frames.
    println!("issue-large: {built} lines built, {took:?} for the scene");
}
