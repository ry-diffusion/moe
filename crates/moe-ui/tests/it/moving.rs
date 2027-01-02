//! A conversation goes to another computer, as the window leads it (MOE-1610): every step in its order, and a fall at each of them.

use moe_proto::client::Link;
use moe_proto::{Command, ErrorCode, Event, MoveState, MoveWait, ProtoError, Reason, SecretText};
use moe_ui::app::{State, Surface, app};
use moe_ui::fixture::moving::{PACKAGE, Trouble};
use moe_ui::fixture::{Scenario, TestHost, window};
use moe_ui::moving::{self, Ended, Hold, How, Phase, Stop};
use rune::{Env, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const SHOP: &str = "/exemplo/proj-a";
const REPOSITORY: &str = "exemplo.test/ana/loja";
const GOES: &str = "um-s0";

/// The steps of one that goes, with who is asked for each. The pieces come in three.
const STEPS: [(&str, bool); 9] = [
    ("leave_move", true),
    ("lead_move", false),
    ("pack_move", true),
    ("put_move", false),
    ("read_move", true),
    ("receive_move", false),
    ("close_move", true),
    ("open_move", false),
    ("settle_move", true),
];

fn two() -> (TestHost, TestHost) {
    let host = |name| {
        let host = TestHost::new(Scenario::Ready).of(name).with_first(4);
        host.of_repository(SHOP, REPOSITORY).moves_as(name)
    };
    let (um, dois) = (host("um"), host("dois"));
    um.on_the_line(&[("d-1", "Dois")]);
    (um, dois)
}

fn open(um: &TestHost, dois: &TestHost) -> Runtime<State> {
    let mut state = window(vec![um.named("Um")]);
    let far = dois.clone();
    state.goes_through(Box::new(move |_| far.named("").connect));
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    run(&mut rt, 1.0);
    rt
}

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn up(host: &TestHost) {
    host.link(Link::Connected { head_seq: 1 });
}

/// As the person asks it: one whose question is off the screen is forgotten.
fn look(s: &mut State, from: usize, session: String, to: usize) {
    moving::look(s, from, session, to);
    s.surface = Some(Surface::MoveTo);
}

fn begin(rt: &mut Runtime<State>, from: usize, session: &str, to: usize) {
    look(&mut rt.state, from, session.into(), to);
    run(rt, 0.3);
    let before = rt.state.moving.before.as_ref().expect("it was asked");
    assert_eq!(before.how(), Some(How::Whole));
    // The one of both, of a conversation that is listed.
    let is = if session.contains("came") {
        "/exemplo/outro"
    } else {
        SHOP
    };
    assert_eq!(before.project.as_deref(), Some(is));
    assert!(moving::go(&mut rt.state, None));
}

/// The steps that arrived, without the lists and what only looks.
fn steps(host: &TestHost) -> Vec<&'static str> {
    let all = host.sent().into_iter().map(|c| c.kind());
    all.filter(|k| k.ends_with("_move")).collect()
}

fn count(host: &TestHost, kind: &str) -> usize {
    host.sent().iter().filter(|c| c.kind() == kind).count()
}

fn states(host: &TestHost) -> Vec<(bool, MoveState)> {
    host.moves().iter().map(|m| (m.out, m.state)).collect()
}

fn went(um: &TestHost, dois: &TestHost, rt: &Runtime<State>, why: &str) {
    assert!(rt.state.moving.trips.is_empty(), "{why}: {:?}", stop(rt));
    assert_eq!(states(um), [(true, MoveState::Settled)], "{why}");
    assert_eq!(states(dois), [(false, MoveState::Open)], "{why}");
    assert_eq!(moving::halves(&rt.state), [], "{why}");
}

fn stop(rt: &Runtime<State>) -> Option<Stop> {
    rt.state.moving.trips.first().and_then(|t| t.stop.clone())
}

fn no(code: ErrorCode, reason: Reason) -> Trouble {
    Trouble::Refuses(ProtoError::because(code, reason, "no"))
}

