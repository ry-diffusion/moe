use moe_proto::{ErrorCode, PROTOCOL, ProtoError};

use super::*;
use crate::fixture;

/// Steps, and gives each request an id the way `app` does.
fn run(m: &mut Model, now: f64, event: Event, id: u64) {
    for effect in step(m, now, event) {
        if let Effect::Ask { read, attempt } = effect {
            step(
                m,
                now,
                Event::Sent {
                    id: RequestId(id),
                    read,
                    attempt,
                },
            );
        }
    }
}

fn arrived(event: Wire) -> Event {
    Event::Arrived(Envelope {
        v: PROTOCOL,
        seq: 1,
        ts: 0,
        event,
    })
}

fn page(id: u64, text: &str) -> Event {
    let item = Item::Agent {
        text: text.into(),
        images: vec![],
    };
    let items = vec![moe_proto::IndexedItem { index: 7, item }];
    arrived(Wire::Reply {
        id: RequestId(id),
        reply: TranscriptPage {
            items,
            total: 8,
            has_more: true,
            loaded: true,
        }
        .into(),
    })
}

fn shown(m: &Model) -> &Conversation {
    m.conversation().unwrap().1.load.shown().unwrap()
}

#[test]
fn a_late_answer_does_not_replace_the_newer_one() {
    let mut m = Model::default();
    let read = Read::Conversation("s1".into());
    run(&mut m, 0.0, Event::Open("s1".into()), 1);
    run(&mut m, 1.0, Event::Again(read), 2);
    run(&mut m, 2.0, page(2, "new"), 0);
    run(&mut m, 3.0, page(1, "old"), 0);
    assert_eq!(
        shown(&m).items,
        [Item::Agent {
            text: "new".into(),
            images: vec![]
        }]
    );
}

#[test]
fn the_clock_is_only_watched_while_something_is_awaited() {
    let mut m = Model::default();
    assert_eq!(m.due(), None);
    run(&mut m, 5.0, Event::Open("s1".into()), 1);
    assert_eq!(m.due(), Some(5.0 + SKELETON_AFTER));
    run(&mut m, 5.0 + SKELETON_AFTER, Event::Tick, 0);
    assert_eq!(m.due(), Some(5.0 + SLOW_AFTER));
    run(&mut m, 5.0 + SLOW_AFTER, Event::Tick, 0);
    assert_eq!(m.conversation().unwrap().1.patience, Patience::Slow);
    assert_eq!(m.due(), None);
}

#[test]
fn a_failed_reload_keeps_what_was_shown() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Open("s1".into()), 1);
    run(&mut m, 0.0, page(1, "kept"), 0);
    run(
        &mut m,
        1.0,
        Event::Again(Read::Conversation("s1".into())),
        2,
    );
    run(
        &mut m,
        1.0,
        arrived(Wire::Error {
            id: Some(RequestId(2)),
            error: ProtoError::new(ErrorCode::Internal, "no"),
        }),
        0,
    );
    assert!(matches!(
        m.conversation().unwrap().1.load,
        Load::Failed { .. }
    ));
    assert_eq!(shown(&m).items.len(), 1);
}

#[test]
fn a_new_item_goes_to_the_end_and_a_gap_asks_for_the_page_again() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Open("s1".into()), 1);
    run(&mut m, 0.0, page(1, "seven"), 0);
    let append = |index| {
        arrived(Wire::ItemAppended {
            session_id: "s1".into(),
            index,
            item: fixture::item(0),
        })
    };
    run(&mut m, 1.0, append(8), 0);
    assert_eq!((shown(&m).base, shown(&m).items.len()), (7, 2));
    let effects = step(&mut m, 2.0, append(12));
    assert!(effects.into_iter().any(|e| matches!(
        e,
        Effect::Ask {
            read: Read::Conversation(_),
            ..
        }
    )));
}
