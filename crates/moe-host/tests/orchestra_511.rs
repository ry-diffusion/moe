//! Card #511 (ADR 0051, 0052): the council, the consequences and the integrate run whole on the Host actor; the shell gets a `Done`, a
//! `Change::Done` and the snapshot. Integration tests: the store is the in-memory one (see `test_db.rs`), never the user's moe.db. A test
//! waits for the actor with `barrier` (a call that returns once every message before it ran) or for `Change::Done`, never with a sleep.

use futures::StreamExt as _;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{Change, Host};
use moe_host::orchestra::council::{Job, Subject};

fn new_card(project: &str, title: &str) -> i64 {
    moe_host::store::with("test: add card", |db| {
        db.add_card(&moe_db::NewCard {
            project: project.into(),
            title: title.into(),
            ..Default::default()
        })
    })
    .expect("card added")
}

fn barrier(h: &HostHandle) {
    h.test_read("barrier", |_| ()).expect("the actor answers");
}

fn events(card: i64) -> Vec<(String, String)> {
    moe_host::store::flush();
    moe_host::store::with("test: events", |db| db.events(card))
        .unwrap()
        .into_iter()
        .map(|e| (e.kind, e.text))
        .collect()
}

/// FSD on for `project` (it needs Autopilot) with a daily budget of `budget` tokens.
fn fsd_on(project: &str, budget: i64) {
    moe_host::store::set_setting("test: autopilot", &format!("autopilot:{project}"), "1");
    moe_host::store::set_setting("test: fsd", &format!("fsd:{project}"), "1");
    moe_host::store::set_setting(
        "test: budget",
        &format!("fsd_budget:{project}"),
        &budget.to_string(),
    );
}

// ---- council ----

/// The daily budget (ADR 0043) is checked on the actor before a council starts: past it the question stays with the user, nothing is
/// counted in flight, and the card's log says why.
#[test]
fn the_daily_council_budget_is_respected_on_the_actor() {
    let project = "/tmp/p-511-council-budget";
    fsd_on(project, 1_000);
    let id = new_card(project, "asks too much");
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    h.post(move |host| {
        host.council_consider(card, Subject::Escalation, "may I use a new crate?".into())
    });
    barrier(&h);
    assert_eq!(
        h.test_read("inflight", |host| host.council.inflight)
            .unwrap(),
        0,
        "no council was admitted"
    );
    assert!(
        events(id)
            .iter()
            .any(|(k, t)| k == "note" && t.contains("the daily council budget is spent")),
        "{:?}",
        events(id)
    );
}

/// Spend that landed today counts against the budget: the upsert adds, it never overwrites, so what was spent before stays spent.
#[test]
fn the_spend_of_today_adds_up_and_keeps_what_was_there() {
    let project = std::path::Path::new("/tmp/p-511-council-spent");
    moe_host::store::set_setting(
        "test: spent",
        &moe_host::orchestra::council::spent_key(project),
        "700",
    );
    moe_host::orchestra::council::add_spent(project, 300);
    moe_host::store::flush();
    assert_eq!(moe_host::orchestra::council::spent_today(project), 1_000);
}

fn approved_gate_job(card: moe_db::Card) -> Job {
    Job {
        subject: Subject::Gate,
        project: std::path::PathBuf::from(&card.project),
        card: Some(card),
        question: "start it?".into(),
        adrs: vec![],
    }
}

fn outcome(choice: char) -> moe_host::orchestra::council::Outcome {
    use moe_core::council::{Framing, Opt, Verdict};
    let opt = |letter, text: &str, conservative| Opt {
        letter,
        text: text.into(),
        conservative,
    };
    moe_host::orchestra::council::Outcome {
        framing: Framing {
            options: vec![opt('A', "wait", true), opt('B', "start", false)],
            guarded: false,
        },
        votes: vec![],
        verdict: Verdict {
            choice,
            basis: "majority",
            dissent: vec![],
        },
        tokens: 10,
    }
}

/// A council that ends lands as one actor message: it frees its slot, moves the approved card back to the inbox on the Host and parks the
/// move (and a board refresh) for the shell. The shell does not decide any of it.
#[test]
fn a_council_that_ends_moves_the_card_on_the_actor_and_parks_it_for_the_shell() {
    let project = "/tmp/p-511-council-end";
    let id = new_card(project, "held by the gate");
    let mut card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    card.lane = "needs_you".into();
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    let cached = card.clone();
    h.post(move |host| {
        host.put_card_in_cache(&cached);
        host.council.inflight = 1;
        host.council_done(approved_gate_job(card), Ok(outcome('B')));
    });
    let done = loop {
        let Some(Change::Done) = futures::executor::block_on(changes.next()) else {
            continue;
        };
        let done = h.test_read("take", Host::take_done).unwrap();
        if !done.card_moves.is_empty() {
            break done;
        }
    };
    assert_eq!(done.card_moves[0].card.lane, "inbox");
    assert!(done.board_dirty, "the board is re-read");
    assert_eq!(
        h.test_read("inflight", |host| host.council.inflight)
            .unwrap(),
        0
    );
    assert!(
        events(id).iter().any(|(k, _)| k == "decision"),
        "the acknowledgement is logged for the gate"
    );
}

