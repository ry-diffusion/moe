use moe_proto::{ErrorCode, MachineWorkersList, PROTOCOL, ProtoError};

use super::*;
use crate::fixture;
use crate::settings::Ask;

/// Steps, and gives each request an id the way `app` does.
/// The requests this makes are sent with `id`, `id + 500` and so on.
pub(super) fn run(m: &mut Model, now: f64, event: Event, mut id: u64) {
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
            id += 500;
        }
    }
}

pub(super) fn arrived(event: Wire) -> Event {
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
            ..TranscriptPage::default()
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

fn sessions(id: u64, count: usize) -> Event {
    arrived(Wire::Reply {
        id: RequestId(id),
        reply: SessionsReply {
            note: None,
            sessions: (0..count).map(fixture::session).collect(),
        }
        .into(),
    })
}

/// What a client answers by itself when the link cannot carry a request.
pub(super) fn lost(id: u64) -> Event {
    Event::Arrived(Envelope {
        v: PROTOCOL,
        seq: 0,
        ts: 0,
        event: Wire::Error {
            id: Some(RequestId(id)),
            error: ProtoError::new(ErrorCode::NotAvailable, "not connected"),
        },
    })
}

pub(super) fn up() -> Event {
    Event::Link(Link::Connected { head_seq: 1 })
}

pub(super) fn asked(effects: Effects<Effect>) -> Vec<Read> {
    effects
        .into_iter()
        .filter_map(|e| match e {
            Effect::Ask { read, .. } => Some(read),
            _ => None,
        })
        .collect()
}

#[test]
fn a_gap_seen_while_the_page_is_on_its_way_does_not_ask_again() {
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
    run(&mut m, 1.0, append(12), 2);
    assert_eq!(asked(step(&mut m, 1.0, append(13))), []);
    run(&mut m, 2.0, page(2, "the page that was asked"), 0);
    assert!(
        matches!(m.conversation().unwrap().1.load, Load::Ready(_)),
        "its answer is taken"
    );
}

/// The link is told on every frame, so what is read by the clock must not be read by it.
#[test]
fn the_tasks_of_the_machines_are_read_every_two_seconds_and_not_on_every_frame() {
    let workers = || Read::Settings(Ask::Workers);
    let mut m = Model::default();
    run(&mut m, 0.0, up(), 0);
    m.set.watches = true;
    run(&mut m, 0.0, Event::Again(workers()), 1);
    let answer = arrived(Wire::Reply {
        id: RequestId(1),
        reply: MachineWorkersList { machines: vec![] }.into(),
    });
    run(&mut m, 0.0, answer, 0);
    let mut frame = |now, link: Link| {
        let mut all = asked(step(&mut m, now, Event::Link(link)));
        all.extend(asked(step(&mut m, now, Event::Tick)));
        all
    };
    let there = || Link::Connected { head_seq: 1 };
    let down = || Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    };
    assert_eq!(frame(0.1, there()), []);
    assert_eq!(frame(1.9, there()), []);
    // Its time comes with no connection: it is read once when that is back.
    assert_eq!(frame(2.1, down()), []);
    assert_eq!(frame(3.0, there()), [workers()]);
    assert_eq!(frame(3.1, there()), []);
}

#[test]
fn what_failed_with_the_link_is_asked_again_when_it_is_up_and_only_then() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    run(&mut m, 0.0, Event::Open("s1".into()), 2);
    run(&mut m, 1.0, lost(1), 0);
    run(&mut m, 1.0, lost(501), 0);
    run(&mut m, 1.0, lost(2), 0);
    let down = Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    };
    assert_eq!(asked(step(&mut m, 1.0, Event::Link(down))), []);
    assert_eq!(
        asked(step(&mut m, 2.0, up())),
        [
            Read::Sessions,
            Read::Projects,
            Read::Conversation("s1".into())
        ]
    );
    assert_eq!(
        asked(step(&mut m, 2.0, up())),
        [],
        "once: they are on their way"
    );
}

