//! The board of a project and the open card: what each lane has, what a card is read with, and that only what is in sight is drawn.

use moe_proto::client::Link;
use moe_proto::lanes::DONE_LANE_MAX;
use moe_proto::{CardView, Command, Event as Wire, Lane};
use moe_ui::actions::find;
use moe_ui::app::{State, Surface, app};
use moe_ui::bare::Bare;
use moe_ui::fixture::{Scenario, TestHost, board, window};
use moe_ui::load::Load;
use rune::{Env, Key, KeyEvent, Runtime};

const A: &str = "project-/exemplo/proj-a";
const FRAME: f64 = 1.0 / 60.0;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME) as usize {
        rt.frame(FRAME);
    }
}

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

/// MOE-1589: what waits for the person's yes is apart from what is in line: unanswered first, each issue with its parts under it.
#[test]
fn a_draft_is_apart_from_the_line_and_its_parts_are_under_it() {
    let cards: std::collections::HashMap<i64, _> = moe_ui::fixture::board::drafts()
        .into_iter()
        .chain(moe_ui::fixture::board::all(false))
        .map(|c| (c.id, c))
        .collect();
    let all = moe_ui::board::lanes(&cards[&81].project, &cards);
    assert!(all[0].draft && all[0].code() == "draft");
    assert_eq!(
        (all[0].cards.clone(), all[0].count),
        (vec![81, 82, 83, 80], 4)
    );
    let line = &all[1];
    assert!(line.lane == Lane::Inbox && !line.draft && line.cards.iter().all(|id| *id < 80));
    assert_eq!(line.count, line.cards.len());
}

/// MOE-1587: the effort of an issue is changed on its page as its state is, and the keyboard alone does it.
#[test]
fn the_effort_of_an_issue_is_picked_with_the_keyboard_alone() {
    let (host, mut rt) = on_issue(81);
    rt.update(|_, tx| tx.focus("card-effort", true));
    run(&mut rt, 0.2);
    for key in [Key::Enter, Key::End, Key::Enter] {
        rt.key(KeyEvent::from(key));
        run(&mut rt, 0.5);
    }
    let sent = host.wrote();
    assert!(
        matches!(&sent[..], [Command::EditCard { card: 81, model: Some(m), .. }] if m == "extreme"),
        "{sent:?}"
    );
}

/// The page of this draft, as tall as all that is on it.
fn on_issue(id: i64) -> (TestHost, Runtime<State>) {
    let host = TestHost::new(Scenario::Drafts);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 2000.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.update(|s, tx| {
        s.at_row = Some(A.into());
        find("board-open").expect("it is there").press(s, tx);
    });
    run(&mut rt, 1.0);
    rt.click(&format!("card-at-{id}"));
    run(&mut rt, 1.0);
    (host, rt)
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    let said = |t: &Option<String>| t.as_deref().is_some_and(|t| t.contains(words));
    rt.elements()
        .iter()
        .any(|e| said(&e.text) || said(&e.label))
}

