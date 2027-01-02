//! What the person sees and does of a conversation that goes to another computer (MOE-1610): where it is offered, the question, and the
//! conversation while a move holds it, in the tab that is looked at and out of it.

use moe_proto::client::Link;
use moe_proto::{ErrorCode, MoveSide, MoveState, MoveWait, ProtoError, Reason};
use moe_ui::app::{State, app};
use moe_ui::fixture::moving::Trouble;
use moe_ui::fixture::{Scenario, TestHost, window};
use moe_ui::moving;
use rune::{Env, Key, KeyEvent, Mods, PhysicalInput, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const SHOP: &str = "/exemplo/proj-a";
const WIDE: (f32, f32) = (1200.0, 1600.0);
const PHONE: (f32, f32) = (390.0, 844.0);
/// The one that goes, and its key where it arrives is another.
const GOES: &str = "um-s1";

fn two() -> (TestHost, TestHost) {
    let host = |name: &str| {
        let host = TestHost::new(Scenario::Ready).of(name).with_first(4);
        let host = host.of_repository(SHOP, "exemplo.test/ana/loja");
        host.moves_as(name)
    };
    let (um, dois) = (host("um"), host("dois"));
    um.on_the_line(&[("d-1", "Dois")]);
    (um, dois)
}

fn open(um: &TestHost, dois: &TestHost, size: (f32, f32)) -> Runtime<State> {
    let mut state = window(vec![um.named("Um")]);
    let far = dois.clone();
    state.goes_through(Box::new(move |_| far.named("").connect));
    let mut rt = app(state).headless_runtime(size, Env::new(false, 1.0));
    run(&mut rt, 1.0);
    rt
}

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn keys(rt: &Runtime<State>) -> Vec<String> {
    let all = rt.elements();
    let all = all.iter().filter(|e| !e.exiting);
    all.filter_map(|e| e.key.as_ref().map(ToString::to_string))
        .collect()
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

fn words(rt: &Runtime<State>) -> String {
    let all = rt.elements();
    let all = all.iter().filter(|e| !e.exiting);
    all.map(|e| format!("{:?} {:?}\n", e.label, e.text))
        .collect()
}

#[track_caller]
fn says(rt: &Runtime<State>, what: &str) {
    let all = words(rt);
    assert!(all.contains(what), "{what:?} is not said: {all}");
}

#[track_caller]
fn click(rt: &mut Runtime<State>, key: &str) {
    assert!(has(rt, key), "{key} is missing: {:#?}", keys(rt));
    rt.click(key);
    run(rt, 0.6);
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    let all = rt.elements();
    let on = all.iter().find(|e| e.focused && !e.exiting);
    on.and_then(|e| e.key.as_ref().map(ToString::to_string))
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent::from(key));
    run(rt, 0.4);
}

/// The conversation on screen, and its menu with the way to another computer.
fn ask(rt: &mut Runtime<State>) {
    click(rt, &format!("session-{GOES}"));
    click(rt, "talk-more");
    click(rt, "talk-move-to");
}

fn kinds(host: &TestHost, kind: &str) -> usize {
    host.sent().iter().filter(|c| c.kind() == kind).count()
}

/// The side of one that was left there by a window that closed.
fn left(out: bool, state: MoveState, session: &str) -> MoveSide {
    MoveSide {
        id: "m-1".into(),
        out,
        state,
        session_id: session.into(),
        other: String::new(),
        to: if out { "dois".into() } else { String::new() },
        mine: true,
        led: false,
        at: 0,
        project: String::new(),
        profile: None,
        size: 0,
        sha256: String::new(),
    }
}

#[test]
fn the_menu_has_it_only_when_there_is_where_to_go() {
    // Off, it is not there at all.
    let (um, dois) = two();
    um.moves_off(true);
    let mut rt = open(&um, &dois, WIDE);
    click(&mut rt, &format!("session-{GOES}"));
    click(&mut rt, "talk-more");
    assert!(has(&rt, "talk-rename"), "{:#?}", keys(&rt));
    assert!(!has(&rt, "talk-move-to"));

    // The other one is off: it is there, it does nothing, and it says why.
    let (um, dois) = two();
    let mut rt = open(&um, &dois, WIDE);
    dois.link(Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    });
    run(&mut rt, 0.5);
    click(&mut rt, &format!("session-{GOES}"));
    click(&mut rt, "talk-more");
    click(&mut rt, "talk-move-to");
    assert!(rt.state.moving.before.is_none());
    assert_eq!(kinds(&um, "ask_move"), 0);
}