#[test]
fn what_the_host_refused_is_not_asked_again_by_itself() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    let no = arrived(Wire::Error {
        id: Some(RequestId(1)),
        error: ProtoError::new(ErrorCode::NotAvailable, "not here"),
    });
    run(&mut m, 1.0, no, 0);
    assert_eq!(asked(step(&mut m, 2.0, up())), []);
}

#[test]
fn another_connection_starts_empty_and_an_answer_to_the_old_one_does_not_fit() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    run(&mut m, 0.0, sessions(1, 3), 0);
    run(&mut m, 0.0, Event::Open("s1".into()), 2);
    run(&mut m, 1.0, Event::Connect(1), 1);
    assert!(m.open.is_none() && m.conversations.is_empty() && m.sessions.load.shown().is_none());
    // The id of the old conversation's request, which the new connection has not used.
    run(&mut m, 1.0, page(2, "from the old one"), 0);
    assert!(m.conversations.is_empty());
    run(&mut m, 1.0, sessions(1, 2), 0);
    assert_eq!(m.sessions.load.shown().map(Vec::len), Some(2));
}

fn upserted(id: usize, status: SessionStatus) -> Event {
    let session = SessionInfo {
        status,
        ..fixture::session(id)
    };
    arrived(Wire::SessionUpserted { session })
}

#[test]
fn one_that_is_not_in_use_reads_its_lists_and_nothing_of_the_screen() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    step(&mut m, 0.0, Event::Leave);
    assert_eq!(
        asked(step(&mut m, 1.0, sessions(1, 3))),
        [Read::Cards],
        "the lists go on"
    );
    let open = step(&mut m, 2.0, Event::Open("s1".into()));
    assert_eq!(asked(open), [], "nobody looks at it");
    assert_eq!(m.due(), m.due_aside());
    assert_eq!(
        asked(step(&mut m, 3.0, Event::TakeUp)),
        [Read::Conversation("s1".into())],
        "and now somebody does"
    );
}

#[test]
fn what_was_read_is_there_when_it_is_in_use_again() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    run(&mut m, 0.0, sessions(1, 3), 0);
    run(&mut m, 0.0, Event::Open("s1".into()), 7);
    run(&mut m, 0.0, page(7, "kept"), 0);
    step(&mut m, 1.0, Event::Leave);
    // What is said meanwhile goes in too.
    let item = fixture::item(0);
    let said = arrived(Wire::ItemAppended {
        session_id: "s1".into(),
        index: 8,
        item: item.clone(),
    });
    assert_eq!(asked(step(&mut m, 2.0, said)), []);
    let again = asked(step(&mut m, 3.0, Event::TakeUp));
    assert!(
        !again.contains(&Read::Conversation("s1".into())),
        "{again:?}"
    );
    assert_eq!(shown(&m).items.len(), 2);
    assert_eq!(shown(&m).items[1], item);
}

#[test]
fn one_that_ends_where_nobody_looks_is_told_as_ended_until_it_is_seen() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    run(&mut m, 0.0, sessions(1, 3), 0);
    run(&mut m, 0.0, Event::Open("s1".into()), 7);
    step(&mut m, 1.0, Event::Leave);
    step(&mut m, 1.0, upserted(1, SessionStatus::Running));
    step(&mut m, 2.0, upserted(1, SessionStatus::Idle));
    assert!(m.finished.contains("s1"), "open there, and nobody saw it");
    step(&mut m, 3.0, Event::TakeUp);
    assert!(!m.finished.contains("s1"));
}

#[test]
fn a_link_that_comes_back_to_one_not_in_use_reads_the_lists_then_and_the_rest_when_it_is_seen() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    run(&mut m, 0.0, Event::Open("s1".into()), 2);
    step(&mut m, 0.5, Event::Leave);
    for id in [1, 501, 2] {
        run(&mut m, 1.0, lost(id), 0);
    }
    assert_eq!(
        asked(step(&mut m, 2.0, up())),
        [Read::Sessions, Read::Projects]
    );
    assert_eq!(
        asked(step(&mut m, 3.0, Event::TakeUp)),
        [Read::Conversation("s1".into())]
    );
}

