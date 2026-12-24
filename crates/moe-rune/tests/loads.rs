//! The four states of each thing the screen loads, the late answers, the link and the change of connection, without a window, over the test Host.

use moe_proto::Event;
use moe_proto::client::{Link, Refusal};
use moe_rune::app::{State, app};
use moe_rune::fixture::{ITEMS, Scenario, TestHost, item, session, window};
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
    see(&rt, &["sessions-skeleton"], &["session-s0"]);
    host.release(false);
    run(&mut rt, 0.0);
    see(&rt, &["session-s0"], &["sessions-skeleton"]);
    // Refreshing: what was shown stays, and after 10 s the screen says what it waits for.
    rt.click("more");
    run(&mut rt, 0.5);
    rt.click("more-reload");
    run(&mut rt, 1.0);
    see(
        &rt,
        &["session-s0"],
        &["sessions-skeleton", "sessions-waiting"],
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
    see(&rt, &["conversation-skeleton"], &["item-"]);
    host.release(false);
    run(&mut rt, 0.5);
    see(&rt, &[&last()], &["conversation-skeleton"]);
    // Back to a conversation already seen: it is there in the next frame, and a newer page is on its way.
    rt.click("session-s1");
    run(&mut rt, 0.0);
    rt.click("session-s0");
    run(&mut rt, 0.0);
    see(&rt, &[&last()], &["conversation-skeleton"]);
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
fn answers_in_the_wrong_order_leave_the_conversation_that_is_open() {
    let host = TestHost::new(Scenario::ConversationNoAnswer);
    let mut rt = open(window(vec![host.named("a")]));
    for key in ["session-s0", "session-s1", "session-s0"] {
        rt.click(key);
        run(&mut rt, 0.0);
    }
    host.release(true);
    run(&mut rt, 0.5);
    see(&rt, &["talk-s0", &last()], &["talk-s1"]);
}

#[test]
fn live_events_change_the_list_and_the_conversation() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(window(vec![host.named("a")]));
    rt.click("session-s0");
    run(&mut rt, 0.5);
    let mut renamed = session(0);
    renamed.title = "Outro nome".into();
    host.emit(Event::SessionUpserted { session: renamed });
    host.emit(Event::ItemAppended {
        session_id: "s0".into(),
        index: ITEMS,
        item: item(0),
    });
    run(&mut rt, 0.5);
    see(&rt, &["Outro nome", &format!("item-{ITEMS}")], &[]);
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
        &["conversation-skeleton", "Sem conexão"],
        &["conversation-failed"],
    );
    host.link(up());
    run(&mut rt, 0.5);
    see(
        &rt,
        &[&last()],
        &["conversation-skeleton", "connection-trouble"],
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
    host.link(up());
    run(&mut rt, 0.1);
    see(&rt, &["session-s0"], &["connection-trouble"]);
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

#[test]
fn another_connection_shows_its_own_sessions_and_nothing_of_the_old_one() {
    let (a, b) = (
        TestHost::new(Scenario::ConversationNoAnswer),
        TestHost::new(Scenario::NoAnswer),
    );
    let mut rt = open(window(vec![a.named("Um"), b.named("Dois")]));
    rt.click("session-s0");
    run(&mut rt, 0.0);
    assert_eq!((a.connected(), b.connected()), (1, 0));
    rt.click("connection-1");
    run(&mut rt, 0.0);
    see(
        &rt,
        &["sessions-skeleton", "conversation-none"],
        &["session-s0"],
    );
    // The old Host answers late: nobody listens to it any more.
    a.release(false);
    run(&mut rt, 0.1);
    see(&rt, &["sessions-skeleton"], &["session-s0", "item-"]);
    b.release(false);
    run(&mut rt, 0.1);
    see(&rt, &["session-s0"], &["sessions-skeleton"]);
}