#[test]
fn one_goes_from_its_menu_and_is_opened_there() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois, WIDE);
    ask(&mut rt);
    says(&rt, "Mover conversa para…");
    assert!(has(&rt, "move-to-1"));
    click(&mut rt, "move-to-go");
    run(&mut rt, 1.5);
    assert!(!has(&rt, "move-to-dialog"), "the question is over");
    says(&rt, "Continua em Dois");
    assert_eq!(um.moves()[0].state, MoveState::Settled);
    // It is only read here: nothing to write in.
    assert!(!keys(&rt).iter().any(|k| k.starts_with("composer-text")));
    click(&mut rt, "move-open");
    run(&mut rt, 1.0);
    let there = dois.moves()[0].session_id.clone();
    assert_eq!(rt.state.model.connection, 1);
    assert_eq!(rt.state.model.open.as_deref(), Some(there.as_str()));
    assert!(keys(&rt).iter().any(|k| k.starts_with("composer-text")));
}

#[test]
fn escape_leaves_the_question_and_nothing_began() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois, WIDE);
    ask(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(rt.state.surface.is_none());
    assert!(rt.state.moving.before.is_none());
    assert_eq!(kinds(&um, "leave_move"), 0);
}

#[test]
fn the_question_is_answered_with_the_keyboard() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois, WIDE);
    ask(&mut rt);
    for _ in 0..12 {
        if focused(&rt).as_deref() == Some("move-to-go") {
            break;
        }
        press(&mut rt, Key::Tab);
    }
    assert_eq!(focused(&rt).as_deref(), Some("move-to-go"));
    press(&mut rt, Key::Enter);
    run(&mut rt, 1.5);
    assert_eq!(um.moves()[0].state, MoveState::Settled);
}

#[test]
fn what_is_waited_for_goes_off_the_list_by_itself() {
    let (um, dois) = two();
    um.says_of_moves(|asked, _| asked.waits = vec![MoveWait::Turn, MoveWait::Terminal]);
    let mut rt = open(&um, &dois, WIDE);
    ask(&mut rt);
    says(&rt, "O agente está respondendo");
    says(&rt, "Faltam 2 coisas");
    um.says_of_moves(|asked, _| asked.waits = vec![MoveWait::Terminal]);
    run(&mut rt, 3.0);
    assert!(!words(&rt).contains("O agente está respondendo"));
    says(&rt, "Um terminal está aberto");
    um.says_of_moves(|asked, _| asked.waits.clear());
    run(&mut rt, 3.0);
    says(&rt, "Mover conversa para…");
    click(&mut rt, "move-to-go");
    run(&mut rt, 1.5);
    assert_eq!(um.moves()[0].state, MoveState::Settled);
}

/// What the person chose is what is asked for, and nothing goes before that.
#[test]
fn another_account_gets_what_the_person_said() {
    for (key, whole) in [("move-to-words", false), ("move-to-whole", true)] {
        let (um, dois) = two();
        um.says_of_moves(|asked, _| {
            asked.account = Some(moe_proto::SecretText("ACCOUNT-casa".into()));
        });
        dois.says_of_moves(|_, look| {
            look.account = Some(moe_proto::SecretText("ACCOUNT-loja".into()));
        });
        let mut rt = open(&um, &dois, WIDE);
        ask(&mut rt);
        click(&mut rt, "move-to-next");
        says(&rt, "Em Dois a conta é outra");
        assert_eq!(kinds(&um, "leave_move"), 0);
        click(&mut rt, key);
        run(&mut rt, 1.5);
        let said = um.sent().into_iter().find_map(|c| match c {
            moe_proto::Command::LeaveMove { whole, .. } => Some(whole),
            _ => None,
        });
        assert_eq!(said, Some(Some(whole)), "{key}");
    }
}

#[test]
fn a_phone_does_not_show_a_whole_address() {
    let (um, dois) = two();
    dois.says_of_moves(|_, look| {
        look.account = Some(moe_proto::SecretText("ACCOUNT-loja".into()));
    });
    let mut rt = open(&um, &dois, PHONE);
    moving::look(&mut rt.state, 0, GOES.into(), 1);
    rt.state.surface = Some(moe_ui::app::Surface::MoveTo);
    run(&mut rt, 1.0);
    click(&mut rt, "move-to-next");
    says(&rt, "Em Dois a conta é outra");
    assert!(!words(&rt).contains("@example.com"), "{}", words(&rt));
}

