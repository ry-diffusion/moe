//! The conversation while it goes on, in the model: no window. What is read stays where it is, and only what is needed is asked for.

use moe_core::tasks::Kind;
use moe_core::tasks::record::State as RunState;
use moe_core::tasks::view::TaskItem;
use moe_core::{Img, ToolStatus};

use super::tests::{arrived, asked, lost, run, up};
use super::*;
use crate::fixture;

const KEY: &str = "s0";

fn say(text: &str) -> Item {
    Item::Agent {
        text: text.into(),
        images: vec![],
    }
}

fn ask(text: &str) -> Item {
    Item::User {
        text: text.into(),
        images: vec![],
        files: vec![],
        at: 0,
        system: None,
    }
}

fn think(text: &str) -> Item {
    Item::Thought {
        text: text.into(),
        at: 0,
        ms: 0,
    }
}

fn tool(id: &str) -> Item {
    Item::Tool(fixture::tool(id, "read", "Read a.rs", ToolStatus::Done))
}

fn reply(id: u64, reply: impl Into<Reply>) -> Event {
    arrived(Wire::Reply {
        id: RequestId(id),
        reply: reply.into(),
    })
}

fn page(id: u64, base: usize, items: Vec<Item>) -> Event {
    let total = base + items.len();
    let items = (base..)
        .zip(items)
        .map(|(index, item)| moe_proto::IndexedItem { index, item });
    let items = items.collect();
    reply(
        id,
        TranscriptPage {
            items,
            total,
            has_more: base > 0,
            loaded: true,
            ..TranscriptPage::default()
        },
    )
}

fn new(index: usize, item: Item) -> Event {
    arrived(Wire::ItemAppended {
        session_id: KEY.into(),
        index,
        item,
    })
}

fn grown(index: usize, item: Item) -> Event {
    arrived(Wire::ItemUpdated {
        session_id: KEY.into(),
        index,
        item,
    })
}

fn status(status: SessionStatus) -> Event {
    arrived(Wire::StatusChanged {
        session_id: KEY.into(),
        status,
    })
}

/// A running session with these items, the first of them at `base`, on a Host that does not tell this device what waits for the agent: only the
/// tests of the queue ask for it.
fn open(base: usize, items: Vec<Item>) -> Model {
    let mut m = with_queue(base, items);
    m.queue = Load::Failed {
        error: refused(1, ProtoError::new(ErrorCode::Forbidden, "read only")),
        shown: None,
    };
    m.queue_at = None;
    m
}

fn with_queue(base: usize, items: Vec<Item>) -> Model {
    let mut m = Model::default();
    run(&mut m, 0.0, Event::Connect(0), 1);
    let sessions = vec![fixture::session(0)];
    run(
        &mut m,
        0.0,
        reply(
            1,
            SessionsReply {
                note: None,
                sessions,
            },
        ),
        9_000,
    );
    run(&mut m, 0.0, Event::Open(KEY.into()), 2);
    run(&mut m, 0.0, page(2, base, items), 0);
    assert!(m.running());
    m
}

fn talk(m: &Model) -> &Conversation {
    m.conversation().unwrap().1.load.shown().unwrap()
}

fn names(m: &Model) -> Vec<usize> {
    talk(m).rows().iter().map(|r| r.0).collect()
}

#[test]
fn finished_text_never_changes_while_live_text_arrives() {
    let mut m = open(
        40,
        vec![ask("a"), say("first"), tool("t1"), tool("t2"), say("x")],
    );
    let (rows, rev) = (talk(&m).rows().to_vec(), talk(&m).rev());
    let finished = talk(&m).items[..4].to_vec();
    assert_eq!(rows, [(40, 41), (41, 42), (42, 44), (44, 45)]);
    for n in 1..60 {
        run(&mut m, 1.0, grown(44, say(&"word ".repeat(n))), 0);
        assert_eq!(talk(&m).rows(), rows);
        assert_eq!(talk(&m).items[..4], finished);
    }
    // New rows only go at the end, and nothing drawn before is drawn again.
    run(&mut m, 2.0, new(45, tool("t3")), 0);
    run(&mut m, 2.0, new(46, tool("t4")), 0);
    run(&mut m, 2.0, new(47, think("so")), 0);
    assert_eq!(talk(&m).rows()[..4], rows);
    assert_eq!(names(&m), [40, 41, 42, 44, 45, 47]);
    assert_eq!(talk(&m).rev(), rev);
}