fn there(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn type_in(rt: &mut Runtime<State>, key: &str, words: &str) {
    rt.click(key);
    rt.key(KeyEvent::from(Key::Text(words.into())));
    run(rt, 0.2);
}

fn answers(host: &TestHost) -> Vec<(i64, Option<bool>, String, Vec<String>)> {
    let all = host.wrote().into_iter();
    let one = |c| match c {
        Command::AnswerDraft {
            card,
            go,
            message,
            picks,
            ..
        } => Some((card, go, message, picks)),
        _ => None,
    };
    all.filter_map(one).collect()
}

/// MOE-1589: the draft is answered on its page, with what was picked and written there.
#[test]
fn a_draft_is_answered_on_its_page_with_what_was_picked_and_written() {
    let (host, mut rt) = on_issue(81);
    assert!(says(&rt, "Nada começa antes do seu sim."));
    rt.click("issue-pick-0-1");
    run(&mut rt, 0.2);
    type_in(&mut rt, "issue-note", "sem pressa");
    rt.click("issue-start");
    run(&mut rt, 0.8);
    let said = "Pode começar: \"EXA-81 Vitrine nova, com o estoque à vista\". Com isto: sem pressa\n\nO que eu escolhi:\n- Onde fica o aviso de estoque? Em cada produto";
    assert_eq!(
        answers(&host),
        [(81, Some(true), said.into(), vec!["Em cada produto".into()])]
    );
    assert!(says(&rt, "Você aprovou às "));
    assert!(!there(&rt, "issue-start"), "a yes is given once");
    assert!(!says(&rt, "sem pressa"), "the Host has the words");
}

/// One box to write in, and nothing that the Host refuses to a draft.
#[test]
fn a_draft_has_one_box_and_offers_only_what_it_takes() {
    let (_, mut rt) = on_issue(81);
    let has = |rt: &_, ids: &[&str]| ids.iter().map(|id| there(rt, id)).collect::<Vec<_>>();
    let boxes = ["issue-note", "card-decide-box"];
    let refused = ["open-card-start", "open-card-last", "open-card-bundle"];
    assert_eq!(has(&rt, &boxes), [true, false]);
    assert_eq!(has(&rt, &refused), [false; 3]);
    assert!(
        says(&rt, "Espera o seu sim."),
        "its log is in the person's words"
    );
    rt.click("issue-start");
    run(&mut rt, 0.8);
    assert_eq!(has(&rt, &boxes), [false, true]);
    assert!(says(&rt, "Você aprovou às "));
}

/// MOE-1611: the steps of a plan are put in order and taken out by their own menu, and the yes tells the agent the order.
#[test]
fn the_steps_of_a_plan_change_places_and_leave_it() {
    let (host, mut rt) = on_issue(81);
    let steps = |rt: &Runtime<State>| -> Vec<i64> {
        let all = rt.elements().into_iter();
        let all =
            all.filter_map(|e| Some((e.key?.strip_prefix("issue-part-")?.parse().ok()?, e.rect)));
        let mut all: Vec<(i64, [f32; 4])> = all.collect();
        all.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
        all.into_iter().map(|(id, _)| id).collect()
    };
    let pick = |rt: &mut Runtime<State>, id: i64, act: &str| {
        rt.click(&format!("card-more-{id}"));
        run(rt, 0.5);
        rt.click(act);
        run(rt, 0.8);
    };
    assert_eq!(steps(&rt), [82, 83, 84]);
    assert!(!there(&rt, "card-more-84"), "what is done stays");
    pick(&mut rt, 83, "card-step-up");
    assert_eq!(steps(&rt), [83, 82, 84]);
    pick(&mut rt, 82, "card-step-out");
    assert_eq!(steps(&rt), [83, 84]);
    let order = |parts: &[i64]| Command::EditParts {
        card: 81,
        parts: parts.into(),
    };
    assert_eq!(host.wrote(), [order(&[83, 82, 84]), order(&[83, 84])]);
    assert!(
        rt.state.model.card_of(82).unwrap().draft,
        "a draft of its own"
    );

    rt.click("issue-start");
    run(&mut rt, 0.8);
    let (_, _, said, _) = answers(&host).remove(0);
    let order = "Os passos, nesta ordem: EXA-83, EXA-84. O que não está aqui eu tirei do plano.";
    assert!(said.ends_with(order), "{said}");
    assert!(!there(&rt, "card-more-83"), "approved as it is");
}

/// MOE-1611: what a change may cause is understood without its report, on the page and in the list.
#[test]
fn what_a_change_may_cause_is_said_in_words() {
    let (_, mut rt) = on_issue(14);
    let words = "Quem compra vai procurar o botão onde ele estava. Voltar atrás dá trabalho.";
    assert!(says(&rt, words) && !says(&rt, "Atrito (0–5)"));
    rt.click("card-report");
    run(&mut rt, 0.5);
    assert!(says(&rt, "Atrito (0–5)"));
    rt.click("card-close");
    run(&mut rt, 0.8);
    assert!(says(&rt, "Muda o que você usa"));
}

#[test]
fn asking_for_a_change_says_it_with_the_code_and_answers_nothing() {
    let (host, mut rt) = on_issue(81);
    type_in(&mut rt, "issue-note", "troque a cor");
    rt.click("issue-note-send");
    run(&mut rt, 0.8);
    let said = "Sobre \"EXA-81 Vitrine nova, com o estoque à vista\": troque a cor";
    assert_eq!(answers(&host), [(81, None, said.into(), vec![])]);
    assert!(says(&rt, "Nada começa antes do seu sim.") && !says(&rt, "troque a cor"));
}

#[test]
fn with_no_connection_nothing_is_answered_and_the_words_stay() {
    let (host, mut rt) = on_issue(81);
    type_in(&mut rt, "issue-note", "sem pressa");
    host.link(Link::Absent);
    run(&mut rt, 0.8);
    rt.click("issue-start");
    rt.click("issue-no");
    rt.click("issue-note-send");
    run(&mut rt, 0.8);
    assert!(answers(&host).is_empty());
    assert!(says(&rt, "sem pressa"));
    // Words are of their issue.
    host.link(Link::Connected { head_seq: 1 });
    run(&mut rt, 0.8);
    rt.click("issue-part-82");
    run(&mut rt, 1.0);
    assert!(!says(&rt, "sem pressa"));
}

#[test]
fn a_part_says_how_it_stands_and_who_does_it_and_a_press_opens_it() {
    let (_, mut rt) = on_issue(81);
    assert!(
        says(&rt, "Espera por você · Ninguém ainda")
            && says(&rt, "Ficou para depois · Orquestrador")
            && says(&rt, "Feito · Lia")
    );
    rt.click("issue-part-82");
    run(&mut rt, 1.0);
    assert_eq!(moe_ui::board::page(&rt.state), Some(82));
}

#[test]
fn the_board_takes_the_place_of_the_conversation_and_back_returns_to_it() {
    let host = TestHost::new(Scenario::Board);
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.send(moe_ui::model::Event::Open("s0".into()));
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
    assert!(
        w.model.lanes.iter().all(|l| !l.draft),
        "none waits for a yes"
    );
    let lanes: Vec<_> = w.model.lanes.iter().map(|l| l.lane).collect();
    let parts = Lane::ALL.into_iter().filter(|l| *l != Lane::Ready);
    assert_eq!(lanes, parts.collect::<Vec<_>>());
    assert_eq!(lane(&w, Lane::Inbox), [40, 41, 42], "as the line goes");
    // The members of a bundle are in its card, whatever lane they are in.
    assert_eq!(lane(&w, Lane::Building), [12, 50]);
    // What is ready is the next to end, and has a mark for it in place of a part.
    assert_eq!(lane(&w, Lane::Validating), [16, 13]);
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
    assert_eq!(lane(&w, Lane::Validating), [13]);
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
    // What is opened over it leaves it there; closed, it is forgotten.
    w.surface = Some(Surface::Search);
    w.turn();
    w.surface = None;
    w.turn();
    assert!(w.model.card.is_some());
    w.act("nav-back");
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
    w.send(moe_ui::model::Event::Board("/exemplo/proj-a".into()));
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
    run(&mut rt, 0.5);
    rt.click("board-in-/exemplo/proj-a");
    run(&mut rt, 1.0);
    let all = rt.elements();
    let is = |k: &str| k.starts_with("card-at-1");
    let drawn = all.iter().filter(|e| e.key.as_deref().is_some_and(is));
    assert!((1..30).contains(&drawn.count()));
}

/// What the worker of one wrote has several lines, and the row was as high as all of them (2026-12-31).
#[test]
fn a_row_is_as_high_whatever_was_written_about_its_card() {
    let host = TestHost::new(Scenario::Board);
    let mut rt: Runtime<State> =
        app(window(vec![host.named("a")])).headless_runtime((1400.0, 1000.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    rt.click("board-in-/exemplo/proj-a");
    run(&mut rt, 1.0);
    let high = |id: i64| {
        let key = format!("card-at-{id}");
        let all = rt.elements().into_iter();
        let mut all = all.filter(|e| e.key.as_deref() == Some(&key));
        all.next().unwrap_or_else(|| panic!("no {key}")).rect[3]
    };
    assert_eq!(high(12), high(40));
    let said = rt.elements().into_iter().filter_map(|e| e.text);
    assert!(
        said.into_iter()
            .any(|t| t == "Falta medir na janela menor.…")
    );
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
        (41, "card-start", "Todas as vagas de agente estão ocupadas."),
        (41, "card-urgent", "A coluna em que a issue está"),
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
            let stop = moe_ui::actions::find(action).unwrap();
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
fn what_an_agent_changes_under_the_open_form_is_not_undone_by_it() {
    let (host, mut w) = on_board(Scenario::Board);
    at(&mut w, 41, "card-edit");
    w.board.edit.title.replace_text("Outro título");
    host.write(&Command::EditCard {
        card: 41,
        title: None,
        spec: Some("Outro pedido".into()),
        urgent: None,
        depends_on: Some(vec![42]),
        model: Some("sonnet".into()),
        agent: Some("claude".into()),
    });
    w.turn();
    let full = w.model.card.as_ref().unwrap().full.shown().unwrap();
    assert_eq!(full.spec, "Outro pedido", "the change arrived");
    w.yes();
    assert_eq!(
        wrote(&host),
        Command::EditCard {
            card: 41,
            title: Some("Outro título".into()),
            spec: None,
            urgent: None,
            depends_on: None,
            model: None,
            agent: None,
        }
    );
    let c = w.model.card_of(41).unwrap();
    assert_eq!((&*c.title, &*c.spec), ("Outro título", "Outro pedido"));
    assert_eq!(c.depends_on, [42]);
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
    // The notice of the refusal is still there, and says nothing about the next one.
    host.set(Scenario::Board);
    w.decide();
    assert_eq!(w.model.notices.len(), 2);
    assert_eq!(w.board.decision.text, "");
    assert_eq!(w.told("Comentário publicado"), 1);
    let sent = host.wrote().len();
    w.decide();
    assert_eq!(host.wrote().len(), sent, "it is not recorded twice");
}

#[test]
fn a_form_that_was_taken_is_read_again_whatever_was_refused_before() {
    let (host, mut w) = on_board(Scenario::Board);
    at(&mut w, 41, "card-edit");
    w.board.edit.title.replace_text("Outro título");
    host.set(Scenario::Refuses);
    w.yes();
    host.set(Scenario::Board);
    at(&mut w, 41, "card-edit");
    assert_eq!(w.board.edit.title.text, "Outro título", "it is kept");
    w.yes();
    // The same kind of write, about the same card, is refused after it.
    host.set(Scenario::Refuses);
    at(&mut w, 41, "card-urgent");
    host.set(Scenario::Board);
    host.write(&Command::EditCard {
        card: 41,
        title: Some("O do agente".into()),
        spec: None,
        urgent: None,
        depends_on: None,
        model: None,
        agent: None,
    });
    w.turn();
    at(&mut w, 41, "card-edit");
    assert_eq!(w.board.edit.title.text, "O do agente");
    let sent = host.wrote().len();
    w.yes();
    assert_eq!(host.wrote().len(), sent, "nothing was changed");
}

#[test]
fn a_decision_on_its_way_is_not_in_the_box_of_another_card() {
    let (host, mut w) = on_board(Scenario::Board);
    at(&mut w, 14, "card-decide");
    w.board.decision.replace_text("Pode ir para o alto.");
    host.set(Scenario::HoldsWrites);
    w.decide();
    w.surface = None;
    w.turn();
    w.surface = Some(Surface::Card(12));
    w.turn();
    assert_eq!(w.board.decision.text, "");
    // Nor does its end take what is written there meanwhile.
    w.board.decision.replace_text("Outra coisa.");
    host.set(Scenario::Board);
    host.release(false);
    w.turn();
    assert_eq!(w.told("Comentário publicado"), 1);
    assert_eq!(w.board.decision.text, "Outra coisa.");
}

#[test]
fn work_is_asked_for_from_the_board() {
    let (host, mut w) = on_board(Scenario::Board);
    let ask = moe_ui::actions::find("board-ask").unwrap();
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
    assert!(
        moe_ui::board::is_splitting(&w),
        "until the orchestrator rests"
    );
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
    let a = moe_ui::actions::find("card-integrate").unwrap();
    assert!(a.is_listed(&w));
    let why = a.blocked(&w).unwrap();
    assert!(why.contains("computador"), "{why}");
}

#[test]
fn a_card_let_go_over_a_lane_goes_there_and_one_with_a_worker_asks_first() {
    let (host, mut w) = on_board(Scenario::Board);
    w.drop_on_lane(41, Lane::Paused);
    assert_eq!(lane(&w, Lane::Paused), [15, 41]);
    w.drop_on_lane(12, Lane::Inbox);
    assert_eq!(w.surface, Some(Surface::CardStop));
    let before = host.wrote().len();
    w.surface = None;
    w.drop_on_lane(16, Lane::Validating);
    assert_eq!(
        host.wrote().len(),
        before,
        "it is there already, and its checks do not run again"
    );
}

#[test]
fn a_card_goes_before_another_in_the_line_and_one_let_go_where_it_was_stays() {
    let (host, mut w) = on_board(Scenario::Board);
    assert!(w.drop_on_card(41, 40));
    assert_eq!(lane(&w, Lane::Inbox), [41, 40, 42]);
    let before = host.wrote().len();
    assert!(w.drop_on_card(41, 41) && w.drop_on_card(41, 40));
    assert_eq!(host.wrote().len(), before);
    // 42 waits for another card, so it has no place in the line: the lane is what takes it.
    assert!(!w.drop_on_card(42, 40));
    w.drop_on_lane(41, Lane::Inbox);
    assert_eq!(lane(&w, Lane::Inbox), [40, 41, 42], "the end of the line");
}

#[test]
fn a_member_let_go_over_the_wrong_lane_says_why_and_over_the_first_leaves_the_bundle() {
    let (host, mut w) = on_board(Scenario::Board);
    w.drop_on_lane(51, Lane::Validating);
    assert_eq!(w.told("Quem anda é o pacote"), 1, "{:?}", w.model.notices);
    assert_eq!(w.model.card_of(51).unwrap().lane, Lane::Building);
    w.drop_on_lane(51, Lane::Inbox);
    assert!(matches!(
        wrote(&host),
        Command::EditBundle { bundle: 50, remove, .. } if remove == [51]
    ));
    assert_eq!(w.model.card_of(51).unwrap().pack_id, None);
    w.act("undo");
    assert_eq!(w.model.card_of(51).unwrap().pack_id, Some(50));
}

#[test]
fn picked_cards_go_in_a_new_bundle_or_in_one_that_waits_and_come_out() {
    let (host, mut w) = on_board(Scenario::Board);
    at(&mut w, 12, "card-open");
    w.turn();
    w.act("nav-back");
    let pick = moe_ui::actions::find("card-pick").unwrap();
    assert!(pick.blocked(&w).is_some(), "it has a worker");
    at(&mut w, 40, "card-pick");
    at(&mut w, 41, "card-bundle");
    let Command::CreateBundle { title, cards, .. } = wrote(&host) else {
        panic!("{:?}", host.wrote());
    };
    assert_eq!(cards, [40, 41]);
    assert_eq!(title, "Pacote: Mostrar o frete antes do pagamento +1");
    assert!(w.board.picked.is_empty());
    assert!(!lane(&w, Lane::Inbox).contains(&40), "it is in the bundle");

    at(&mut w, 42, "card-pick");
    at(&mut w, board::BUNDLE, "card-join");
    assert_eq!(w.model.card_of(42).unwrap().pack_id, Some(board::BUNDLE));
    at(&mut w, 42, "card-take-out");
    assert_eq!(w.model.card_of(42).unwrap().pack_id, None);
    assert!(w.drop_on_card(42, board::BUNDLE));
    assert_eq!(w.model.card_of(42).unwrap().pack_id, Some(board::BUNDLE));
    // One of another bundle is refused, and the reason is said.
    assert!(w.drop_on_card(51, board::BUNDLE));
    assert_eq!(w.told("fora de outro pacote"), 1);
    assert_eq!(w.model.card_of(51).unwrap().pack_id, Some(50));
}

#[test]
fn a_frame_of_the_open_design_is_linked_to_the_card() {
    let (host, mut w) = on_board(Scenario::Board);
    at(&mut w, 41, "card-design");
    let (_, frames) = w.model.frames.as_ref().unwrap();
    assert_eq!(frames.load.shown().unwrap().frames.len(), 3);
    w.link("loja", 9);
    assert!(matches!(wrote(&host), Command::LinkDesign { card: 41, .. }));
    assert_eq!(w.surface, None);
    assert_eq!(w.model.card_of(41).unwrap().frames[0].frame, 9);
    at(&mut w, 41, "card-design-seen");
    assert_eq!(wrote(&host), Command::MarkDesignSeen { card: 41 });
}

#[test]
fn a_card_is_dragged_with_the_pointer_to_the_lane_beside() {
    let host = TestHost::new(Scenario::Board);
    let mut rt: Runtime<State> =
        app(window(vec![host.named("a")])).headless_runtime((1200.0, 1000.0), Env::new(false, 1.0));
    run(&mut rt, 1.0);
    rt.click("board-in-/exemplo/proj-a");
    run(&mut rt, 1.0);
    let middle = |rt: &Runtime<State>, key: &str| {
        let all = rt.elements();
        let e = all.iter().find(|e| e.key.as_deref() == Some(key));
        let [x, y, w, h] = e.unwrap_or_else(|| panic!("no {key}")).visible;
        (x + w / 2.0, y + h / 2.0)
    };
    let from = middle(&rt, "card-at-41");
    let to = middle(&rt, "lane-validating");
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    for step in 1..=10 {
        let part = step as f32 / 10.0;
        let (x, y) = (to.0 - from.0, to.1 - from.1);
        rt.pointer_move(from.0 + x * part, from.1 + y * part);
        rt.frame(FRAME);
    }
    rt.pointer_up(to.0, to.1);
    run(&mut rt, 0.5);
    let moved = Command::MoveCard {
        card: 41,
        lane: Lane::Validating,
        note: None,
        depends_on: None,
        project: None,
    };
    assert_eq!(host.wrote(), [moved]);
    assert_eq!(rt.state.surface, None, "it was not a click");
}

#[test]
fn the_keyboard_walks_the_list_and_changes_a_card() {
    let host = TestHost::new(Scenario::Board);
    let mut rt: Runtime<State> =
        app(window(vec![host.named("a")])).headless_runtime((1200.0, 1600.0), Env::new(false, 1.0));
    run(&mut rt, 1.0);
    rt.click("board-in-/exemplo/proj-a");
    run(&mut rt, 1.0);
    let press = |rt: &mut Runtime<State>, c: &str| {
        rt.key(rune::KeyEvent::from(rune::Key::Text(c.into())));
        run(rt, 0.4);
    };
    rt.update(|_, tx| tx.focus("card-at-40", true));
    run(&mut rt, 0.4);
    press(&mut rt, "j");
    assert_eq!(rt.state.board.at, Some(41));
    press(&mut rt, "x");
    assert!(rt.state.board.picked.contains(&41));
    press(&mut rt, "u");
    assert!(rt.state.model.card_of(41).unwrap().urgent);
    press(&mut rt, "s");
    assert_eq!(moe_ui::board::page(&rt.state), Some(41));
    assert_eq!(rt.state.surface, Some(Surface::Choose));
}

#[test]
fn a_filter_shows_only_what_waits_for_the_person() {
    let host = TestHost::new(Scenario::Board);
    let mut rt: Runtime<State> =
        app(window(vec![host.named("a")])).headless_runtime((1200.0, 1600.0), Env::new(false, 1.0));
    run(&mut rt, 1.0);
    rt.click("board-in-/exemplo/proj-a");
    rt.update(|s, _| s.board.only = moe_ui::board::Only::Waiting);
    run(&mut rt, 1.0);
    let there = |key: &str| {
        let all = rt.elements();
        all.iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(key))
    };
    assert!(there("card-at-14") && !there("card-at-41") && !there("issues-inbox"));
}

/// Card MOE-1328: four cards that waited for the person held the four slots, and nothing said why the line did not move.
#[test]
fn a_line_that_does_not_move_says_what_holds_it() {
    let host = TestHost::new(Scenario::Board);
    let mut rt: Runtime<State> =
        app(window(vec![host.named("a")])).headless_runtime((1200.0, 1600.0), Env::new(false, 1.0));
    run(&mut rt, 1.0);
    rt.click("board-in-/exemplo/proj-a");
    run(&mut rt, 1.0);
    let says = |rt: &Runtime<State>, words: &str| {
        let all = rt.elements();
        all.iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(words)))
    };
    assert!(!says(&rt, "Fila parada"), "a slot is free");
    let worker = card(12).worker;
    assert!(worker.is_some(), "somebody works on it");
    for id in [12, 16, 50, 17] {
        let held = CardView {
            lane: Lane::NeedsYou,
            worker: worker.clone(),
            orchestrator: false,
            ..card(id)
        };
        host.emit(Wire::CardChanged { card: held });
    }
    run(&mut rt, 1.0);
    assert!(says(
        &rt,
        "Fila parada: as 4 vagas estão com issues que esperam você"
    ));
}

#[test]
fn a_part_of_the_list_folds_and_a_search_finds_what_is_folded() {
    let host = TestHost::new(Scenario::Board);
    let mut rt: Runtime<State> =
        app(window(vec![host.named("a")])).headless_runtime((1200.0, 1600.0), Env::new(false, 1.0));
    run(&mut rt, 1.0);
    rt.click("board-in-/exemplo/proj-a");
    run(&mut rt, 1.0);
    let there = |rt: &Runtime<State>, key: &str| {
        let all = rt.elements();
        all.iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(key))
    };
    assert!(there(&rt, "card-at-41") && !there(&rt, "lanes"));
    rt.click("issues-inbox");
    run(&mut rt, 0.5);
    assert!(!there(&rt, "card-at-41") && there(&rt, "card-at-12"));
    let code = rt.state.model.card_of(41).unwrap().code.clone();
    rt.update(|s, _| s.board.query = rune::TextEdit::new(code));
    run(&mut rt, 0.5);
    assert!(there(&rt, "card-at-41") && !there(&rt, "card-at-12"));
    // The name of who does it finds it too.
    rt.update(|s, _| s.board.query = rune::TextEdit::new("lia"));
    run(&mut rt, 0.5);
    assert!(there(&rt, "card-at-12") && !there(&rt, "card-at-41"));
    // Nothing found is no dead end.
    rt.update(|s, _| s.board.query = rune::TextEdit::new("zzz"));
    run(&mut rt, 0.5);
    rt.click("issues-clear");
    run(&mut rt, 0.5);
    assert!(there(&rt, "card-at-12") && !there(&rt, "issues-clear"));
}

/// MOE-1394: what a card is set to stays in the box it is in, whatever its state is called.
#[test]
fn the_state_of_a_card_is_in_its_box() {
    for size in [(1600.0, 790.0), (1280.0, 800.0)] {
        for id in [14, 12] {
            let host = TestHost::new(Scenario::Board);
            let mut rt: Runtime<State> =
                app(window(vec![host.named("a")])).headless_runtime(size, Env::new(false, 1.0));
            run(&mut rt, 1.0);
            rt.click("board-in-/exemplo/proj-a");
            run(&mut rt, 0.5);
            rt.update(|s, _| s.surface = Some(Surface::Card(id)));
            run(&mut rt, 1.0);
            let all = rt.elements();
            let ends = |key: &str| {
                let e = all.iter().find(|e| e.key.as_deref() == Some(key));
                let e = e.unwrap_or_else(|| panic!("no {key} at {size:?}"));
                e.rect[0] + e.rect[2]
            };
            let room = ends("card-side") - moe_kit::values::SP_4 * 2.0;
            assert!(
                ends("card-state") <= room,
                "card {id} at {size:?}: {} of {room}",
                ends("card-state")
            );
        }
    }
}