/// A council that says no moves nothing: it is recorded and the card stays where the user left it.
#[test]
fn a_council_that_says_no_moves_nothing() {
    let project = "/tmp/p-511-council-no";
    let id = new_card(project, "held, stays held");
    let mut card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    card.lane = "needs_you".into();
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    let cached = card.clone();
    h.post(move |host| {
        host.put_card_in_cache(&cached);
        host.council.inflight = 1;
        host.council_done(approved_gate_job(card), Ok(outcome('A')));
    });
    barrier(&h);
    let done = h.test_read("take", Host::take_done).unwrap();
    assert!(done.card_moves.is_empty());
    assert_eq!(
        h.test_read("lane", move |host| host.cached_card(id).map(|c| c.lane))
            .unwrap()
            .as_deref(),
        Some("needs_you")
    );
}

// ---- consequences ----

fn store_report(c: &moe_db::Card, score: u8) {
    let mut r = moe_core::consequences::Report::default();
    r.axes[0].score = score;
    let (id, rev, json) = (
        c.id,
        moe_host::orchestra::consequences::spec_key(c),
        serde_json::to_string(&r).unwrap(),
    );
    moe_host::store::with("test: report", move |db| {
        db.set_consequences(id, "spec", &rev, &json)
    })
    .expect("stored");
    moe_host::store::flush();
}

/// The report holds a card of high friction until the user acknowledges it (ADR 0030): without `acknowledged` the card goes to `needs_you`
/// on the actor (the move is parked for the shell, no worker is started); with it, the gate lets the card start.
#[test]
fn the_consequences_report_holds_a_high_card_without_acknowledged() {
    let project = "/tmp/p-511-conseq-gate";
    let (held, free) = (
        new_card(project, "breaks everyone"),
        new_card(project, "breaks everyone too"),
    );
    let cards: Vec<_> = [held, free]
        .iter()
        .map(|id| moe_host::store::with("test: card", |db| db.card(*id)).unwrap())
        .collect();
    for c in &cards {
        store_report(c, moe_core::consequences::GATE_AT);
    }
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    let (c0, c1) = (cards[0].clone(), cards[1].clone());
    let (without, with) = h
        .test_call("gate", move |host| {
            host.put_card_in_cache(&c0);
            host.put_card_in_cache(&c1);
            (
                host.consequences_gate(&c0, false),
                host.consequences_gate(&c1, true),
            )
        })
        .unwrap();
    let reply = without
        .expect("a gate answer")
        .expect("held, not a failure");
    assert!(reply.contains("acknowledged=true"), "{reply}");
    assert_eq!(with, Ok(None), "acknowledged: the card starts");
    let done = h.test_read("take", Host::take_done).unwrap();
    assert_eq!(
        done.card_moves.len(),
        1,
        "only the unacknowledged card was held"
    );
    assert_eq!(
        (
            done.card_moves[0].card.id,
            done.card_moves[0].card.lane.as_str()
        ),
        (held, "needs_you")
    );
}

/// A card that goes on without its report tells the orchestrator once (card #512: the Host queues the notice for the coordinator itself).
#[test]
fn a_card_without_its_report_tells_the_orchestrator_once() {
    let project = "/tmp/p-511-conseq-unreported";
    let id = new_card(project, "no analysis");
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    // A coordinator that is mid-turn: the notice waits in its queue (where a test can read it) instead of going out.
    h.post(move |host| {
        let mut s = moe_host::session::Session::new(
            2,
            moe_acp::AgentKind::Claude,
            project.into(),
            moe_core::Level::default(),
        );
        s.role = "coordinator".into();
        s.key = "coord-512".into();
        s.running = true;
        host.sessions.push(s);
        host.proceed_unreported(&card, "spec", "the claude CLI was not found");
        host.proceed_unreported(&card, "spec", "the claude CLI was not found");
    });
    barrier(&h);
    let queue = h
        .test_read("queue", |host| {
            host.coord_queue.get(&2).cloned().unwrap_or_default()
        })
        .unwrap();
    assert_eq!(queue.len(), 1, "told once per card and kind");
    assert!(queue[0].contains(&format!("#{id}")));
}
