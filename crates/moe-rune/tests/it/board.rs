//! The board of a project and the open card: what each lane has, what a card is read with, and that only what is in sight is drawn.

use moe_proto::client::Link;
use moe_proto::lanes::DONE_LANE_MAX;
use moe_proto::{CardView, Command, Event as Wire, Lane};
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

const HOUR: f64 = 3_600.0;

fn at(w: &mut Bare, id: i64, action: &str) {
    w.board.at = Some(id);
    w.act(action);
}

fn wrote(host: &TestHost) -> Command {
    host.wrote().pop().expect("nothing was sent")
}

#[test]
fn a_card_starts_waits_in_line_or_is_held_and_each_end_is_told() {
    let (host, mut w) = on_board(Scenario::Board);
    at(&mut w, 41, "card-start");
    assert_eq!(wrote(&host), Command::StartCard { card: 41 });
    assert_eq!(lane(&w, Lane::Building), [12, 41, 50]);
    w.wait(HOUR);
    // This one's consequences are high, so it waits for the person.
    at(&mut w, 14, "card-start");
    assert_eq!(w.told("espera você aceitar"), 1);
    at(&mut w, 42, "card-last");
    assert_eq!(
        wrote(&host),
        Command::QueueCard {
            card: 42,
            position: None
        }
    );
    assert_eq!(lane(&w, Lane::Inbox), [40, 42]);
    at(&mut w, 42, "card-next");
    assert_eq!(lane(&w, Lane::Inbox), [42, 40]);
    w.act("undo");
    assert_eq!(lane(&w, Lane::Inbox), [40, 42], "where it was in line");
}

#[test]
fn accepting_stopping_and_integrating_ask_first_and_go_back_to_the_open_card() {
    let cases = [
        (14, "card-accept", Surface::CardAccept, Lane::Inbox),
        (12, "card-stop", Surface::CardStop, Lane::Inbox),
        (
            16,
            "card-integrate",
            Surface::CardIntegrate,
            Lane::Validating,
        ),
    ];
    for (id, action, question, ends) in cases {
        let (host, mut w) = on_board(Scenario::Board);
        w.surface = Some(Surface::Card(id));
        w.turn();
        w.act(action);
        assert_eq!(w.surface, Some(question), "{action}");
        assert!(host.wrote().is_empty(), "{action} was done with no answer");
        w.yes();
        assert_eq!(w.surface, Some(Surface::Card(id)), "{action}");
        assert_eq!(host.wrote().len(), 1);
        assert_eq!(w.model.card_of(id).unwrap().lane, ends, "{action}");
    }
}

#[test]
fn a_move_is_seen_at_once_undone_and_asks_only_when_a_worker_stops() {
    let (host, mut w) = on_board(Scenario::Board);
    w.surface = Some(Surface::Card(41));
    w.turn();
    w.go(Lane::Paused);
    assert_eq!(lane(&w, Lane::Paused), [15, 41]);
    w.act("undo");
    assert_eq!(lane(&w, Lane::Paused), [15]);
    let before = host.wrote().len();
    w.surface = Some(Surface::Card(12));
    w.turn();
    w.go(Lane::Paused);
    assert_eq!(w.surface, Some(Surface::CardStop));
    assert_eq!(host.wrote().len(), before);
    w.yes();
    let c = w.model.card_of(12).unwrap();
    assert_eq!((c.lane, c.worker.as_deref()), (Lane::Paused, None));
}

#[test]
fn what_the_host_refuses_goes_back_and_says_why_in_our_words() {
    let cases = [
        (41, "card-start", "Todas as vagas de worker estão ocupadas."),
        (41, "card-urgent", "A coluna em que o card está"),
        (
            16,
            "card-integrate",
            "A pasta do projeto está em outro branch",
        ),
        (13, "card-stop", ""),
    ];
    for (id, action, why) in cases {
        let (host, mut w) = on_board(Scenario::Board);
        if why.is_empty() {
            w.board.at = Some(id);
            let stop = moe_rune::actions::find(action).unwrap();
            assert!(stop.blocked(&w).is_some(), "it has no worker");
            continue;
        }
        let was = w.model.lanes.clone();
        host.set(Scenario::Refuses);
        at(&mut w, id, action);
        if w.surface.is_some() {
            w.yes();
        }
        assert_eq!(w.told(why), 1, "{action}: {:?}", w.model.notices);
        assert_eq!(w.model.lanes, was, "{action}");
        assert!(!w.model.card_of(id).unwrap().urgent);
    }
}

