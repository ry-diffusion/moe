//! The four states of each thing the screen loads, the late answers, the link and the change of connection, without a window, over the test Host.

use moe_proto::Event;
use moe_proto::client::{Link, Refusal};
use moe_ui::app::{State, app};
use moe_ui::bare::Bare;
use moe_ui::fixture::{ITEMS, Scenario, TestHost, item, session, state, window};
use moe_ui::load::Load;
use moe_ui::model::Event as Do;
use rune::{Env, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn open(state: State) -> Runtime<State> {
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    run(&mut rt, 0.0);
    rt
}

/// At least two frames: one to ask, one to take an answer that is already there.
fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil().max(2.0) as usize {
        rt.frame(FRAME);
    }
}

/// What is on screen, without what is only fading out.
fn dump(rt: &Runtime<State>) -> String {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting)
        .map(|e| format!("{:?} {:?} {:?}\n", e.key, e.label, e.text))
        .collect()
}

#[track_caller]
fn see(rt: &Runtime<State>, there: &[&str], gone: &[&str]) {
    let words = dump(rt);
    for part in there {
        assert!(words.contains(part), "{part} is missing:\n{words}");
    }
    for part in gone {
        assert!(!words.contains(part), "{part} is there:\n{words}");
    }
}

fn last() -> String {
    format!("item-{}", ITEMS - 1)
}

fn up() -> Link {
    Link::Connected { head_seq: 1 }
}

fn down() -> Link {
    Link::Reconnecting {
        attempt: 3,
        reason: "gone".into(),
    }
}

#[test]
fn the_list_is_loading_then_ready_then_refreshing_then_failed_and_never_blank() {
    let host = TestHost::new(Scenario::NoAnswer);
    let mut rt = open(window(vec![host.named("a")]));
    see(&rt, &["sessions-loading"], &["session-s0"]);
    host.release(false);
    run(&mut rt, 0.0);
    see(&rt, &["session-s0"], &["sessions-loading"]);
    // Refreshing: what was shown stays, and after 10 s the screen says what it waits for.
    rt.click("more");
    run(&mut rt, 0.5);
    rt.click("more-reload");
    run(&mut rt, 1.0);
    see(
        &rt,
        &["session-s0"],
        &["sessions-loading", "sessions-waiting"],
    );
    run(&mut rt, 10.0);
    see(
        &rt,
        &["session-s0", "sessions-waiting", "sessions-retry"],
        &[],
    );
    host.set(Scenario::Fails);
    rt.click("sessions-retry");
    run(&mut rt, 0.1);
    see(
        &rt,
        &["session-s0", "sessions-failed", "falha de exemplo"],
        &["sessions-waiting"],
    );
    host.set(Scenario::Ready);
    rt.click("sessions-retry");
    run(&mut rt, 0.1);
    see(&rt, &["session-s0"], &["sessions-failed"]);
}

#[test]
fn a_conversation_is_loading_then_ready_then_refreshing_then_failed_and_never_blank() {
    let host = TestHost::new(Scenario::ConversationNoAnswer);
    let mut rt = open(window(vec![host.named("a")]));
    rt.click("session-s0");
    run(&mut rt, 0.3);
    see(&rt, &["conversation-loading"], &["item-"]);
    host.release(false);
    run(&mut rt, 0.5);
    see(&rt, &[&last()], &["conversation-loading"]);
    // Back to a conversation already seen: it is there in the next frame, and a newer page is on its way.
    rt.click("session-s1");
    run(&mut rt, 0.0);
    rt.click("session-s0");
    run(&mut rt, 0.0);
    see(&rt, &[&last()], &["conversation-loading"]);
    run(&mut rt, 10.2);
    see(&rt, &[&last(), "conversation-waiting"], &[]);
    host.set(Scenario::ConversationFails);
    rt.click("conversation-retry");
    run(&mut rt, 0.1);
    see(
        &rt,
        &[&last(), "conversation-failed", "falha de exemplo"],
        &["conversation-waiting"],
    );
}