#[test]
fn one_goes_step_by_step_and_comes_back() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    assert_eq!(moving::places(&rt.state, 0, SHOP), [1]);
    begin(&mut rt, 0, GOES, 1);
    run(&mut rt, 1.0);
    went(&um, &dois, &rt, "it goes");
    let at_origin = [
        "ask_move",
        "leave_move",
        "pack_move",
        "read_move",
        "read_move",
        "read_move",
        "close_move",
        "settle_move",
    ];
    assert_eq!(steps(&um), at_origin);
    let there = [
        "look_move",
        "lead_move",
        "put_move",
        "put_move",
        "put_move",
        "put_move",
        "receive_move",
        "open_move",
    ];
    assert_eq!(steps(&dois), there);
    let key = dois.moves()[0].session_id.clone();
    let ended = Ended::Went {
        from: 0,
        session: GOES.into(),
        to: 1,
        there: key.clone(),
    };
    assert_eq!(std::mem::take(&mut rt.state.moving.ended), [ended]);
    assert!(rt.state.moving.before.is_none());
    run(&mut rt, 0.3);
    let moved = Hold::Moved {
        machine: Some(1),
        session: key.clone(),
    };
    assert_eq!(moving::hold(&rt.state, 0, GOES), Some(moved));
    assert_eq!(moving::hold(&rt.state, 1, &key), None);

    begin(&mut rt, 1, &key, 0);
    run(&mut rt, 1.0);
    assert!(rt.state.moving.trips.is_empty(), "{:?}", stop(&rt));
    let all = [(true, MoveState::Settled), (false, MoveState::Open)];
    assert_eq!(states(&um), all);
    let back = um.moves()[1].session_id.clone();
    assert_eq!(moving::hold(&rt.state, 0, &back), None);
    assert!(matches!(
        moving::hold(&rt.state, 1, &key),
        Some(Hold::Moved { machine: Some(0), session }) if session == back
    ));
}

#[test]
fn it_goes_on_by_itself_when_the_link_fell_at_any_step() {
    for (kind, of_origin) in STEPS {
        for trouble in [Trouble::FallsBefore, Trouble::FallsAfter] {
            let why = format!("{kind} {trouble:?}");
            let (um, dois) = two();
            let mut rt = open(&um, &dois);
            let host = if of_origin { &um } else { &dois };
            let never = kind == "leave_move" && matches!(trouble, Trouble::FallsBefore);
            host.trouble(kind, trouble);
            begin(&mut rt, 0, GOES, 1);
            run(&mut rt, 1.0);
            assert_eq!(stop(&rt), Some(Stop::Away), "{why}");
            assert!(moving::halves(&rt.state).is_empty(), "{why}: it is a trip");
            up(host);
            run(&mut rt, 6.0);
            if never {
                let before = rt.state.moving.before.as_ref();
                assert!(before.is_some_and(|b| b.refused.is_some()), "{why}");
                assert!(um.moves().is_empty() && rt.state.moving.trips.is_empty());
                continue;
            }
            went(&um, &dois, &rt, &why);
        }
    }
}

#[test]
fn another_run_of_the_window_ends_what_the_one_before_left() {
    for (kind, of_origin) in STEPS {
        for trouble in [Trouble::FallsBefore, Trouble::FallsAfter] {
            let why = format!("{kind} {trouble:?}");
            let (um, dois) = two();
            let mut rt = open(&um, &dois);
            let host = if of_origin { &um } else { &dois };
            host.trouble(kind, trouble);
            begin(&mut rt, 0, GOES, 1);
            run(&mut rt, 1.0);
            drop(rt);
            up(host);
            // The window that closed is gone from both.
            um.opens_again();
            dois.opens_again();
            let Some(row) = um.moves().pop() else {
                assert_eq!(kind, "leave_move", "{why}");
                continue;
            };
            let mut rt = open(&um, &dois);
            let halves = moving::halves(&rt.state);
            let open_there = dois.moves().iter().any(|m| m.state == MoveState::Open);
            if row.state == MoveState::Settled || open_there {
                assert!(halves.is_empty(), "{why}: nothing is missing");
                continue;
            }
            assert_eq!(halves.len(), 1, "{why}");
            assert!(halves[0].finish && !halves[0].led, "{why}");
            assert_eq!(halves[0].give_up, row.state != MoveState::Moved, "{why}");
            assert_eq!(steps(&um).iter().filter(|k| **k == "leave_move").count(), 1);
            assert!(moving::finish(&mut rt.state, &halves[0].id, false));
            run(&mut rt, 4.0);
            went(&um, &dois, &rt, &why);
        }
    }
}