#[test]
fn a_refusal_is_said_where_the_person_is() {
    let refused = || {
        let error = ProtoError::because(ErrorCode::Conflict, Reason::MoveFolder, "no");
        Trouble::Refuses(error)
    };
    let (um, dois) = two();
    um.trouble("leave_move", refused());
    let mut rt = open(&um, &dois, WIDE);
    ask(&mut rt);
    click(&mut rt, "move-to-go");
    assert!(has(&rt, "move-to-refused"), "{}", words(&rt));
    // And it may be tried again.
    click(&mut rt, "move-to-go");
    run(&mut rt, 1.5);
    assert_eq!(um.moves()[0].state, MoveState::Settled);

    // The person closed the question while it was being asked.
    let (um, dois) = two();
    um.trouble("leave_move", Trouble::Holds);
    let mut rt = open(&um, &dois, WIDE);
    ask(&mut rt);
    click(&mut rt, "move-to-go");
    press(&mut rt, Key::Escape);
    um.trouble("leave_move", refused());
    um.release(false);
    run(&mut rt, 1.0);
    let moved = um.moves().iter().any(|m| m.out);
    assert!(moved || words(&rt).contains("não mudou"), "{}", words(&rt));
}

/// Once it began the question does not say that it stops it, in any of its pages. The card of the conversation does, and it can.
#[test]
fn closing_the_question_once_it_began_says_so_and_the_card_stops_it() {
    for (asks, go) in [(false, "move-to-go"), (true, "move-to-words")] {
        let (um, dois) = two();
        if asks {
            dois.says_of_moves(|_, look| {
                look.account = Some(moe_proto::SecretText("ACCOUNT-loja".into()));
            });
        }
        um.trouble("leave_move", Trouble::Holds);
        let mut rt = open(&um, &dois, WIDE);
        ask(&mut rt);
        if asks {
            click(&mut rt, "move-to-next");
        }
        let cancel = |rt: &Runtime<State>| {
            let all = rt.elements();
            let it = all
                .iter()
                .find(|e| e.key.as_deref() == Some("move-to-cancel"));
            it.and_then(|e| e.label.as_ref().map(ToString::to_string))
        };
        let before = if asks { "Não mover" } else { "Cancelar" };
        assert_eq!(cancel(&rt).as_deref(), Some(before));
        click(&mut rt, go);
        says(&rt, "Começando…");
        assert_eq!(cancel(&rt).as_deref(), Some("Fechar"));
        click(&mut rt, "move-to-cancel");
        assert!(rt.state.surface.is_none());
        assert!(has(&rt, "move-told"), "{:#?}", keys(&rt));
        click(&mut rt, "move-stop");
        um.release(false);
        run(&mut rt, 2.0);
        assert!(rt.state.moving.trips.is_empty());
        assert!(
            um.moves().iter().all(|m| m.state == MoveState::Undone),
            "{:?}",
            um.moves()
        );
        assert!(dois.moves().is_empty(), "{:?}", dois.moves());
        assert!(has(&rt, &format!("composer-text-{GOES}")));
    }
}

/// What the two said is of before: with the other one out nothing begins, and it is asked again when it is back.
#[test]
fn nothing_goes_to_one_that_went_away_while_it_was_asked() {
    for page in ["move-to-go", "move-to-words"] {
        for off in [false, true] {
            let (um, dois) = two();
            if page == "move-to-words" {
                dois.says_of_moves(|_, look| {
                    look.account = Some(moe_proto::SecretText("ACCOUNT-loja".into()));
                });
            }
            let mut rt = open(&um, &dois, WIDE);
            ask(&mut rt);
            if page == "move-to-words" {
                click(&mut rt, "move-to-next");
            }
            let asked = kinds(&dois, "look_move");
            if off {
                dois.moves_off(true);
            } else {
                dois.link(Link::Reconnecting {
                    attempt: 1,
                    reason: "gone".into(),
                });
            }
            run(&mut rt, 1.0);
            assert!(!has(&rt, "move-to-words") && !has(&rt, "move-to-next"));
            says(
                &rt,
                if off {
                    "está desligado em um dos"
                } else {
                    "Dois está sem ligação agora"
                },
            );
            click(&mut rt, "move-to-go");
            assert!(!moving::go(&mut rt.state, None));
            run(&mut rt, 0.5);
            assert_eq!(kinds(&um, "leave_move"), 0, "{page}, {off}");
            assert!(um.moves().is_empty());
            if off {
                dois.moves_off(false);
            } else {
                dois.link(Link::Connected { head_seq: 1 });
            }
            run(&mut rt, 1.0);
            assert!(kinds(&dois, "look_move") > asked, "it is asked again");
            if page == "move-to-words" {
                click(&mut rt, "move-to-next");
            }
            click(&mut rt, page);
            run(&mut rt, 1.5);
            assert_eq!(um.moves()[0].state, MoveState::Settled, "{page}, {off}");
        }
    }
}