#[test]
fn a_lost_link_keeps_what_is_shown_and_catches_up_when_it_is_back() {
    let host = TestHost::new(Scenario::Ready);
    host.link(up());
    let mut rt = open(window(vec![host.named("a")]));
    see(&rt, &["session-s0"], &["connection-trouble"]);
    host.link(down());
    run(&mut rt, 0.0);
    see(
        &rt,
        &["session-s0", "connection-trouble"],
        &["sessions-failed"],
    );
    // What is asked meanwhile says there is no connection, and comes by itself afterwards.
    rt.click("session-s0");
    run(&mut rt, 0.1);
    see(
        &rt,
        &["conversation-loading", "Sem conexão"],
        &["conversation-failed"],
    );
    host.link(up());
    run(&mut rt, 0.5);
    see(
        &rt,
        &[&last()],
        &["conversation-loading", "connection-trouble"],
    );
}

const PHONE: (f32, f32) = (390.0, 844.0);

fn on_a_phone(state: State) -> Runtime<State> {
    let mut rt = app(state).headless_runtime(PHONE, Env::new(false, 1.0));
    run(&mut rt, 1.0);
    rt
}

/// One of the scenes that are drawn, on a phone.
fn scene(name: &str) -> Runtime<State> {
    let scenes = app(state(Scenario::Ready)).spec.scenes;
    let mut state = state(Scenario::Ready);
    scenes.iter().find(|s| s.0 == name).unwrap().1(&mut state);
    on_a_phone(state)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let all = rt.elements();
    let one = all.iter().find(|e| e.key.as_deref() == Some(key));
    one.unwrap_or_else(|| panic!("no {key}")).rect
}

#[test]
fn on_a_phone_the_words_about_the_connection_have_their_own_place() {
    let title = |rt: &Runtime<State>| {
        let all = rt.elements();
        let one = all
            .iter()
            .find(|e| e.text.as_deref() == Some("Revisar a navegação 1"));
        one.expect("the bar has the name").rect[1]
    };
    let before = title(&scene("refused"));
    let rt = scene("lost-link");
    let [_, y, _, h] = rect(&rt, "connection-bar");
    let bar = title(&rt);
    assert!(bar > before && bar >= y + h - 1.0, "{before} {bar} {y} {h}");
}

#[test]
fn a_list_that_did_not_come_is_not_said_to_be_empty() {
    let host = TestHost::new(Scenario::Fails);
    let mut rt = on_a_phone(window(vec![host.named("a")]));
    see(
        &rt,
        &["Não deu para ver o que espera você", "home-failed"],
        &["Nada espera você", "nenhuma issue aberta"],
    );
    host.set(Scenario::Ready);
    rt.click("sessions-retry");
    run(&mut rt, 1.0);
    see(&rt, &[], &["home-failed", "Não deu para ver"]);
}

#[test]
fn with_no_project_the_start_has_the_way_to_the_first() {
    let host = TestHost::new(Scenario::Empty);
    let rt = on_a_phone(window(vec![host.named("a")]));
    see(&rt, &["home-project-add", "home-create-app"], &[]);
    let host = TestHost::new(Scenario::Ready);
    let rt = on_a_phone(window(vec![host.named("a")]));
    see(&rt, &[], &["home-project-add"]);
}

#[test]
fn a_notice_fits_in_a_phone() {
    let rt = scene("refused");
    let all = rt.elements();
    let words = |w: &str| {
        let one = all.iter().find(|e| e.text.as_deref() == Some(w));
        one.unwrap_or_else(|| panic!("no {w}")).rect
    };
    let close = all
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("dismiss-")));
    let close = close.map(|e| e.rect).next().expect("it is told");
    // The dot is before the title.
    let title = words("O projeto não foi movido");
    assert!(
        title[0] > 20.0 && close[0] + close[2] < PHONE.0 - 10.0,
        "{title:?} {close:?}"
    );
}

#[test]
fn a_refused_connection_says_so_and_connects_again_when_asked() {
    let host = TestHost::new(Scenario::Ready);
    host.link(Link::Refused(Refusal::Token));
    let mut rt = open(window(vec![host.named("a")]));
    // The words are the ones of the registry of actions.
    see(
        &rt,
        &["connection-trouble", "connection-retry", "Conectar de novo"],
        &[],
    );
    assert_eq!(host.connected(), 1, "nothing retries by itself");
    rt.click("connection-retry");
    run(&mut rt, 0.1);
    assert_eq!(host.connected(), 2);
    // The menu has it too.
    rt.click("more");
    run(&mut rt, 0.5);
    rt.click("more-connection-retry");
    run(&mut rt, 0.5);
    assert_eq!(host.connected(), 3);
    host.link(up());
    run(&mut rt, 0.1);
    see(&rt, &["session-s0"], &["connection-trouble"]);
}