#[test]
fn one_that_was_left_may_stay_until_the_origin_closed() {
    for (kind, of_origin) in &STEPS[1..6] {
        let (um, dois) = two();
        let mut rt = open(&um, &dois);
        let host = if *of_origin { &um } else { &dois };
        host.trouble(kind, Trouble::FallsAfter);
        begin(&mut rt, 0, GOES, 1);
        run(&mut rt, 1.0);
        drop(rt);
        up(host);
        um.opens_again();
        dois.opens_again();
        let mut rt = open(&um, &dois);
        let id = um.moves()[0].id.clone();
        assert!(moving::give_up(&mut rt.state, &id), "{kind}");
        run(&mut rt, 2.0);
        assert!(rt.state.moving.trips.is_empty(), "{kind}: {:?}", stop(&rt));
        assert_eq!(um.moves()[0].state, MoveState::Undone, "{kind}");
        assert!(dois.moves().iter().all(|m| m.state == MoveState::Undone));
        assert_eq!(count(&um, "close_move"), 0);
        assert_eq!(moving::hold(&rt.state, 0, GOES), None);
        assert_eq!(moving::halves(&rt.state), []);
    }
}

#[test]
fn a_person_changes_their_mind_while_it_goes() {
    for kind in ["leave_move", "read_move", "receive_move"] {
        let (um, dois) = two();
        dois.keeps_folder("/exemplo/ficou");
        let mut rt = open(&um, &dois);
        let host = if kind == "receive_move" { &dois } else { &um };
        host.trouble(kind, Trouble::Holds);
        begin(&mut rt, 0, GOES, 1);
        run(&mut rt, 0.5);
        let key = rt.state.moving.trips[0].key().to_string();
        assert!(rt.state.moving.trips[0].may_stay());
        assert!(moving::give_up(&mut rt.state, &key), "{kind}");
        assert_eq!(rt.state.moving.trips[0].phase(), Phase::GivingUp);
        host.release(false);
        run(&mut rt, 1.0);
        let stayed = Ended::Stayed {
            from: 0,
            session: GOES.into(),
            folder: Some("/exemplo/ficou".into()),
        };
        assert_eq!(rt.state.moving.ended, [stayed], "{kind}: {:?}", stop(&rt));
        assert_eq!(um.moves()[0].state, MoveState::Undone);
        assert_eq!(count(&um, "close_move"), 0);
    }
}

#[test]
fn it_is_too_late_once_the_origin_was_asked_to_close() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    um.trouble("close_move", Trouble::Holds);
    begin(&mut rt, 0, GOES, 1);
    run(&mut rt, 0.5);
    let id = rt.state.moving.trips[0].id.clone();
    assert_eq!(rt.state.moving.trips[0].phase(), Phase::Ending);
    assert!(!moving::give_up(&mut rt.state, &id));
    um.release(false);
    run(&mut rt, 1.0);
    went(&um, &dois, &rt, "too late");
}

#[test]
fn giving_up_needs_only_the_origin_and_tells_the_other_when_it_is_back() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    dois.trouble("receive_move", Trouble::FallsAfter);
    begin(&mut rt, 0, GOES, 1);
    run(&mut rt, 1.0);
    let id = rt.state.moving.trips[0].id.clone();
    assert!(moving::give_up(&mut rt.state, &id));
    run(&mut rt, 3.0);
    assert_eq!(um.moves()[0].state, MoveState::Undone);
    assert_eq!(moving::hold(&rt.state, 0, GOES), None, "it goes on here");
    assert_eq!(dois.moves()[0].state, MoveState::Waiting);
    assert_eq!(stop(&rt), Some(Stop::Away));
    up(&dois);
    run(&mut rt, 4.0);
    assert!(rt.state.moving.trips.is_empty(), "{:?}", stop(&rt));
    assert_eq!(dois.moves()[0].state, MoveState::Undone);
}

