//! What is written is never lost: it leaves the box once, and is back in it when it did not arrive.

use moe_core::Img;
use moe_core::attach::{Attached, FILE_MAX_BYTES, MESSAGE_IMAGES_MAX, Refusal};
use moe_core::group_chat::Quote;
use moe_proto::client::Link;
use moe_proto::{Command, Delivery, Draft, QueuedAction};

use crate::attach::Piece;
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

/// It blinked with the agent at work: the Host had taken it, and the queue came a moment later (card MOE-823).
#[test]
fn a_message_that_was_taken_stays_until_the_queue_shows_it_and_the_same_words_twice_are_two() {
    let host = TestHost::new(Scenario::HoldsWrites);
    let mut w = on(&host, "s0");
    let waits = |w: &Bare| w.model.queue.shown().map_or(0, Vec::len);
    let before = waits(&w);
    for _ in 0..2 {
        w.write("ok");
        w.send(Event::Submit(false));
    }
    let seen = |w: &Bare| (w.model.leaving("s0").count(), waits(w) - before);
    assert_eq!(seen(&w), (2, 0));
    host.set(Scenario::Ready);
    host.release(true);
    let mut all = Vec::new();
    for _ in 0..40 {
        w.runtime().frame(0.02);
        all.push(seen(&w));
    }
    assert!(
        all.iter().all(|(leaves, waits)| leaves + waits == 2),
        "{all:?}"
    );
    assert_eq!(all.last(), Some(&(0, 2)));
    assert!(w.model.landing.is_empty());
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
    // It was sent, and the machine it was sent to goes on: when it answers the message is there, and when it does not the words come back.
    w.send(Event::Connect(0));
    assert_eq!((words(&w), w.model.pending.len()), ("", 1));
    host.link(down());
    w.turn();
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

fn image(byte: u8) -> Attached {
    Attached::Image(Img::new("image/png", vec![byte; 3]))
}

/// Attaches this to the open conversation, as if it had been read from the disk.
fn attach(w: &mut Bare, what: Attached) -> Result<(), Refusal> {
    let of = (w.model.connection, w.model.open.clone().unwrap());
    let id = w.model.wait_for("algo".into()).unwrap();
    let done = w.model.attach(&of, id, Ok(what));
    w.turn();
    done
}

/// What the Host was sent, by kind.
fn kinds(host: &TestHost) -> Vec<&'static str> {
    host.wrote().iter().map(|c| c.kind()).collect()
}

#[test]
fn what_is_attached_arrives_before_its_message_and_the_next_one_waits_for_it() {
    let host = TestHost::new(Scenario::HoldsWrites);
    let mut w = on(&host, "s1");
    attach(&mut w, image(1)).unwrap();
    // The same picture twice is one.
    attach(&mut w, image(1)).unwrap();
    let file = |name: &str, size: usize| Attached::File {
        name: name.into(),
        bytes: Img::new("text/plain", vec![7; size]),
    };
    attach(&mut w, file("grande.txt", 1_100_000)).unwrap();
    w.write("com anexos");
    w.send(Event::Submit(false));
    w.write("logo depois");
    w.send(Event::Submit(false));
    assert!(!w.model.has_draft("s1"));
    host.release(false);
    w.turn();
    let uploads = [
        "upload_blob",
        "upload_chunk",
        "upload_chunk",
        "upload_chunk",
        "upload_finish",
    ];
    assert_eq!(kinds(&host), uploads);
    host.release(false);
    w.turn();
    let wrote = host.wrote();
    let [
        ..,
        Command::Send {
            message,
            images,
            uploads,
            ..
        },
        Command::Send { message: next, .. },
    ] = &wrote[..]
    else {
        panic!("{wrote:?}");
    };
    assert_eq!((&**message, &**next), ("com anexos", "logo depois"));
    assert_eq!((images.len(), uploads.len()), (1, 1));
    assert!(w.model.boxes.held.is_empty(), "nothing is kept for nobody");
}

