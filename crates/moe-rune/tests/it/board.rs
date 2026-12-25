//! The board of a project and the open card: what each lane has, what a card is read with, and that only what is in sight is drawn.

use moe_proto::client::Link;
use moe_proto::lanes::DONE_LANE_MAX;
use moe_proto::{CardView, Event as Wire, Lane};
use moe_rune::app::{State, Surface, app};
use moe_rune::bare::Bare;
use moe_rune::fixture::{Scenario, TestHost, board, window};
use moe_rune::load::Load;
use rune::{Env, Runtime};

const A: &str = "project-/exemplo/proj-a";
const FRAME: f64 = 1.0 / 60.0;

fn on_board(scenario: Scenario) -> (TestHost, Bare) {
    let host = TestHost::new(scenario);
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.at_row = Some(A.into());
    w.act("board-open");
    (host, w)
}

/// The cards of this lane, as they are drawn.
fn lane(w: &Bare, lane: Lane) -> Vec<i64> {
    let of = w.model.lanes.iter().find(|l| l.lane == lane);
    of.map(|l| l.cards.clone()).unwrap_or_default()
}

fn card(id: i64) -> CardView {
    let mut all = board::all(false).into_iter();
    all.find(|c| c.id == id).unwrap()
}

#[test]
fn the_board_takes_the_place_of_the_conversation_and_back_returns_to_it() {
    let host = TestHost::new(Scenario::Board);
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.send(moe_rune::model::Event::Open("s0".into()));
    w.act("board-open");
    assert_eq!(w.model.board.as_deref(), Some("/exemplo/proj-a"));
    assert_eq!(w.model.open, None);
    w.act("nav-back");
    assert_eq!(w.model.board, None);
    assert_eq!(w.model.open.as_deref(), Some("s0"));
}

#[test]
fn each_lane_has_the_cards_of_this_project_only_in_the_order_they_go() {
    let (_, w) = on_board(Scenario::Board);
    let lanes: Vec<_> = w.model.lanes.iter().map(|l| l.lane).collect();
    assert_eq!(lanes, Lane::ALL);
    assert_eq!(lane(&w, Lane::Inbox), [40, 41, 42], "as the line goes");
    // The members of a bundle are in its card, whatever lane they are in.
    assert_eq!(lane(&w, Lane::Building), [12, 50]);
    assert_eq!(lane(&w, Lane::Ready), [16]);
    assert_eq!(lane(&w, Lane::Done), [17], "no card of the other project");
}

#[test]
fn a_long_lane_says_how_many_it_has_and_keeps_only_the_newest() {
    let (_, w) = on_board(Scenario::BoardLong);
    let done = w.model.lanes.iter().find(|l| l.lane == Lane::Done).unwrap();
    assert_eq!((done.count, done.cards.len()), (401, DONE_LANE_MAX));
    assert_eq!(done.cards[0], 1_399);
}

#[test]
fn a_card_that_moves_elsewhere_moves_here() {
    let (host, mut w) = on_board(Scenario::Board);
    let mut moved = card(16);
    moved.lane = Lane::Done;
    host.emit(Wire::CardChanged { card: moved });
    w.turn();
    assert!(lane(&w, Lane::Ready).is_empty());
    assert_eq!(lane(&w, Lane::Done), [17, 16]);
}

#[test]
fn an_open_card_is_read_with_its_log_and_again_when_it_changes() {
    let (host, mut w) = on_board(Scenario::Board);
    w.board.at = Some(13);
    w.act("card-open");
    assert_eq!(w.surface, Some(Surface::Card(13)));
    let open = w.model.card.as_ref().unwrap();
    assert!(open.full.shown().is_some());
    let log = open.log.shown().unwrap();
    assert!(log.iter().any(|e| e.kind == "gate"));
    let mut other = card(13);
    other.title = "Outro nome".into();
    host.emit(Wire::CardChanged { card: other });
    w.turn();
    assert_eq!(w.model.card_of(13).unwrap().title, "Outro nome");
    // However it closes, it is forgotten.
    w.surface = None;
    w.turn();
    assert!(w.model.card.is_none());
}

#[test]
fn the_session_of_a_card_opens_from_the_card_and_closes_it() {
    let (_, mut w) = on_board(Scenario::Board);
    w.surface = Some(Surface::Card(12));
    w.turn();
    w.act("card-session");
    assert_eq!((w.surface, w.model.board.clone()), (None, None));
    assert_eq!(w.model.open.as_deref(), Some("s0"));
}

#[test]
fn what_did_not_come_is_asked_again_when_the_link_is_back() {
    let host = TestHost::new(Scenario::Board);
    host.link(Link::Absent);
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.send(moe_rune::model::Event::Board("/exemplo/proj-a".into()));
    assert!(w.model.lanes.iter().all(|l| l.cards.is_empty()));
    host.link(Link::Connected { head_seq: 1 });
    w.turn();
    w.wait(1.0);
    assert_eq!(lane(&w, Lane::Inbox), [40, 41, 42]);
    assert!(matches!(w.model.settings.load, Load::Ready(_)));
}

#[test]
fn of_hundreds_of_cards_only_the_ones_in_sight_are_drawn() {
    let host = TestHost::new(Scenario::BoardLong);
    let mut rt: Runtime<State> =
        app(window(vec![host.named("a")])).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    let run = |rt: &mut Runtime<State>, secs: f64| {
        for _ in 0..(secs / FRAME) as usize {
            rt.frame(FRAME);
        }
    };
    run(&mut rt, 0.5);
    rt.click("board-in-/exemplo/proj-a");
    run(&mut rt, 1.0);
    let all = rt.elements();
    let is = |k: &str| k.starts_with("card-at-1");
    let drawn = all.iter().filter(|e| e.key.as_deref().is_some_and(is));
    assert!((1..30).contains(&drawn.count()));
}