/// The second computer leaves the account in the middle of the way, with a step asked of it that it never answers.
fn without_the_second(from: usize) -> (TestHost, TestHost, Runtime<State>) {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    let (session, kind) = [(GOES, "put_move"), ("dois-s0", "read_move")][from];
    dois.trouble(kind, Trouble::Holds);
    begin(&mut rt, from, session, 1 - from);
    run(&mut rt, 1.0);
    assert_eq!(stop(&rt), None, "it waits for the answer");
    um.on_the_line(&[]);
    run(&mut rt, 25.0);
    assert_eq!(stop(&rt), Some(Stop::Away));
    // It does not say that it leads while it can do nothing.
    let was = count(&um, "lead_move");
    run(&mut rt, 45.0);
    assert_eq!(count(&um, "lead_move"), was);
    (um, dois, rt)
}

#[test]
fn a_destination_that_left_the_account_keeps_nobody_from_giving_up() {
    let (um, dois, mut rt) = without_the_second(0);
    let id = um.moves()[0].id.clone();
    assert!(moving::give_up(&mut rt.state, &id));
    run(&mut rt, 1.0);
    assert_eq!(um.moves()[0].state, MoveState::Undone);
    assert_eq!(moving::hold(&rt.state, 0, GOES), None, "it goes on here");
    // There is nobody to tell for now.
    assert_eq!(stop(&rt), Some(Stop::Away));
    um.on_the_line(&[("d-1", "Dois")]);
    run(&mut rt, 25.0);
    assert!(rt.state.moving.trips.is_empty(), "{:?}", stop(&rt));
    assert_eq!(
        count(&dois, "drop_move"),
        1,
        "it was told when it came back"
    );

    // And the person may put it away.
    let (_, _, mut rt) = without_the_second(0);
    let id = rt.state.moving.trips[0].id.clone();
    moving::leave(&mut rt.state, &id);
    assert!(rt.state.moving.trips.is_empty());
}

#[test]
fn a_computer_that_is_in_the_account_again_goes_on_under_its_new_number() {
    for from in [0, 1] {
        let (um, dois, mut rt) = without_the_second(from);
        um.on_the_line(&[("d-1", "Dois")]);
        run(&mut rt, 30.0);
        assert!(rt.state.moving.trips.is_empty(), "{from}: {:?}", stop(&rt));
        let (origin, other) = [(&um, &dois), (&dois, &um)][from];
        assert_eq!(states(origin), [(true, MoveState::Settled)], "{from}");
        assert_eq!(states(other), [(false, MoveState::Open)], "{from}");
        let Some(Ended::Went { from: a, to: b, .. }) = rt.state.moving.ended.pop() else {
            panic!("{from}: it stayed")
        };
        assert_eq!((a, b), [(0, 2), (2, 0)][from]);
    }
}

#[test]
fn one_that_may_be_leaving_is_not_said_to_have_stayed() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    um.trouble("leave_move", Trouble::FallsAfter);
    begin(&mut rt, 0, GOES, 1);
    run(&mut rt, 1.0);
    // The Host is still looking at whether it may go, and says so.
    for _ in 0..3 {
        um.trouble("list_moves", no(ErrorCode::Busy, Reason::MoveBusy));
    }
    up(&um);
    run(&mut rt, 3.0);
    assert_eq!(rt.state.moving.trips.len(), 1);
    let before = rt.state.moving.before.as_ref().unwrap();
    assert_eq!(before.refused, None, "nobody knows yet");
    run(&mut rt, 10.0);
    went(&um, &dois, &rt, "it was leaving");
}

#[test]
fn one_that_left_by_a_late_request_is_said_to_be_in_the_middle() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    um.trouble("leave_move", Trouble::FallsBefore);
    begin(&mut rt, 0, GOES, 1);
    run(&mut rt, 1.0);
    up(&um);
    run(&mut rt, 4.0);
    let refused = |rt: &Runtime<State>| {
        let before = rt.state.moving.before.as_ref();
        before.is_some_and(|b| b.refused.is_some())
    };
    assert!(refused(&rt));
    let sent = um.sent().into_iter();
    let asked = sent.rev().find(|c| matches!(c, Command::LeaveMove { .. }));
    um.leaves_late(&asked.unwrap());
    run(&mut rt, 1.0);
    assert!(!refused(&rt), "it did go");
    let halves = moving::halves(&rt.state);
    assert!(halves.len() == 1 && halves[0].finish && halves[0].give_up);
    assert!(moving::finish(&mut rt.state, &halves[0].id, false));
    run(&mut rt, 2.0);
    went(&um, &dois, &rt, "late");
}

