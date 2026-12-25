//! The box where a message is written, on screen: what is there in each state, where it is, and the keys. What becomes of the words is in
//! `src/composer_tests.rs`.

use moe_kit::{GLYPH_LG, SP_2, SP_3, SP_4, TALK_W};
use moe_proto::{Command, Delivery};
use moe_rune::app::{State, app};
use moe_rune::fixture::{Scenario, TestHost, window};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn opened(host: &TestHost, session: &str) -> Runtime<State> {
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.click(&format!("session-{session}"));
    run(&mut rt, 1.0);
    rt
}

fn part(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let all = rt.elements();
    all.iter().find(|e| e.key.as_deref() == Some(key)).cloned()
}

#[track_caller]
fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    part(rt, key).unwrap_or_else(|| panic!("no {key}")).rect
}

fn write(rt: &mut Runtime<State>, session: &str, words: &str) {
    rt.click(&format!("composer-text-{session}"));
    rt.key(KeyEvent::from(Key::Text(words.into())));
    run(rt, 0.3);
}

fn sent(host: &TestHost) -> Vec<(String, Option<Delivery>)> {
    let all = host.wrote().into_iter();
    all.filter_map(|c| match c {
        Command::Send {
            message, priority, ..
        } => Some((message, priority)),
        _ => None,
    })
    .collect()
}

#[test]
fn the_box_is_where_and_as_large_as_in_the_current_interface() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    let frame = rect(&rt, "composer");
    // As wide as the text of the conversation: the column, or what the window leaves of it.
    let room = rect(&rt, "talk-s1")[2] - 2.0 * SP_4;
    assert!((frame[2] - room.min(TALK_W)).abs() < 1.0, "{frame:?}");
    // One line: the buttons say how high it is.
    assert!(
        (frame[3] - (GLYPH_LG + 2.0 * SP_3)).abs() < 1.5,
        "{frame:?}"
    );
    let send = rect(&rt, "composer-send");
    let right = frame[0] + frame[2] - send[0] - send[2];
    assert!(
        (right - SP_3).abs() < 1.0 && (send[2] - GLYPH_LG).abs() < 0.5,
        "{send:?}"
    );
    let talk = rect(&rt, "talk-s1");
    assert!(talk[1] + talk[3] + SP_2 <= frame[1] + 1.0);
    // It grows with the words, upwards.
    write(&mut rt, "s1", "uma\nduas\ntrês");
    run(&mut rt, 1.0);
    let grown = rect(&rt, "composer");
    assert!(grown[1] < frame[1] && (grown[1] + grown[3] - frame[1] - frame[3]).abs() < 1.0);
    let low = rect(&rt, "composer-send");
    assert!((low[1] - send[1]).abs() < 1.0, "beside the last line");
}

#[test]
fn return_sends_shift_return_breaks_the_line_and_the_button_does_the_same() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s1");
    write(&mut rt, "s1", "olá, à ação");
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: shift,
    });
    rt.key(KeyEvent::from(Key::Text("fim".into())));
    rt.key(KeyEvent::from(Key::Enter));
    run(&mut rt, 0.3);
    write(&mut rt, "s1", "outra");
    rt.click("composer-send");
    run(&mut rt, 0.3);
    assert_eq!(
        sent(&host),
        [("olá, à ação\nfim".into(), None), ("outra".into(), None)]
    );
    // Empty, the button does nothing.
    rt.click("composer-send");
    assert_eq!(sent(&host).len(), 2);
}

#[test]
fn while_the_agent_works_there_is_a_stop_and_a_message_joins_or_waits() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = opened(&host, "s0");
    assert!(part(&rt, "composer-stop").is_some() && part(&rt, "composer-send").is_none());
    write(&mut rt, "s0", "agora");
    assert!(part(&rt, "composer-send").is_some());
    rt.key(KeyEvent::from(Key::Enter));
    run(&mut rt, 0.1);
    write(&mut rt, "s0", "depois");
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: cmd,
    });
    run(&mut rt, 0.1);
    assert_eq!(
        sent(&host),
        [
            ("agora".into(), Some(Delivery::Next)),
            ("depois".into(), Some(Delivery::Later))
        ]
    );
}

#[test]
fn a_message_on_its_way_is_seen_under_the_words() {
    let host = TestHost::new(Scenario::HoldsWrites);
    let mut rt = opened(&host, "s1");
    write(&mut rt, "s1", "a caminho");
    rt.key(KeyEvent::from(Key::Enter));
    run(&mut rt, 0.5);
    let there = |rt: &Runtime<State>, words: &str| {
        let all = rt.elements();
        all.iter().any(|e| e.text.as_deref() == Some(words))
    };
    assert!(there(&rt, "a caminho") && there(&rt, "Enviando"));
    host.set(Scenario::Refuses);
    host.release(false);
    run(&mut rt, 0.5);
    assert!(!there(&rt, "Enviando") && there(&rt, "A mensagem não foi enviada"));
}