#[test]
fn a_click_on_the_name_of_another_machine_puts_it_in_use() {
    let (a, b) = (
        TestHost::new(Scenario::Ready),
        TestHost::new(Scenario::Ready),
    );
    let state = window(vec![a.named("Um"), b.named("Dois")]);
    let mut rt = app(state).headless_runtime((1200.0, 4000.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    assert_eq!(rt.state.model.connection, 0);
    rt.click("machine-1");
    run(&mut rt, 0.0);
    assert_eq!((rt.state.model.connection, b.connected()), (1, 1));
}

#[test]
fn a_moe_that_is_not_open_is_said_and_can_be_opened_and_connects_by_itself() {
    let host = TestHost::new(Scenario::Ready);
    host.link(Link::Absent);
    let mut rt = open(window(vec![host.named("a")]));
    see(&rt, &["O Moe não está aberto", "Abrir o Moe"], &[]);
    assert_eq!(host.opened(), 0, "nothing opens it but the person");
    rt.click("connection-open");
    run(&mut rt, 0.1);
    see(&rt, &["Abrindo o Moe"], &["Abrir o Moe"]);
    rt.click("connection-open");
    run(&mut rt, 0.1);
    assert_eq!(host.opened(), 1, "one press opens it once");
    // It did not open: after a while the button is back.
    run(&mut rt, 20.0);
    see(&rt, &["Abrir o Moe"], &["Abrindo o Moe"]);
    rt.click("connection-open");
    host.link(up());
    run(&mut rt, 0.1);
    see(
        &rt,
        &["session-s0"],
        &["connection-trouble", "connection-open"],
    );
}

/// How many items the conversation that is open has, and whose it is.
fn shown(w: &Bare) -> Option<(String, usize)> {
    let (key, of) = w.model.conversation()?;
    let of = of.load.shown()?;
    Some((key.to_string(), of.base + of.items.len()))
}

#[test]
fn answers_in_the_wrong_order_leave_the_conversation_that_is_open() {
    let host = TestHost::new(Scenario::ConversationNoAnswer);
    let mut w = Bare::new(window(vec![host.named("a")]));
    for id in ["s0", "s1", "s0"] {
        w.send(Do::Open(id.into()));
    }
    host.release(true);
    w.turn();
    assert_eq!(shown(&w), Some(("s0".into(), ITEMS)));
}

#[test]
fn live_events_change_the_list_and_the_conversation() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.send(Do::Open("s0".into()));
    let mut renamed = session(0);
    renamed.title = "Outro nome".into();
    host.emit(Event::SessionUpserted { session: renamed });
    host.emit(Event::ItemAppended {
        session_id: "s0".into(),
        index: ITEMS,
        item: item(0),
    });
    w.turn();
    assert_eq!(w.model.session("s0").unwrap().title, "Outro nome");
    assert_eq!(shown(&w), Some(("s0".into(), ITEMS + 1)));
}

#[test]
fn each_machine_has_its_own_sessions_and_a_late_answer_is_of_the_one_it_was_asked_of() {
    let (a, b) = (
        TestHost::new(Scenario::ConversationNoAnswer),
        TestHost::new(Scenario::NoAnswer),
    );
    let mut w = Bare::new(window(vec![a.named("Um"), b.named("Dois")]));
    w.send(Do::Open("s0".into()));
    assert_eq!((a.connected(), b.connected()), (1, 1));
    w.send(Do::Connect(1));
    let empty = |w: &Bare| {
        let waits = matches!(w.model.sessions.load, Load::Loading { .. });
        waits && w.model.open.is_none() && w.model.listed().is_empty()
    };
    assert!(empty(&w));
    // The one that is not in use answers late: it is for the conversation that is open there.
    a.release(false);
    w.turn();
    assert!(empty(&w));
    b.release(false);
    w.turn();
    assert!(w.rows().contains(&"session-s0".to_string()));
    w.send(Do::Connect(0));
    assert_eq!(shown(&w), Some(("s0".into(), ITEMS)));
    assert_eq!((a.connected(), b.connected()), (1, 1));
}