#[test]
fn a_message_that_fails_comes_back_with_all_that_was_attached_and_uploads_it_again() {
    let host = TestHost::new(Scenario::Refuses);
    let mut w = on(&host, "s1");
    let file = Attached::File {
        name: "nota.txt".into(),
        bytes: Img::new("text/plain", vec![7]),
    };
    attach(&mut w, image(1)).unwrap();
    attach(&mut w, file).unwrap();
    w.write("com anexos");
    let has = |w: &Bare| {
        let d = w.model.draft().unwrap();
        (d.text.text.clone(), d.images.len(), d.uploads.len())
    };
    let all = ("com anexos".to_string(), 1, 1);
    // The upload is refused, so the message never leaves.
    w.send(Event::Submit(false));
    assert_eq!((has(&w), w.model.pending.len()), (all.clone(), 0));
    assert!(!kinds(&host).contains(&"send"));
    assert_eq!(w.told("A mensagem não foi enviada"), 1);
    // The connection falls in the middle: it did not leave, and that is what is said.
    host.set(Scenario::HoldsWrites);
    w.send(Event::Submit(false));
    host.link(down());
    w.turn();
    assert_eq!(has(&w), all);
    assert!(matches!(w.model.notices.last().unwrap().end, End::NotSent));
    host.set(Scenario::Ready);
    host.link(UP);
    w.turn();
    let before = kinds(&host).len();
    w.send(Event::Submit(false));
    let again = ["upload_blob", "upload_file", "send"];
    assert_eq!(kinds(&host)[before..], again);
    assert!(!w.model.has_draft("s1"));
}

#[test]
fn what_is_read_goes_to_the_draft_that_waits_for_it_and_only_there() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = on(&host, "s1");
    let of = (0, "s1".to_string());
    w.write("espera");
    let [one, two] = ["a", "b"].map(|n| w.model.wait_for(n.into()).unwrap());
    // It does not leave without what is still being read.
    w.send(Event::Submit(false));
    assert_eq!((host.wrote(), words(&w)), (vec![], "espera"));
    w.model.detach(&Piece::Reading(two));
    w.send(Event::Open("s2".into()));
    w.model.attach(&of, one, Ok(image(1))).unwrap();
    w.model.attach(&of, two, Ok(image(2))).unwrap();
    assert!(!w.model.has_draft("s2"));
    w.send(Event::Open("s1".into()));
    let draft = w.model.draft().unwrap();
    assert_eq!((draft.images.len(), draft.reading.len()), (1, 0));
    let sha256 = draft.images[0].sha256.clone();
    w.model.detach(&Piece::Image(sha256));
    assert_eq!(w.model.draft().unwrap().images, []);
    assert!(w.model.boxes.held.is_empty());
    // What a Host refuses is refused here, before it is sent.
    for n in 0..MESSAGE_IMAGES_MAX {
        attach(&mut w, image(n as u8)).unwrap();
    }
    assert_eq!(attach(&mut w, image(200)), Err(Refusal::Full));
    let large = |byte| Attached::File {
        name: "g".into(),
        bytes: Img::new("text/plain", vec![byte; FILE_MAX_BYTES]),
    };
    attach(&mut w, large(1)).unwrap();
    attach(&mut w, large(2)).unwrap();
    assert_eq!(attach(&mut w, large(3)), Err(Refusal::Full));
}

#[test]
fn an_answer_goes_with_what_it_answers_and_comes_back_as_an_answer() {
    let host = TestHost::new(Scenario::Group);
    let mut w = on(&host, "s0");
    let quote = Quote {
        name: "proj-a".into(),
        snippet: "Fui eu".into(),
    };
    w.model.draft_mut().unwrap().quote = Some(quote.clone());
    assert!(!w.model.may_send(), "a quote alone says nothing");
    w.write("pode manter");
    w.send(Event::Submit(false));
    let message = "> ↪ proj-a: Fui eu\npode manter";
    assert!(matches!(host.wrote().pop(), Some(Command::Send { message: m, .. }) if m == message));
    let answers = |w: &Bare| w.model.draft().and_then(|d| d.quote.clone());
    assert_eq!((answers(&w), words(&w)), (None, ""));
    w.model.fill("s0", text(message));
    assert_eq!((answers(&w), words(&w)), (Some(quote), "pode manter"));
    // Of another conversation the first line is only words.
    w.model.fill("s1", text(message));
    w.send(Event::Open("s1".into()));
    assert_eq!((answers(&w), words(&w)), (None, message));
}