#[test]
fn an_older_page_goes_above_and_every_row_keeps_its_name() {
    let mut m = open(100, vec![ask("a"), say("b"), say("c")]);
    m.seen = 0..2;
    assert!(!m.wants(), "nobody is near the first row");
    m.near_top = true;
    assert!(m.wants());
    let read = Read::Older(KEY.into(), 100);
    run(&mut m, 1.0, Event::Tick, 50);
    assert_eq!(asked(step(&mut m, 1.0, Event::Tick)), [], "once");
    let before = names(&m);
    run(&mut m, 1.0, page(50, 98, vec![ask("y"), say("z")]), 0);
    let now = names(&m);
    assert_eq!(now, [98, 99, 100, 101]);
    assert!(before.iter().all(|r| now.contains(r)), "{before:?} {now:?}");
    // The next one fails: it is not asked for in a loop, but when the person says so.
    run(&mut m, 2.0, Event::Tick, 60);
    let no = Wire::Error {
        id: Some(RequestId(60)),
        error: ProtoError::new(ErrorCode::Internal, "no"),
    };
    run(&mut m, 2.0, arrived(no), 0);
    assert_eq!(asked(step(&mut m, 3.0, Event::Tick)), []);
    assert!(!m.wants());
    let read = match read {
        Read::Older(key, _) => Read::Older(key, 98),
        other => other,
    };
    assert_eq!(asked(step(&mut m, 4.0, Event::Again(read.clone()))), [read]);
}

#[test]
fn a_row_whose_start_is_not_here_waits_for_it() {
    // The page starts in the middle of a group of tools.
    let mut m = open(10, vec![tool("t2"), tool("t3"), say("b"), ask("c")]);
    assert_eq!(names(&m), [12, 13]);
    m.near_top = true;
    run(&mut m, 1.0, Event::Tick, 50);
    run(&mut m, 1.0, page(50, 8, vec![ask("a"), tool("t1")]), 0);
    assert_eq!(talk(&m).rows(), [(8, 9), (9, 12), (12, 13), (13, 14)]);
}

#[test]
fn after_a_reconnection_who_was_reading_finds_the_same_rows() {
    let mut m = open(100, vec![ask("a"), say("b"), say("half")]);
    m.near_top = true;
    run(&mut m, 1.0, Event::Tick, 50);
    run(&mut m, 1.0, page(50, 98, vec![ask("y"), say("z")]), 0);
    let before = names(&m);
    run(
        &mut m,
        2.0,
        Event::Again(Read::Conversation(KEY.into())),
        60,
    );
    run(&mut m, 2.0, lost(60), 0);
    assert_eq!(
        names(&m),
        before,
        "what was here stays while the link is down"
    );
    run(&mut m, 3.0, up(), 70);
    // The page read now starts later than what is held, and its first item ended meanwhile.
    run(
        &mut m,
        3.0,
        page(70, 101, vec![say("b"), say("half and whole"), ask("d")]),
        0,
    );
    assert_eq!(names(&m), [98, 99, 100, 101, 103]);
    assert_eq!(talk(&m).items[4], say("half and whole"));
    // The Host wrote the transcript again: what was held is not it any more.
    let reset = Wire::TranscriptReset {
        session_id: KEY.into(),
        total: 1,
    };
    run(&mut m, 4.0, arrived(reset), 80);
    run(&mut m, 4.0, page(80, 101, vec![ask("new")]), 0);
    assert_eq!(names(&m), [101]);
}

#[test]
fn a_thought_that_is_being_read_does_not_close_when_it_ends() {
    for (at_end, stays) in [(false, true), (true, false)] {
        let mut m = open(0, vec![ask("a"), think("one")]);
        let is_open = |m: &Model| m.is_open(Mark::Item(1), talk(m).items.get(1));
        assert!(is_open(&m), "open while it is written");
        m.at_end = at_end;
        run(&mut m, 1.0, new(2, say("so")), 0);
        assert_eq!(is_open(&m), stays, "at_end: {at_end}");
        run(&mut m, 1.0, Event::Mark(Mark::Item(1)), 0);
        assert_eq!(is_open(&m), !stays);
    }
    // Closed by the person while it was written, it stays closed.
    let mut m = open(0, vec![ask("a"), think("one")]);
    m.at_end = false;
    run(&mut m, 1.0, Event::Mark(Mark::Item(1)), 0);
    run(&mut m, 1.0, status(SessionStatus::Idle), 0);
    assert!(!m.is_open(Mark::Item(1), talk(&m).items.get(1)));
}

