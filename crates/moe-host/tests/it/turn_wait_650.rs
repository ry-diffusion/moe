//! Card #650: the end of a turn waits for the last chunks of the answer the reader dispatched before the reply, so a notice written
//! while they travel lands after the answer, never inside it. The reply carries the number of events the Client put on the channel; the
//! Host closes the turn when it has taken that many, or after the safety limit. A cancel never waits.

use std::time::Duration;

use moe_acp::{AgentKind, Event};
use moe_core::{Item, Level};
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::session::Session;
use serde_json::json;

fn actor(wait: Duration) -> (HostActor, HostHandle, u64) {
    let mut host = Host::new();
    let mut s = Session::new(1, AgentKind::Claude, std::env::temp_dir(), Level::Off);
    s.key = "turn-wait-650".into();
    s.running = true;
    s.turn_started = Some(std::time::Instant::now());
    s.t.push_user("oi".into(), vec![]);
    let generation = s.connection.generation();
    host.sessions.push(s);
    host.turn_wait.wait = wait;
    let actor = HostActor::start(host);
    let h = actor.handle();
    (actor, h, generation)
}

fn chunk(text: &str) -> Event {
    Event::Update(json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}))
}

fn take(h: &HostHandle, generation: u64, ev: Event) {
    h.test_call("take", move |host| host.take_event(1, generation, ev, moe_i18n::Lang::detect())).unwrap();
}

fn result(h: &HostHandle, generation: u64, expected: u64, stop: &'static str) {
    h.test_call("result", move |host| host.turn_result(1, generation, expected, Ok(json!({"stopReason": stop})))).unwrap();
}

fn items(h: &HostHandle) -> Vec<Item> {
    h.test_read("items", |host| host.sessions[0].t.items.to_vec()).unwrap()
}

fn running(h: &HostHandle) -> bool {
    h.test_read("running", |host| host.sessions[0].running).unwrap()
}

fn agent_texts(items: &[Item]) -> Vec<String> {
    items.iter().filter_map(|i| if let Item::Agent { text, .. } = i { Some(text.clone()) } else { None }).collect()
}

#[test]
fn the_reply_ahead_of_the_chunks_waits_and_a_notice_in_between_lands_after_the_answer() {
    let (_actor, h, generation) = actor(Duration::from_secs(30));
    take(&h, generation, chunk("Coloquei a esp"));
    // The reply is posted at once; two events (a chunk and its Seq) are still on their way through the shell.
    result(&h, generation, 3, "end_turn");
    assert!(running(&h), "the turn waits for the events the reader had dispatched");
    take(&h, generation, chunk("era por disco."));
    assert!(running(&h), "one event is still missing");
    take(&h, generation, Event::Seq(7));
    assert!(!running(&h), "the last event closed the turn");
    // A notice for the busy session waits for the turn to end, so it lands after the answer.
    h.test_call("notice", |host| host.sessions[0].t.items.push(Item::User { text: "#638 movido".into(), images: vec![], files: vec![], at: 0, system: Some("note".into()) })).unwrap();
    let items = items(&h);
    assert!(h.test_read("held", |host| !host.turn_wait.is_held(1)).unwrap());
    assert_eq!(agent_texts(&items), vec!["Coloquei a espera por disco.".to_string()], "the answer is one item");
    let n = items.len();
    assert!(matches!(&items[n - 2], Item::TurnEnd { .. }) && matches!(&items[n - 1], Item::User { .. }), "{items:?}");
}

#[test]
fn a_reply_with_every_event_taken_closes_the_turn_at_once() {
    let (_actor, h, generation) = actor(Duration::from_secs(30));
    take(&h, generation, chunk("tudo"));
    result(&h, generation, 1, "end_turn");
    assert!(!running(&h));
}

#[test]
fn the_safety_limit_closes_the_turn_when_the_events_never_come() {
    let (_actor, h, generation) = actor(Duration::from_millis(100));
    result(&h, generation, 5, "end_turn");
    assert!(running(&h));
    // A full machine may be late with the limit: what counts is that it comes, and nothing else would close the turn.
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while running(&h) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!running(&h), "the limit closed the turn");
}

#[test]
fn a_cancelled_turn_does_not_wait() {
    let (_actor, h, generation) = actor(Duration::from_secs(30));
    result(&h, generation, 5, "cancelled");
    assert!(!running(&h));
}

#[test]
fn a_result_of_an_old_connection_is_dropped() {
    let (_actor, h, generation) = actor(Duration::from_millis(100));
    result(&h, generation, 5, "end_turn");
    h.test_call("handoff", |host| host.sessions[0].connection.advance()).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(running(&h), "a stale result never closes the new connection's turn");
}

/// Card #650, measurement (`cargo test -p moe-host --test it turn_wait_650:: -- --ignored --nocapture`): the time for the Host to apply 3000
/// small chunks, one message each against batches of 256. Only the actor's side of the round trip: the shell's UI hop comes on top of each message.
#[test]
#[ignore = "timing"]
fn timing_one_by_one_against_batches() {
    for (name, size) in [("one by one", 1usize), ("batches of 256", 256)] {
        let (_actor, h, generation) = actor(Duration::from_secs(30));
        let start = std::time::Instant::now();
        for from in (0..3000usize).step_by(size) {
            let part: Vec<Event> = (from..(from + size).min(3000)).map(|i| chunk(&format!("{i} "))).collect();
            h.test_call_quiet("take", move |host| host.take_events(1, generation, part, moe_i18n::Lang::detect())).unwrap();
        }
        println!("{name}: {:?} for 3000 chunks, {} messages", start.elapsed(), 3000usize.div_ceil(size));
    }
}