#[test]
fn an_answer_lost_with_the_connection_is_said_and_never_sent_again() {
    let (host, mut w) = on_board(Scenario::Board);
    host.set(Scenario::HoldsWrites);
    at(&mut w, 41, "card-start");
    host.link(Link::Absent);
    w.turn();
    assert_eq!(w.model.notices.len(), 1);
    host.set(Scenario::Board);
    host.link(Link::Connected { head_seq: 1 });
    w.turn();
    assert!(host.wrote().is_empty());
}

#[test]
fn the_form_sends_only_what_changed_and_keeps_what_was_refused() {
    let (host, mut w) = on_board(Scenario::Board);
    at(&mut w, 41, "card-edit");
    assert!(w.board.edit.spec.text.starts_with("Guardar o carrinho"));
    w.board.edit.title.replace_text("Guardar o carrinho");
    w.board.edit.on.replace_text("EXA-40 #42");
    host.set(Scenario::Refuses);
    w.yes();
    assert_eq!(w.surface, None);
    let Command::EditCard {
        title,
        spec,
        depends_on,
        model,
        ..
    } = wrote(&host)
    else {
        panic!("{:?}", host.wrote());
    };
    assert_eq!(title.as_deref(), Some("Guardar o carrinho"));
    assert_eq!((spec, depends_on, model), (None, Some(vec![40, 42]), None));
    host.set(Scenario::Board);
    at(&mut w, 41, "card-edit");
    assert_eq!(w.board.edit.title.text, "Guardar o carrinho");
    w.yes();
    assert_eq!(w.model.card_of(41).unwrap().title, "Guardar o carrinho");
    // Itself, a card that does not exist and one of another project.
    for bad in ["EXA-41", "EXA-99", "PRB-31", "qualquer"] {
        at(&mut w, 41, "card-edit");
        w.board.edit.on.replace_text(bad);
        let before = host.wrote().len();
        w.yes();
        assert_eq!(w.surface, Some(Surface::CardEdit), "{bad}");
        assert_eq!(host.wrote().len(), before, "{bad}");
        w.surface = None;
        w.turn();
    }
}

#[test]
fn a_worker_reads_the_same_request_while_it_works() {
    let (host, mut w) = on_board(Scenario::Board);
    at(&mut w, 12, "card-edit");
    w.board.edit.title.replace_text("Outro");
    w.board.edit.on.replace_text("EXA-40");
    w.yes();
    let sent = wrote(&host);
    assert!(
        matches!(&sent, Command::EditCard { title: None, depends_on: Some(on), .. } if on == &[40]),
        "{sent:?}"
    );
}

#[test]
fn a_decision_is_written_in_the_open_card_and_stays_there_when_refused() {
    let (host, mut w) = on_board(Scenario::Board);
    at(&mut w, 14, "card-decide");
    assert_eq!(w.surface, Some(Surface::Card(14)));
    assert!(host.wrote().is_empty(), "there is nothing written yet");
    w.board.decision.replace_text("Pode ir para o alto.");
    host.set(Scenario::Refuses);
    w.decide();
    assert_eq!(w.board.decision.text, "Pode ir para o alto.");
    host.set(Scenario::Board);
    let refused = w.model.notices[0].id;
    w.send(moe_rune::model::Event::Dismiss(refused));
    w.decide();
    assert_eq!(w.board.decision.text, "");
    assert_eq!(w.told("Decisão registrada"), 1);
}

#[test]
fn work_is_asked_for_from_the_board() {
    let (host, mut w) = on_board(Scenario::Board);
    let ask = moe_rune::actions::find("board-ask").unwrap();
    assert!(ask.blocked(&w).is_some(), "no orchestrator is on");
    w.act("board-orchestrator");
    w.at_row = Some(A.into());
    w.act("board-open");
    w.board.ask.replace_text(" Um filtro por preço ");
    w.act("board-ask");
    let sent = wrote(&host);
    assert!(
        matches!(&sent, Command::Send { message, .. } if message == "Um filtro por preço"),
        "{sent:?}"
    );
    assert_eq!(w.board.ask.text, "");
    assert_eq!(w.told("Mensagem enviada"), 1);
}

#[test]
fn from_another_computer_integrating_is_there_and_says_why_it_is_off() {
    let host = TestHost::new(Scenario::Board);
    let mut there = host.named("a");
    there.open_host = None;
    let mut w = Bare::new(window(vec![there]));
    w.at_row = Some(A.into());
    w.act("board-open");
    w.board.at = Some(16);
    let a = moe_rune::actions::find("card-integrate").unwrap();
    assert!(a.is_listed(&w));
    let why = a.blocked(&w).unwrap();
    assert!(why.contains("computador"), "{why}");
}