#[test]
fn a_step_that_was_open_stays_open_when_another_joins_it() {
    let mut m = open(0, vec![ask("a"), tool("t1")]);
    run(&mut m, 1.0, Event::Mark(Mark::Item(1)), 0);
    run(&mut m, 1.0, new(2, tool("t2")), 0);
    assert!(m.is_open(Mark::Group(1), None) && m.is_open(Mark::Item(1), None));
}

/// MOE-1504: with the scripts, each has a row, the steps it took have none, and what came before or comes later obeys too.
#[test]
fn a_script_takes_the_place_of_its_steps() {
    let script = |id: &str| {
        Item::Tool(moe_core::Tool {
            name: Some("script".into()),
            ..fixture::tool(id, "execute", "Ler", ToolStatus::Done)
        })
    };
    let items = vec![
        ask("a"),
        script("s1"),
        tool("s1/1"),
        tool("s1/2"),
        script("s2"),
        tool("s2/1"),
        say("b"),
        tool("t"),
        tool("u"),
    ];
    let mut m = open(0, items);
    assert_eq!(names(&m), [0, 1, 6, 7]);
    run(&mut m, 1.0, Event::View(TranscriptView::Scripts), 0);
    assert_eq!(names(&m), [0, 1, 4, 6, 7], "what is of no script stays");
    run(&mut m, 1.0, new(9, script("s3")), 0);
    run(&mut m, 1.0, new(10, tool("s3/1")), 0);
    run(&mut m, 1.0, new(11, tool("v")), 0);
    assert_eq!(names(&m), [0, 1, 4, 6, 7, 9, 11]);
    run(&mut m, 1.0, Event::View(TranscriptView::Normal), 0);
    assert_eq!(names(&m), [0, 1, 6, 7]);
}

#[test]
fn a_picture_is_asked_for_once_and_only_near_the_screen() {
    let with = |bytes: &[u8]| {
        let mut t = fixture::tool("t", "read", "Read a.png", ToolStatus::Done);
        t.images = vec![Img::new("image/png", bytes.to_vec())];
        Item::Tool(t)
    };
    let here = Img::new("image/png", b"here".to_vec());
    let mut items = vec![with(b"here"), ask("a")];
    items.extend((0..40).map(|n| ask(&n.to_string())));
    items.push(with(b"far"));
    let mut m = open(0, items);
    m.seen = 0..3;
    assert!(m.wants());
    let effects: Vec<_> = step(&mut m, 1.0, Event::Tick).into_iter().collect();
    let picture = Picture::of(&here);
    assert_eq!(
        effects,
        [Effect::Decode(picture, here)],
        "it came with its item"
    );
    assert!(!m.wants());
    assert!(step(&mut m, 1.0, Event::Tick).is_empty());
    m.seen = 38..43;
    assert!(m.wants());
}

fn task(state: RunState) -> TasksReply {
    let task = TaskItem {
        id: "r1".into(),
        label: "nextest".into(),
        args: String::new(),
        kind: Kind::Test,
        state,
        why: None,
        progress: None,
        secs: 3,
        ended_ago: None,
        session: None,
        card: None,
        host: None,
        slot: None,
        moe: false,
        log: None,
        result: None,
        errors: vec![],
    };
    TasksReply {
        mine: vec![task],
        ..TasksReply::default()
    }
}

