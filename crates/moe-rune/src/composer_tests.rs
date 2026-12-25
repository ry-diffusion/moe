//! What is written is never lost: it leaves the box once, and is back in it when it did not arrive.

use moe_proto::client::Link;
use moe_proto::{Command, Delivery, Draft, QueuedAction};

use crate::bare::Bare;
use crate::fixture::{Scenario, TestHost, window};
use crate::model::Event;
use crate::writes::End;

const UP: Link = Link::Connected { head_seq: 0 };

fn down() -> Link {
    Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    }
}

fn on(host: &TestHost, session: &str) -> Bare {
    let mut w = Bare::new(window(vec![host.named("Exemplo")]));
    w.send(Event::Open(session.into()));
    w
}

fn words(w: &Bare) -> &str {
    w.model.draft().map_or("", |d| &d.text.text)
}

fn text(text: &str) -> Draft {
    Draft {
        text: text.into(),
        images: vec![],
        files: vec![],
    }
}

#[test]
fn a_message_leaves_the_box_once_and_only_with_something_in_it() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = on(&host, "s1");
    w.write("  \n ");
    w.send(Event::Submit(false));
    assert_eq!(host.wrote(), []);
    w.write("  olá, ação \n");
    w.send(Event::Submit(false));
    w.send(Event::Submit(false));
    let sent = |session: &str, message: &str, priority| Command::Send {
        session_id: session.into(),
        message: message.into(),
        priority,
        images: vec![],
        files: vec![],
        uploads: vec![],
    };
    assert_eq!(host.wrote(), [sent("s1", "olá, ação", None)]);
    assert_eq!(words(&w), "");
    // The first one works: the message joins the turn, or waits for its end.
    w.send(Event::Open("s0".into()));
    for (later, how) in [(false, Delivery::Next), (true, Delivery::Later)] {
        w.write("mais uma");
        w.send(Event::Submit(later));
        assert_eq!(host.wrote().pop(), Some(sent("s0", "mais uma", Some(how))));
    }
}

#[test]
fn what_was_not_sent_comes_back_before_what_is_being_written_in_its_own_box() {
    let host = TestHost::new(Scenario::HoldsWrites);
    let mut w = on(&host, "s1");
    w.write("primeira");
    w.send(Event::Submit(false));
    let leaving = |w: &Bare| w.model.leaving("s1").count();
    assert_eq!((leaving(&w), words(&w)), (1, ""));
    w.write("segunda");
    // Another conversation is open when the answer comes: its box is left alone.
    w.send(Event::Open("s2".into()));
    w.write("de outra");
    host.set(Scenario::Refuses);
    host.release(false);
    w.turn();
    assert_eq!((leaving(&w), words(&w)), (0, "de outra"));
    assert_eq!(w.told("A mensagem não foi enviada"), 1);
    w.send(Event::Open("s1".into()));
    assert_eq!(words(&w), "primeira\n\nsegunda");
}

#[test]
fn a_connection_that_falls_gives_the_message_back_and_nothing_sends_it_again() {
    let host = TestHost::new(Scenario::HoldsWrites);
    let mut w = on(&host, "s1");
    w.write("no ar");
    w.send(Event::Submit(false));
    host.link(down());
    w.turn();
    assert_eq!(words(&w), "no ar");
    assert!(matches!(w.model.notices[0].end, End::Unknown));
    // With no connection it does not even leave.
    w.send(Event::Submit(false));
    assert_eq!(words(&w), "no ar");
    assert!(matches!(w.model.notices[1].end, End::NotSent));
    host.set(Scenario::Ready);
    host.link(UP);
    w.turn();
    assert_eq!((host.wrote(), words(&w)), (vec![], "no ar"));
}

#[test]
fn another_connection_keeps_the_boxes_of_this_one() {
    let (host, other) = (
        TestHost::new(Scenario::HoldsWrites),
        TestHost::new(Scenario::Ready),
    );
    let mut w = Bare::new(window(vec![host.named("Um"), other.named("Dois")]));
    w.send(Event::Open("s1".into()));
    w.write("para o Um");
    w.send(Event::Submit(false));
    w.send(Event::Connect(1));
    w.send(Event::Open("s1".into()));
    assert_eq!(words(&w), "");
    w.send(Event::Connect(0));
    w.send(Event::Open("s1".into()));
    assert_eq!(words(&w), "para o Um");
}

#[test]
fn words_are_put_in_the_box_of_a_conversation_that_is_not_open() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = on(&host, "s1");
    w.write("meu texto");
    assert!(w.model.has_draft("s1") && !w.model.has_draft("s2"));
    w.model.fill("s2", text("ação de volta"));
    assert_eq!(words(&w), "meu texto");
    assert!(w.model.has_draft("s2"));
    w.send(Event::Open("s2".into()));
    assert_eq!(words(&w), "ação de volta");
    let caret = w.model.draft().unwrap().text.focus;
    assert_eq!(caret, "ação de volta".len());
    // An attachment alone would be lost too.
    let image = moe_proto::ImageRef {
        mime: "image/png".into(),
        sha256: "0".repeat(64),
    };
    let images = vec![image];
    w.model.fill("s1", Draft { images, ..text("") });
    w.send(Event::Open("s1".into()));
    w.write("");
    assert!(w.model.has_draft("s1") && w.model.may_send());
}

#[test]
fn stop_takes_back_the_last_message_that_waits_and_then_interrupts_the_turn() {
    let host = TestHost::new(Scenario::Queue);
    let mut w = on(&host, "s0");
    w.wait(0.1);
    let acts = |host: &TestHost| -> Vec<_> {
        let all = host.wrote().into_iter();
        all.map(|c| match c {
            Command::ActOnQueued {
                message, action, ..
            } => Some((message, action)),
            Command::Cancel { .. } => None,
            other => panic!("{other:?}"),
        })
        .collect()
    };
    w.write("já escrito");
    w.send(Event::Halt);
    w.wait(0.1);
    assert_eq!(acts(&host), [Some((8, QueuedAction::Edit))]);
    assert_eq!(words(&w), "Depois confira a vitrine.\n\njá escrito");
    // The agent does not give the other one back: the next stop is for the turn.
    host.set(Scenario::Refuses);
    w.send(Event::Halt);
    assert_eq!(w.told("A mensagem continua na fila"), 1);
    host.set(Scenario::Queue);
    w.send(Event::Halt);
    assert_eq!(
        acts(&host)[1..],
        [Some((7, QueuedAction::Edit)), None],
        "then the turn"
    );
    w.wait(0.1);
    assert!(!w.model.running());
}