#[test]
fn off_what_moved_stays_moved_and_nothing_else_goes() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    begin(&mut rt, 0, GOES, 1);
    run(&mut rt, 1.0);
    let key = dois.moves()[0].session_id.clone();
    um.moves_off(true);
    dois.moves_off(true);
    run(&mut rt, 0.5);
    drop(rt);
    // And for a window that opens with it off.
    let rt = open(&um, &dois);
    let moved = Hold::Moved {
        machine: Some(1),
        session: key,
    };
    assert_eq!(moving::hold(&rt.state, 0, GOES), Some(moved));
    assert!(moving::places(&rt.state, 0, SHOP).is_empty());
    assert!(moving::halves(&rt.state).is_empty());
}

#[test]
fn a_host_that_is_busy_is_asked_again_and_one_that_opened_again_is_led_again() {
    for (kind, of_origin) in &STEPS[1..8] {
        let (um, dois) = two();
        let mut rt = open(&um, &dois);
        let host = if *of_origin { &um } else { &dois };
        host.trouble(kind, no(ErrorCode::Busy, Reason::MoveBusy));
        let many = ProtoError::new(ErrorCode::RateLimited, "slow down");
        host.trouble(kind, Trouble::Refuses(many));
        begin(&mut rt, 0, GOES, 1);
        run(&mut rt, 1.0);
        assert_eq!(rt.state.moving.trips.len(), 1, "{kind}: it waits");
        host.opens_again();
        run(&mut rt, 12.0);
        went(&um, &dois, &rt, kind);
    }
}

#[test]
fn another_window_that_leads_is_not_disturbed() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    um.trouble("pack_move", no(ErrorCode::Conflict, Reason::MoveNoRoom));
    begin(&mut rt, 0, GOES, 1);
    run(&mut rt, 1.0);
    let id = rt.state.moving.trips[0].id.clone();
    assert!(matches!(stop(&rt), Some(Stop::Refused(e)) if e.reason == Some(Reason::MoveNoRoom)));
    // It let go of it, so that another may go on, and did not try by itself.
    let gone = |h: &TestHost| {
        let all = h.sent().into_iter();
        all.filter(|c| matches!(c, Command::LeadMove { on: false, .. }))
            .count()
    };
    assert_eq!((gone(&um), gone(&dois)), (1, 1));
    um.led_by_another(&id, true);
    dois.led_by_another(&id, true);
    run(&mut rt, 5.0);
    assert_eq!(count(&um, "pack_move"), 1);
    assert!(moving::finish(&mut rt.state, &id, false));
    run(&mut rt, 1.0);
    assert_eq!(stop(&rt), Some(Stop::Led));
    moving::leave(&mut rt.state, &id);
    let halves = moving::halves(&rt.state);
    assert!(halves.len() == 1 && halves[0].led);
    // It closed, and no Host tells it.
    um.leader_goes(&id);
    dois.leader_goes(&id);
    run(&mut rt, 22.0);
    assert!(!moving::halves(&rt.state)[0].led);
    assert!(moving::finish(&mut rt.state, &id, false));
    run(&mut rt, 1.0);
    went(&um, &dois, &rt, "the other went");
}

#[test]
fn a_device_that_only_reads_begins_nothing() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    let forbidden = ProtoError::new(ErrorCode::Forbidden, "only reads");
    um.trouble("leave_move", Trouble::Refuses(forbidden.clone()));
    begin(&mut rt, 0, GOES, 1);
    run(&mut rt, 1.0);
    assert!(rt.state.moving.trips.is_empty());
    let before = rt.state.moving.before.as_ref().unwrap();
    assert_eq!(before.refused, Some(forbidden));
    // Said again, it goes.
    assert!(moving::go(&mut rt.state, None));
    run(&mut rt, 1.0);
    went(&um, &dois, &rt, "the second time");
}