#[test]
fn the_runs_are_asked_for_only_while_one_goes_on() {
    let call = || Item::Tool(fixture::run("r1"));
    let mut m = open(0, vec![ask("a"), call()]);
    let read = Read::Tasks(KEY.into());
    run(&mut m, 1.0, Event::Tick, 50);
    assert!(m.tasks.waiting_for().is_some());
    run(&mut m, 1.0, reply(50, task(RunState::Running)), 0);
    assert_eq!(asked(step(&mut m, 1.0, Event::Tick)), [], "not at once");
    assert!(m.due().is_some_and(|at| at <= 1.0 + TASKS_AFTER));
    assert_eq!(asked(step(&mut m, 1.0 + TASKS_AFTER, Event::Tick)), [read]);
    let mut m = open(0, vec![ask("a"), call()]);
    run(&mut m, 1.0, Event::Tick, 50);
    run(&mut m, 1.0, reply(50, task(RunState::Done)), 0);
    assert_eq!(asked(step(&mut m, 60.0, Event::Tick)), [], "it ended");
    // The conversation tells the end: there is nothing to ask.
    let mut m = open(0, vec![ask("a"), call(), fixture::run_ended("r1")]);
    assert_eq!(asked(step(&mut m, 1.0, Event::Tick)), []);
}

#[test]
fn the_word_for_thinking_changes_only_while_nothing_else_moves() {
    let mut m = open(0, vec![ask("a")]);
    assert!(m.works_in_silence());
    run(&mut m, 1.0, Event::Tick, 0);
    assert_eq!((m.verb, m.verb_at), (0, Some(1.0 + VERB_AFTER)));
    run(&mut m, 1.0 + VERB_AFTER, Event::Tick, 0);
    assert_eq!(m.verb, 1);
    run(&mut m, 9.0, new(1, say("so")), 0);
    run(&mut m, 9.0, Event::Tick, 0);
    assert!(!m.works_in_silence());
    assert_eq!((m.verb, m.verb_at), (0, None));
}

#[test]
fn an_agent_that_starts_says_so_and_nothing_already_said_is_live() {
    let mut m = open(0, vec![ask("a"), think("hm")]);
    run(&mut m, 1.0, status(SessionStatus::Connecting), 0);
    assert!(m.here().unwrap().starts() && !m.works_in_silence() && !m.running());
    assert!(!m.here().unwrap().is_thinking(1));
    run(&mut m, 1.0, new(2, say("so")), 0);
    assert!(
        m.here().unwrap().starts(),
        "an answer from before does not say it"
    );
    run(&mut m, 2.0, status(SessionStatus::Running), 0);
    assert!(!m.here().unwrap().starts());

    let mut m = open(0, Vec::new());
    run(&mut m, 1.0, status(SessionStatus::Connecting), 0);
    assert!(m.here().unwrap().starts());
    run(&mut m, 1.0, status(SessionStatus::Closed), 0);
    assert!(!m.here().unwrap().starts());
}

#[test]
fn another_conversation_takes_nothing_of_the_one_before() {
    let mut m = open(0, vec![ask("a"), Item::Tool(fixture::run("r1"))]);
    (m.seen, m.near_top, m.at_end) = (0..2, true, false);
    run(&mut m, 1.0, Event::Tick, 50);
    run(&mut m, 1.0, Event::Open("s1".into()), 60);
    assert!(m.tasks.is_idle() && m.pictures.is_empty());
    assert_eq!((m.seen.clone(), m.near_top, m.at_end), (0..0, false, true));
    run(&mut m, 2.0, reply(50, task(RunState::Running)), 0);
    assert!(
        m.tasks.shown().is_none(),
        "a late answer is not for this one"
    );
}

fn queue(ids: &[u64]) -> Composer {
    let one = |id: &u64| QueuedMessage {
        id: *id,
        text: format!("m{id}"),
        images: 0,
        files: 0,
        // The last one is Moe's own.
        system: (*id == 9).then(|| "note".into()),
        steering: false,
        changing: false,
        pictures: Vec::new(),
    };
    Composer {
        agent: "claude".into(),
        account: None,
        model: None,
        effort: None,
        perm_mode: "default".into(),
        perm_modes: vec![],
        unstarted: false,
        engines: vec![],
        commands: vec![],
        suggestion: None,
        asleep_until: None,
        queued: ids.iter().map(one).collect(),
        watches: vec![],
        branch: None,
        context: None,
        script: None,
    }
}

fn waits(m: &Model) -> Vec<u64> {
    let all = m.queue.shown().map_or(&[][..], Vec::as_slice);
    all.iter().map(|m| m.id).collect()
}

