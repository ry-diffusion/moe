//! What the agent asks, on screen: over the box, answered with the pointer or the keyboard. What an answer does is in `src/ask_tests.rs`.

use moe_proto::Command;
use moe_rune::app::{State, app};
use moe_rune::fixture::{Scenario, TestHost, window};
use rune::{ElementInfo, Env, Key, KeyEvent, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn opened(host: &TestHost) -> Runtime<State> {
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.click("session-s0");
    run(&mut rt, 1.0);
    rt
}

fn part(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let all = rt.elements();
    all.iter().find(|e| e.key.as_deref() == Some(key)).cloned()
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent::from(key));
    run(rt, 0.3);
}

#[test]
fn a_permission_is_over_the_box_and_goes_when_it_is_answered() {
    let host = TestHost::new(Scenario::Permission);
    let mut rt = opened(&host);
    let card = part(&rt, "permission-4").expect("the permission").rect;
    let frame = part(&rt, "composer").expect("the box").rect;
    assert!((card[0] - frame[0]).abs() < 1.0 && (card[2] - frame[2]).abs() < 1.0);
    assert!(card[1] + card[3] < frame[1], "{card:?} {frame:?}");
    rt.click("perm-option-0");
    run(&mut rt, 0.5);
    let wrote = host.wrote();
    let [
        Command::AnswerPermission {
            option_id,
            index: 4,
            ..
        },
    ] = &wrote[..]
    else {
        panic!("{wrote:?}");
    };
    assert_eq!(option_id.as_deref(), Some("sim"));
    assert!(part(&rt, "permission-4").is_none());
    // The keyboard is in the box again.
    key(&mut rt, Key::Text("e depois".into()));
    key(&mut rt, Key::Enter);
    assert!(matches!(&host.wrote()[1], Command::Send { message, .. } if message == "e depois"));
}

#[test]
fn a_form_takes_the_keyboard_and_is_answered_without_the_pointer() {
    let host = TestHost::new(Scenario::Form);
    let mut rt = opened(&host);
    key(&mut rt, Key::Text("2".into()));
    key(&mut rt, Key::Enter);
    // Of several, Return marks; "Other" opens a field and the field has the keyboard.
    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Text("3".into()));
    key(&mut rt, Key::Text("na capa, à direita".into()));
    rt.click("ask-next");
    run(&mut rt, 0.5);
    let wrote = host.wrote();
    let [
        Command::AnswerPermission {
            answers: Some(answers),
            ..
        },
    ] = &wrote[..]
    else {
        panic!("{wrote:?}");
    };
    let answers: Vec<_> = answers
        .0
        .iter()
        .map(|(q, a)| (q.as_str(), a.joined()))
        .collect();
    let place = "Topo, na capa, à direita".to_string();
    let whole = [
        ("Onde ela aparece?", place),
        ("Qual cor a loja usa?", "Verde".into()),
    ];
    assert_eq!(answers, whole);
    assert!(part(&rt, "ask-form").is_none());
}

#[test]
fn a_form_does_not_take_the_keyboard_from_who_is_writing() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host);
    rt.click("composer-text-s0");
    key(&mut rt, Key::Text("meio".into()));
    host.emit(moe_proto::Event::ItemAppended {
        session_id: "s0".into(),
        index: moe_rune::fixture::ITEMS,
        item: moe_rune::fixture::asks_a_form(),
    });
    run(&mut rt, 0.5);
    assert!(part(&rt, "ask-form").is_some());
    key(&mut rt, Key::Text(" 1 texto".into()));
    key(&mut rt, Key::Enter);
    assert!(
        matches!(&host.wrote()[..], [Command::Send { message, .. }] if message == "meio 1 texto")
    );
}