/// The person closed the question of one and asks about another when the refusal of the first comes.
#[test]
fn a_refusal_is_told_when_another_one_is_asked_about() {
    let (um, dois) = two();
    um.trouble("leave_move", Trouble::Holds);
    let mut rt = open(&um, &dois, WIDE);
    ask(&mut rt);
    click(&mut rt, "move-to-go");
    click(&mut rt, "move-to-cancel");
    click(&mut rt, "session-um-s0");
    click(&mut rt, "talk-more");
    click(&mut rt, "talk-move-to");
    says(&rt, "Mover conversa para…");
    let error = ProtoError::because(ErrorCode::Conflict, Reason::MoveFolder, "no");
    um.trouble("leave_move", Trouble::Refuses(error));
    um.release(false);
    run(&mut rt, 0.5);
    says(&rt, "A conversa não mudou de computador");
    assert!(!has(&rt, "move-to-refused"), "it is not of this one");
    assert!(rt.state.moving.before.is_some());
}

/// The origin began and its answer was lost with the line: the question closes as with the answer, and does not offer it again.
#[test]
fn the_question_closes_when_only_the_answer_was_lost() {
    for asks in [false, true] {
        let (um, dois) = two();
        if asks {
            dois.says_of_moves(|_, look| {
                look.account = Some(moe_proto::SecretText("ACCOUNT-loja".into()));
            });
        }
        um.trouble("leave_move", Trouble::FallsAfter);
        // It stops on the way, to look at the screen while it goes too.
        dois.trouble_after("put_move", 2, Trouble::Holds);
        let mut rt = open(&um, &dois, WIDE);
        ask(&mut rt);
        if asks {
            click(&mut rt, "move-to-next");
        }
        click(&mut rt, if asks { "move-to-words" } else { "move-to-go" });
        assert_eq!(um.moves().len(), 1, "it began");
        um.link(Link::Connected { head_seq: 1 });
        run(&mut rt, 3.0);
        assert!(rt.state.moving.before.is_none(), "the question is over");
        assert!(rt.state.surface.is_none());
        assert!(!has(&rt, "move-to-dialog"));
        says(&rt, "Levando para Dois");
        dois.release(false);
        run(&mut rt, 2.0);
        says(&rt, "Continua em Dois");
        assert!(!has(&rt, "move-to-dialog") && !has(&rt, "move-to-go"));
        assert_eq!(kinds(&um, "leave_move"), 1, "it is not asked for twice");
        assert_eq!(um.moves()[0].state, MoveState::Settled);
    }
}

/// The other computer is out too when the line to the origin is back: the card says that it stopped, and no question is over it.
#[test]
fn the_question_closes_when_the_answer_was_lost_and_the_other_one_is_out() {
    let (um, dois) = two();
    um.trouble("leave_move", Trouble::FallsAfter);
    let mut rt = open(&um, &dois, WIDE);
    ask(&mut rt);
    click(&mut rt, "move-to-go");
    dois.link(Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    });
    um.link(Link::Connected { head_seq: 1 });
    run(&mut rt, 3.0);
    assert!(rt.state.moving.before.is_none(), "the question is over");
    assert!(!has(&rt, "move-to-dialog"));
    says(&rt, "A mudança parou no meio");
    dois.link(Link::Connected { head_seq: 1 });
    run(&mut rt, 3.0);
    says(&rt, "Continua em Dois");
    assert_eq!(kinds(&um, "leave_move"), 1);
}