#[test]
fn what_waits_for_the_agent_is_read_again_only_while_there_may_be_some() {
    let read = || Read::Queue(KEY.into());
    let mut m = with_queue(0, vec![ask("a"), say("b")]);
    run(&mut m, 1.0, Event::Tick, 50);
    assert!(m.queue.waiting_for().is_some());
    run(&mut m, 1.0, reply(50, queue(&[7, 9])), 0);
    assert_eq!(waits(&m), [7], "what Moe wrote is not the person's");
    assert_eq!(asked(step(&mut m, 1.5, Event::Tick)), []);
    assert_eq!(
        asked(step(&mut m, 1.0 + QUEUE_AFTER, Event::Tick)),
        [read()]
    );
    // Nothing waits: only a change of the session asks again.
    let mut m = with_queue(0, vec![ask("a"), say("b")]);
    run(&mut m, 1.0, Event::Tick, 50);
    run(&mut m, 1.0, reply(50, queue(&[])), 0);
    assert_eq!(
        (m.queue_at, asked(step(&mut m, 60.0, Event::Tick))),
        (None, vec![])
    );
    run(&mut m, 61.0, grown(1, say("bc")), 0);
    assert_eq!(
        asked(step(&mut m, 61.0, Event::Tick)),
        [],
        "words that grow change nothing of it"
    );
    run(&mut m, 62.0, status(SessionStatus::Idle), 0);
    assert_eq!(asked(step(&mut m, 62.0, Event::Tick)), [read()]);
}

#[test]
fn a_host_that_keeps_its_queue_to_itself_is_asked_once() {
    let mut m = with_queue(0, vec![ask("a"), say("b")]);
    run(&mut m, 1.0, Event::Tick, 50);
    let error = ProtoError::new(ErrorCode::Forbidden, "read only");
    let no = Wire::Error {
        id: Some(RequestId(50)),
        error,
    };
    run(&mut m, 1.0, arrived(no), 0);
    run(&mut m, 2.0, new(2, ask("c")), 0);
    assert_eq!(
        (waits(&m), asked(step(&mut m, 9.0, Event::Tick))),
        (vec![], vec![])
    );
}

#[test]
fn what_is_done_to_a_message_that_waits_is_seen_and_then_read_again() {
    let mut m = with_queue(0, vec![ask("a"), say("b")]);
    run(&mut m, 1.0, Event::Tick, 50);
    run(&mut m, 1.0, reply(50, queue(&[7, 8])), 0);
    let command = Command::ActOnQueued {
        session_id: KEY.into(),
        message: 7,
        action: moe_proto::QueuedAction::Remove,
    };
    let effects = step(&mut m, 1.1, Event::Write(command));
    let write = effects.into_iter().find_map(|e| match e {
        Effect::Write { write, .. } => Some(write),
        _ => None,
    });
    let write = write.expect("it leaves");
    assert!(m.acting_on(7) && !m.acting_on(8));
    let id = RequestId(70);
    step(&mut m, 1.1, Event::Wrote { id, write });
    run(&mut m, 1.2, reply(70, Reply::Ack), 0);
    assert!(!m.acting_on(7));
    run(&mut m, 1.2, Event::Tick, 80);
    run(&mut m, 1.3, reply(80, queue(&[8])), 0);
    assert_eq!(waits(&m), [8]);
}

/// The agent of a session with messages, in a turn that started this long ago. `None` is a Host that does not tell.
fn in_turn(m: &mut Model, ago: Option<i64>) {
    let mut s = fixture::session(0);
    let place = s.place.get_or_insert_default();
    place.turn_started = ago.map(|secs| crate::tree::unix_now() - secs);
    place.last_activity = ago.and(place.last_activity);
    run(m, 0.0, arrived(Wire::SessionUpserted { session: s }), 0);
}