#[test]
fn who_leads_is_said_again_while_a_host_is_at_work() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    dois.trouble("receive_move", Trouble::Holds);
    begin(&mut rt, 0, GOES, 1);
    run(&mut rt, 1.0);
    assert_eq!(rt.state.moving.trips[0].phase(), Phase::Arriving);
    let was = (count(&um, "lead_move"), count(&dois, "lead_move"));
    run(&mut rt, 45.0);
    let is = (count(&um, "lead_move"), count(&dois, "lead_move"));
    assert_eq!((is.0 - was.0, is.1 - was.1), (2, 2));
    dois.release(false);
    run(&mut rt, 1.0);
    went(&um, &dois, &rt, "it took long");
}

#[test]
fn how_much_was_carried_is_told() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    begin(&mut rt, 0, GOES, 1);
    let mut seen = Vec::new();
    for _ in 0..200 {
        rt.frame(FRAME);
        let phase = rt.state.moving.trips.first().map(|t| t.phase());
        if phase.is_some() && phase != seen.last().copied().flatten() {
            seen.push(phase);
        }
    }
    let of = PACKAGE as u64;
    for done in [500, 1_000] {
        let some = Some(Phase::Carrying { done, of });
        assert!(seen.contains(&some), "{seen:?}");
    }
    went(&um, &dois, &rt, "told");
}

#[test]
fn off_there_is_nothing_to_show_and_nothing_is_asked_again() {
    let host = |name| {
        let host = TestHost::new(Scenario::Ready).of(name).with_first(4);
        host.of_repository(SHOP, REPOSITORY)
    };
    let (um, dois) = (host("um"), host("dois").moves_as("dois"));
    um.on_the_line(&[("d-1", "Dois")]);
    let mut rt = open(&um, &dois);
    run(&mut rt, 30.0);
    assert_eq!(count(&um, "list_moves"), 1);
    assert!(moving::places(&rt.state, 0, SHOP).is_empty());
    assert!(moving::places(&rt.state, 1, SHOP).is_empty());
    assert!(moving::halves(&rt.state).is_empty());
    assert_eq!(moving::hold(&rt.state, 0, GOES), None);
    // The switch was put on in another window.
    let um = um.moves_as("um");
    um.emit(Event::MovesChanged);
    run(&mut rt, 0.5);
    assert_eq!(moving::places(&rt.state, 0, SHOP), [1]);
}

#[test]
fn the_two_computers_say_how_it_would_go() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    let mut how = |um: &TestHost| {
        let _ = um;
        look(&mut rt.state, 0, GOES.into(), 1);
        run(&mut rt, 0.3);
        rt.state.moving.before.as_ref().unwrap().how()
    };
    assert_eq!(how(&um), Some(How::Whole));
    dois.says_of_moves(|_, look| look.account = Some(SecretText("ACCOUNT-rui".into())));
    assert_eq!(how(&um), Some(How::Asks { other: true }));
    dois.says_of_moves(|_, look| look.account = None);
    assert_eq!(how(&um), Some(How::Asks { other: false }));
    um.says_of_moves(|asked, _| asked.remembers = false);
    assert_eq!(how(&um), Some(How::NoFile));
    dois.says_of_moves(|_, look| look.engine = false);
    assert_eq!(how(&um), Some(How::NoEngine));
    dois.says_of_moves(|_, look| look.projects.clear());
    assert_eq!(how(&um), Some(How::NoProject));
    let looked = count(&dois, "look_move");
    um.says_of_moves(|asked, _| asked.waits = vec![MoveWait::Turn]);
    assert_eq!(how(&um), Some(How::Waits(vec![MoveWait::Turn])));
    assert_eq!(count(&dois, "look_move"), looked, "it does not go yet");
    assert!(!moving::go(&mut rt.state, None));
}

#[test]
fn what_it_carries_is_not_kept() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois);
    um.trouble("close_move", Trouble::Holds);
    begin(&mut rt, 0, GOES, 1);
    run(&mut rt, 0.5);
    let kept = format!("{:?}", rt.state.seen().pages);
    for secret in ["PACKAGE-", "RECEIPT-", "ACCOUNT-", "um-1"] {
        assert!(!kept.contains(secret), "{secret}");
    }
    let sent = format!("{:?}{:?}", um.sent(), dois.sent());
    for secret in ["PACKAGE-", "RECEIPT-", "ACCOUNT-"] {
        assert!(!sent.contains(secret), "{secret}");
    }
}