/// Each says what to do, in the words of a person.
#[test]
fn every_refusal_has_its_words() {
    use Reason::*;
    let all = [
        MoveOff,
        MoveLed,
        MoveAlready,
        MoveStays,
        MoveOtherAccount,
        MoveUnknownAccount,
        MoveFolder,
        MoveOtherRepository,
        MoveNotForHere,
        MovePackageBad,
        MoveNoRoom,
        MoveEngineFile,
        MoveProof,
        MoveWrongState,
    ];
    let mut said = Vec::new();
    for reason in all {
        let (um, dois) = two();
        let error = ProtoError::because(ErrorCode::Conflict, reason, "in the words of a program");
        um.trouble("leave_move", Trouble::Refuses(error));
        let mut rt = open(&um, &dois, WIDE);
        ask(&mut rt);
        click(&mut rt, "move-to-go");
        let elements = rt.elements();
        let of = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("move-to-refused"));
        let words = of.and_then(|e| e.text.clone());
        let words = words
            .unwrap_or_else(|| panic!("{reason:?} is not said"))
            .to_string();
        for bad in [
            "of a program",
            "why-move",
            "pacote",
            "recibo",
            "prova",
            "commit",
            "worktree",
            "repositório",
        ] {
            assert!(!words.to_lowercase().contains(bad), "{reason:?}: {words}");
        }
        assert!(
            !said.contains(&words),
            "{reason:?} says what another says: {words}"
        );
        said.push(words);
    }
}

/// What was written is there, cannot be changed or sent while it is held, and is there again when the move is given up.
#[test]
fn what_was_written_stays_and_is_locked() {
    let (um, dois) = two();
    dois.trouble_after("put_move", 2, Trouble::Holds);
    let mut rt = open(&um, &dois, WIDE);
    click(&mut rt, &format!("session-{GOES}"));
    let field = format!("composer-text-{GOES}");
    rt.click(&field);
    rt.key(KeyEvent::from(Key::Text("Depois olhe a loja".into())));
    run(&mut rt, 0.3);
    click(&mut rt, "talk-more");
    click(&mut rt, "talk-move-to");
    click(&mut rt, "move-to-go");
    run(&mut rt, 0.5);
    says(&rt, "Levando para Dois");
    says(&rt, "42%");
    let draft = |rt: &Runtime<State>| {
        let of = rt.state.model.of(GOES);
        of.draft().map(|d| d.text.text.clone()).unwrap_or_default()
    };
    assert_eq!(draft(&rt), "Depois olhe a loja");
    rt.click(&field);
    rt.key(KeyEvent::from(Key::Text("!!".into())));
    press(&mut rt, Key::Enter);
    assert_eq!(draft(&rt), "Depois olhe a loja", "it is locked");
    assert!(!has(&rt, "composer-send"));
    assert!(um.wrote().is_empty(), "{:?}", um.wrote());
    click(&mut rt, "move-stop");
    dois.release(false);
    run(&mut rt, 2.0);
    assert_eq!(draft(&rt), "Depois olhe a loja");
    assert!(has(&rt, "composer-send"), "{:#?}", keys(&rt));
}

/// Beside another one, and not the one that is written in.
#[test]
fn it_is_locked_in_a_tab_that_is_not_the_active_one() {
    let (um, dois) = two();
    let mut rt = open(&um, &dois, (1600.0, 900.0));
    click(&mut rt, &format!("session-{GOES}"));
    let all = rt.elements();
    let row = all
        .iter()
        .find(|e| e.key.as_deref() == Some("session-um-s0"));
    let [x, y, w, h] = row.expect("it is listed").rect;
    rt.physical_input(PhysicalInput::Modifiers(Mods::CMD));
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    run(&mut rt, 0.6);
    assert_eq!(rt.state.model.open.as_deref(), Some("um-s0"));
    assert!(has(&rt, &format!("composer-text-{GOES}")));
    // Another window takes it.
    um.has_move(left(true, MoveState::Packed, GOES));
    um.led_by_another("m-1", true);
    run(&mut rt, 1.0);
    assert!(has(&rt, "composer-locked"), "{:#?}", keys(&rt));
    assert!(!has(&rt, &format!("composer-text-{GOES}")));
    assert!(
        has(&rt, "composer-text-um-s0"),
        "the other one is written in"
    );
    // That window ends with it in the middle.
    um.leader_goes("m-1");
    um.led_by_another("m-1", false);
    run(&mut rt, 1.0);
    says(&rt, "A mudança parou no meio");
}