#[test]
fn the_time_of_a_turn_is_right_for_who_comes_in_the_middle_and_moves_by_itself() {
    let steps = || vec![ask("a"), tool("t1"), tool("t2")];
    let mut m = open(0, steps());
    in_turn(&mut m, Some(3_600));
    let secs = m.turn_secs().unwrap();
    assert!((3_600..3_610).contains(&secs), "{secs}");
    run(&mut m, 1.0, Event::Tick, 0);
    assert_eq!(m.turn_at, Some(2.0), "it says seconds");
    assert!(m.due().is_some_and(|at| at <= 2.0));

    let next = |m: &mut Model, now| step(m, now, Event::Tick).into_iter().collect::<Vec<_>>();
    assert_eq!(next(&mut m, 2.0), [Effect::Redraw]);

    // Nothing is said in the first minute, and nothing is drawn again for it.
    let mut m = open(0, steps());
    in_turn(&mut m, Some(5));
    assert!(m.turn_secs().unwrap() < TURN_SAID);
    run(&mut m, 1.0, Event::Tick, 0);
    assert_eq!(next(&mut m, 2.0), []);

    // The clock of the Host is ahead.
    in_turn(&mut m, Some(-90));
    assert_eq!(m.turn_secs(), Some(0));

    // A turn that ended has no time, and an older Host tells none.
    in_turn(&mut m, None);
    assert_eq!(m.turn_secs(), None);
    in_turn(&mut m, Some(3_600));
    run(&mut m, 2.0, status(SessionStatus::Idle), 0);
    run(&mut m, 2.0, Event::Tick, 0);
    assert_eq!((m.turn_secs(), m.turn_at), (None, None));
}

#[test]
fn the_time_of_a_turn_is_beside_what_says_that_the_agent_thinks_or_starts() {
    let one = |status| {
        let step = fixture::tool("t1", "read", "Read a.rs", status);
        vec![ask("a"), Item::Tool(step)]
    };
    let long = |items| {
        let mut m = open(0, items);
        in_turn(&mut m, Some(3_600));
        m
    };
    let asked = || vec![ask("a")];
    for items in [asked(), one(ToolStatus::Done), vec![ask("a"), think("")]] {
        let mut m = long(items);
        assert!(m.works_in_silence() && m.turn_said().is_some());
        run(&mut m, 1.0, Event::Tick, 0);
        assert_eq!(m.turn_at, Some(1.0 + TURN_AFTER));
        // Its first minute, and an older Host.
        in_turn(&mut m, Some(5));
        assert!(m.turn_secs().is_some() && m.turn_said().is_none());
        in_turn(&mut m, None);
        assert_eq!(m.turn_secs(), None);
    }
    for items in [asked(), Vec::new()] {
        let mut m = long(items);
        run(&mut m, 1.0, status(SessionStatus::Connecting), 0);
        assert!(m.here().unwrap().starts() && m.turn_said().is_some());
    }
    // What moves says it by itself: a step that runs alone, and an answer being written.
    for items in [one(ToolStatus::Running), vec![ask("a"), say("so")]] {
        assert_eq!(long(items).turn_secs(), None);
    }
}

fn made() -> moe_core::Artifact {
    moe_core::Artifact {
        id: "plano".into(),
        kind: "markdown".into(),
        title: "Plano".into(),
        content: "# Plano".into(),
        version: 1,
    }
}

fn shown(a: &moe_core::Artifact) -> Item {
    Item::Artifact {
        id: a.id.clone(),
        version: a.version,
        plan: None,
    }
}

fn details_asked(effects: Effects<Effect>) -> Vec<(usize, rune::machine::Attempt)> {
    let all = effects.into_iter();
    all.filter_map(|e| match e {
        Effect::Ask {
            read: Read::Details(key, at),
            attempt,
        } => {
            assert_eq!(key, KEY);
            Some((at, attempt))
        }
        _ => None,
    })
    .collect()
}

fn answered(m: &mut Model, at: usize, attempt: rune::machine::Attempt, page: TranscriptPage) {
    let read = Read::Details(KEY.into(), at);
    let id = RequestId(7_000);
    run(m, 1.0, Event::Sent { id, read, attempt }, 0);
    run(m, 1.0, reply(7_000, page), 0);
}

