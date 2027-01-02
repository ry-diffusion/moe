//! The page of an issue in parts (MOE-1592): it is off until it is asked for, what is chosen stays chosen, and what the person does from
//! it, with the pointer and with the keys alone.

use moe_ui::actions::find;
use moe_ui::app::{State, Surface, app};
use moe_ui::fixture::{Scenario, TestHost, state, window};
use moe_ui::kept;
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
fn the_parts_are_off_until_they_are_asked_for() {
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
    // With no round of review there is nothing to part: the page stays the one it was.
    assert!(!there(&rt, "issue-tabs"));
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