/// What changes in a machine that is not the one in use is there when the person gets to it.
#[test]
fn it_is_known_of_a_machine_that_is_not_in_use() {
    let (um, dois) = two();
    dois.has_move(left(true, MoveState::Packed, "dois-s1"));
    let mut rt = open(&um, &dois, WIDE);
    assert_eq!(rt.state.model.connection, 0);
    says(&rt, "parada");
    dois.led_by_another("m-1", true);
    run(&mut rt, 1.0);
    says(&rt, "mudando");
    dois.led_by_another("m-1", false);
    run(&mut rt, 1.0);
    click(&mut rt, "m1-session-dois-s1");
    run(&mut rt, 1.0);
    says(&rt, "A mudança parou no meio");
}

/// Nobody forgets one that stopped: it is in the list, in the inbox and at the start, and with the switch off too.
#[test]
fn one_that_stopped_is_told_everywhere() {
    for on in [true, false] {
        let (um, dois) = two();
        um.has_move(left(true, MoveState::Packed, GOES));
        um.moves_off(!on);
        let mut rt = open(&um, &dois, WIDE);
        says(&rt, "parada");
        click(&mut rt, &format!("rail-{SHOP}"));
        click(&mut rt, "go-inbox");
        says(&rt, "Terminar a mudança");
        click(&mut rt, &format!("session-{GOES}"));
        says(&rt, "Até terminar, ninguém responde nesta conversa");
        assert!(has(&rt, "move-back"));
        click(&mut rt, "move-back");
        run(&mut rt, 2.0);
        assert!(!words(&rt).contains("A mudança parou no meio"), "{on}");
        assert!(has(&rt, &format!("composer-text-{GOES}")));
    }
}

#[test]
fn after_the_origin_closed_there_is_only_the_end() {
    let (um, dois) = two();
    um.has_move(left(true, MoveState::Moved, GOES));
    let mut rt = open(&um, &dois, WIDE);
    click(&mut rt, &format!("session-{GOES}"));
    says(&rt, "Não dá mais para trazer de volta");
    assert!(!has(&rt, "move-back"));
}

#[test]
fn the_names_that_stay_are_drawn_as_they_are_seen() {
    let (um, dois) = two();
    um.says_of_moves(|asked, _| {
        asked.stays = (1..=5_000).map(|n| format!("fotos/{n:04}.png")).collect();
    });
    let mut rt = open(&um, &dois, WIDE);
    ask(&mut rt);
    says(&rt, "5000 itens ficam aqui");
    assert!(!has(&rt, "move-to-names"));
    click(&mut rt, "move-to-stays");
    assert!(has(&rt, "stays-0"));
    let drawn = keys(&rt).iter().filter(|k| k.starts_with("stays-")).count();
    assert!(drawn < 60, "{drawn} names are drawn");
}

/// It came with its summary, to a computer without its agent: the person chooses who goes on before the first message fails.
#[test]
fn the_box_says_that_the_agent_is_not_here() {
    let (um, dois) = two();
    um.has_move(left(false, MoveState::Open, GOES));
    um.engine("claude", false, false);
    let mut rt = open(&um, &dois, WIDE);
    click(&mut rt, "session-um-s2");
    assert!(!has(&rt, "composer-lacks"), "this one was always here");
    click(&mut rt, &format!("session-{GOES}"));
    says(&rt, "Este computador não tem o Claude Code.");
    click(&mut rt, "composer-lacks-choose");
    assert_eq!(rt.state.surface, Some(moe_ui::app::Surface::Model));
}

#[test]
fn the_search_has_it_as_the_menu_has() {
    for on in [true, false] {
        let (um, dois) = two();
        um.moves_off(!on);
        let mut rt = open(&um, &dois, WIDE);
        click(&mut rt, &format!("session-{GOES}"));
        click(&mut rt, "search");
        rt.key(KeyEvent::from(Key::Text("Mover para".into())));
        run(&mut rt, 1.0);
        let row = "commands-option-session-move-to";
        assert_eq!(has(&rt, row), on, "{:#?}", keys(&rt));
        if on {
            click(&mut rt, row);
            says(&rt, "Mover conversa para…");
        }
    }
}