#[test]
fn what_no_event_brings_is_asked_for_once_when_its_item_comes() {
    let mut m = open(0, vec![ask("a")]);
    let asked = details_asked(step(&mut m, 1.0, new(1, shown(&made()))));
    let [(1, attempt)] = asked[..] else {
        panic!("{asked:?}")
    };
    assert_eq!(talk(&m).artifact("plano", 1), None);
    let page = TranscriptPage {
        items: vec![moe_proto::IndexedItem {
            index: 1,
            item: shown(&made()),
        }],
        total: 2,
        has_more: true,
        loaded: true,
        artifacts: vec![made()],
        ..TranscriptPage::default()
    };
    let before = talk(&m).items.clone();
    answered(&mut m, 1, attempt, page);
    assert_eq!(talk(&m).artifact("plano", 1), Some(&made()));
    assert_eq!(talk(&m).items, before, "only what is said of it is taken");
    let again = step(&mut m, 2.0, grown(1, shown(&made())));
    assert!(details_asked(again).is_empty());

    // A picture: once, also when the Host does not know its size.
    let seen = |text: &str| Item::Agent {
        text: text.into(),
        images: vec![Img::new("image/png", b"new".to_vec())],
    };
    assert_eq!(details_asked(step(&mut m, 3.0, new(2, seen("a")))).len(), 1);
    assert!(details_asked(step(&mut m, 3.0, grown(2, seen("ab")))).is_empty());
    assert!(details_asked(step(&mut m, 3.0, new(3, say("so")))).is_empty());
}

#[test]
fn what_is_said_of_an_item_stays_when_other_pages_come() {
    let of = |base: usize, items: Vec<Item>, artifacts: Vec<_>, checkpoints: Vec<usize>| {
        let sizes = [(format!("p{base}"), (30, 20))];
        Conversation::of_page(TranscriptPage {
            items: (base..)
                .zip(items)
                .map(|(index, item)| moe_proto::IndexedItem { index, item })
                .collect(),
            artifacts,
            checkpoints,
            image_sizes: sizes.into(),
            ..TranscriptPage::default()
        })
    };
    let newest = || of(2, vec![ask("b"), shown(&made())], vec![made()], vec![]);
    let mut c = newest();
    assert!(c.put_older(of(0, vec![ask("a"), say("so")], vec![], vec![0])));
    let c = c.renewed(newest());
    assert_eq!(c.artifact("plano", 1), Some(&made()));
    assert_eq!(c.artifact("plano", 2), None);
    let copies = [0, 1, 2].map(|at| c.copy_at(at));
    assert_eq!(copies, [Some(true), None, Some(false)]);
    for sha in ["p0", "p2"] {
        assert_eq!(c.size_of(&Picture::Content(sha.into())), Some([30, 20]));
    }
    assert_eq!(c.size_of(&Picture::Content("other".into())), None);
}

#[test]
fn whether_the_files_can_go_back_is_what_the_host_says_last() {
    let mut m = open(0, vec![ask("a")]);
    in_turn(&mut m, Some(5));
    assert_eq!(m.copy_at(0), FilesCopy::Missing);
    let asked = details_asked(step(&mut m, 1.0, Event::Copy(0)));
    let [(0, attempt)] = asked[..] else {
        panic!("{asked:?}")
    };
    let page = TranscriptPage {
        items: vec![moe_proto::IndexedItem {
            index: 0,
            item: ask("a"),
        }],
        total: 1,
        loaded: true,
        checkpoints: vec![0],
        ..TranscriptPage::default()
    };
    answered(&mut m, 0, attempt, page);
    assert_eq!(m.copy_at(0), FilesCopy::Kept);
    // One that has just come was not told of yet.
    run(&mut m, 2.0, new(1, ask("b")), 0);
    assert_eq!(m.copy_at(1), FilesCopy::Asked);
    in_turn(&mut m, None);
    assert_eq!(m.copy_at(0), FilesCopy::Untold);
}

#[test]
fn the_end_of_a_run_whose_card_is_here_has_no_row_of_its_own() {
    use crate::fixture::kinds::{run as call, run_ended};
    let mut m = with_queue(0, vec![ask("a"), Item::Tool(call("r1")), say("b")]);
    let rows = |m: &Model| {
        m.conversation()
            .unwrap()
            .1
            .load
            .shown()
            .unwrap()
            .rows()
            .len()
    };
    assert_eq!(rows(&m), 3);
    run(&mut m, 1.0, new(3, run_ended("r1")), 0);
    assert_eq!(rows(&m), 3, "its card says it");
    run(&mut m, 2.0, new(4, run_ended("r2")), 0);
    assert_eq!(rows(&m), 4, "nothing else says it");
    run(&mut m, 3.0, new(5, say("c")), 0);
    assert_eq!(rows(&m), 5);
}