#[test]
fn picking_the_connection_in_use_does_nothing_unless_it_was_refused() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    assert!(step(&mut m, 1.0, Event::Connect(0)).is_empty());
    let refused = Link::Refused(moe_proto::client::Refusal::Token);
    run(&mut m, 1.0, Event::Link(refused), 0);
    let effects: Vec<_> = step(&mut m, 2.0, Event::Connect(0)).into_iter().collect();
    assert!(effects.contains(&Effect::Connect(0)), "{effects:?}");
}

#[test]
fn the_cards_come_after_the_list_and_a_change_moves_their_revision_only_when_it_is_one() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    let asks = |effects: Effects<Effect>| {
        effects.into_iter().any(|e| {
            matches!(
                e,
                Effect::Ask {
                    read: Read::Cards,
                    ..
                }
            )
        })
    };
    assert!(asks(step(&mut m, 0.0, sessions(1, 1))));
    run(&mut m, 0.0, Event::Again(Read::Cards), 2);
    let reply = fixture::answer(&Read::Cards.command(PAGE), fixture::Scenario::Ready).unwrap();
    let id = RequestId(2);
    run(&mut m, 0.0, arrived(Wire::Reply { id, reply }), 0);
    let mut card = fixture::cards().remove(0);
    let rev = m.cards_rev;
    let changed = |card: &moe_proto::CardView| arrived(Wire::CardChanged { card: card.clone() });
    run(&mut m, 0.0, changed(&card), 0);
    assert_eq!(m.cards_rev, rev);
    card.title = "Outro".into();
    run(&mut m, 0.0, changed(&card), 0);
    assert_eq!(m.cards_rev, rev + 1);
    assert_eq!(m.cards.shown().unwrap()[&card.id].title, "Outro");
}

#[test]
fn a_new_order_from_another_window_is_kept_under_a_write_on_its_way() {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    run(&mut m, 0.0, sessions(1, 9), 0);
    let first = |m: &Model| m.listed()[0].session_id.clone();
    let command = Command::MoveSession {
        session_id: "s1".into(),
        before: "s0".into(),
    };
    let sent = step(&mut m, 1.0, Event::Write(command));
    let write = sent
        .into_iter()
        .find_map(|e| match e {
            Effect::Write { write, .. } => Some(write),
            _ => None,
        })
        .unwrap();
    let id = RequestId(90);
    step(&mut m, 1.0, Event::Wrote { id, write });
    assert_eq!(first(&m), "s1", "at once");
    assert_eq!(m.sessions.load.shown().unwrap()[0].session_id, "s0");
    let mut renamed = fixture::session(1);
    renamed.title = "Outro".into();
    run(
        &mut m,
        1.0,
        arrived(Wire::SessionUpserted { session: renamed }),
        0,
    );
    assert_eq!(
        (first(&m), m.listed()[0].title.as_str()),
        ("s1".into(), "Outro")
    );
    let ack = Wire::Reply {
        id,
        reply: Reply::Ack,
    };
    run(&mut m, 1.0, arrived(ack), 0);
    assert!(m.pending.is_empty());
    assert_eq!(m.sessions.load.shown().unwrap()[0].session_id, "s1");
    // While the pointer is on it the notice stays; then it leaves by itself, and the clock is let go.
    step(&mut m, 1.0, Event::Hold(true));
    step(&mut m, 1.0 + 2.0 * UNDO_AFTER, Event::Tick);
    assert_eq!(m.notices.len(), 1);
    step(&mut m, 20.0, Event::Hold(false));
    step(&mut m, 20.0 + UNDO_AFTER, Event::Tick);
    assert!(m.notices.is_empty());
}

#[test]
fn what_is_said_of_a_write_has_words_in_both_languages() {
    use moe_i18n::{I18n, Lang};
    for lang in [Lang::PtBr, Lang::En] {
        let i = I18n::new(lang);
        for what in crate::writes::WHATS.iter().chain(crate::settings::WHATS) {
            for end in ["done", "failed", "doing"] {
                let id = format!("{what}-{end}");
                assert_ne!(i.t(&id), id, "{lang:?}");
            }
        }
    }
}
