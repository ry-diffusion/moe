//! The manager and the other panels of card MOE-1221: what each does with the Host, and that every state of it is drawn and keeps the rules of the
//! screens.

use moe_core::tiles::Pane;
use moe_kit::check::broken;
use moe_kit::{WINDOW, WINDOW_MIN};
use moe_proto::Command;
use moe_proto::client::Link;
use moe_rune::app::{State, Surface, app};
use moe_rune::bare::Bare;
use moe_rune::beside::Ask;
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::load::LoadError;
use moe_rune::model::Event;
use moe_rune::panel::show;
use moe_rune::parts::part;
use moe_rune::writes::End;
use rune::{Env, Runtime};

fn opened(scenario: Scenario) -> (TestHost, Bare) {
    let host = TestHost::new(scenario);
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.send(Event::Open("s0".into()));
    (host, w)
}

// ---- drawn ----

fn run(rt: &mut Runtime<State>, secs: f64) {
    const FRAME: f64 = 1.0 / 30.0;
    for _ in 0..(secs / FRAME) as usize {
        rt.frame(FRAME);
    }
}

/// This panel over this Host, in both windows and both themes: after `secs` each of `parts` is there and no rule of the screens is broken.
#[track_caller]
fn drawn(pane: Pane, scenario: Scenario, secs: f64, then: fn(&mut State), parts: &[&str]) {
    looked(pane, scenario, None, secs, then, parts);
}

#[track_caller]
fn looked(
    pane: Pane,
    scenario: Scenario,
    link: Option<Link>,
    secs: f64,
    then: fn(&mut State),
    parts: &[&str],
) {
    for (size, dark) in [(WINDOW, false), (WINDOW_MIN, true)] {
        let host = TestHost::new(scenario).at_rest();
        let mut rt = app(window(vec![host.named("a")])).headless_runtime(size, Env::new(dark, 1.0));
        run(&mut rt, 0.5);
        rt.click("session-s0");
        run(&mut rt, 0.5);
        if let Some(link) = link.clone() {
            host.link(link);
        }
        rt.update(|s, _| {
            show(s, pane);
            then(s);
        });
        run(&mut rt, secs);
        let at = format!("{pane:?} in {scenario:?}, {size:?}");
        let has = |p: &str| {
            let all = rt.elements();
            all.iter().any(|e| {
                e.key.as_deref() == Some(p) || e.text.as_deref().is_some_and(|t| t.contains(p))
            })
        };
        for p in parts {
            assert!(has(p), "{at}: no {p}");
        }
        let found = broken(&rt, part);
        assert!(found.is_empty(), "{at}: {found:#?}");
    }
}

fn gone() -> Link {
    Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    }
}

// ---- the manager ----

#[test]
fn a_process_ends_only_after_a_yes_and_the_result_is_told() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    let owners = &w.model.beside.used().expect("nothing is known").owners;
    let cargo = owners[1].processes[1].clone();
    w.end_process(&cargo, 2);
    assert_eq!(w.surface, Some(Surface::Doubt));
    assert!(host.wrote().is_empty(), "nothing before the answer");
    w.yes();
    let wrote = host.wrote();
    assert!(matches!(&wrote[..], [Command::EndProcess { pid: 201, name }] if name == "cargo"));
    assert!(matches!(w.model.notices[0].end, End::Done { .. }));
    assert_eq!(w.told("2 de 2 encerrados"), 1);
    let owners = &w.model.beside.used().unwrap().owners;
    assert_eq!(owners[1].processes.len(), 1, "it is asked for again");
}

#[test]
fn a_question_left_without_an_answer_does_nothing() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    let tree = w.model.beside.used().unwrap().worktrees[1].clone();
    w.remove_worktree(&tree);
    w.surface = None;
    w.turn();
    assert!(host.wrote().is_empty());
}

#[test]
fn a_worktree_goes_after_a_yes_and_a_refusal_says_why() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    let tree = w.model.beside.used().unwrap().worktrees[1].clone();
    w.remove_worktree(&tree);
    w.yes();
    assert!(matches!(
        host.wrote()[..],
        [Command::RemoveWorktree { card: 13 }]
    ));
    assert_eq!(w.model.beside.used().unwrap().worktrees.len(), 1);
    host.set(Scenario::BesideFails);
    w.remove_worktree(&tree);
    w.yes();
    assert_eq!(w.told("O worktree não foi apagado"), 1);
    assert_eq!(w.told("O worktree tem mudanças sem commit."), 1);
}

#[test]
fn the_folders_are_measured_only_when_the_person_asks() {
    let (_, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    w.wait(10.0);
    assert!(w.model.beside.disk().is_none());
    w.measure();
    assert_eq!(w.model.beside.disk().unwrap().builds.len(), 2);
}

#[test]
fn a_session_stops_from_the_manager_after_a_yes() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    let owner = w.model.beside.used().unwrap().owners[1].clone();
    w.stop_owner(&owner);
    assert!(host.wrote().is_empty());
    w.yes();
    assert!(matches!(&host.wrote()[..], [Command::Stop { session_id, .. }] if session_id == "s0"));
}

#[test]
fn the_manager_is_drawn_in_every_state() {
    let nothing: fn(&mut State) = |_| {};
    let all = Pane::Resources;
    let lines = ["use-total", "use-session-s0", "worktree-13", "use-measure"];
    drawn(all, Scenario::Beside, 1.0, nothing, &lines);
    let open = |s: &mut State| {
        for key in ["session-s0", "stray-400"] {
            s.inside.manager.open.insert(key.into());
        }
    };
    drawn(all, Scenario::Beside, 1.0, open, &["process-202"]);
    drawn(all, Scenario::BesideEmpty, 1.0, nothing, &["use-empty"]);
    drawn(all, Scenario::BesideNoAnswer, 12.0, nothing, &["use-slow"]);
    let failed = ["use-failed", "beside-retry"];
    drawn(all, Scenario::BesideFails, 1.0, nothing, &failed);
    looked(
        all,
        Scenario::Beside,
        Some(gone()),
        1.0,
        nothing,
        &["use-failed"],
    );
}

#[test]
fn what_was_read_stays_when_the_link_is_lost_and_comes_again_with_it() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    host.link(gone());
    w.wait(5.0);
    assert!(w.model.beside.used().is_some());
    w.act("panel-manager");
    w.act("panel-side");
    let error = |w: &Bare| {
        let slot = w.model.beside.get(&Ask::Side("s0".into()));
        slot.unwrap().load.error().cloned()
    };
    assert_eq!(error(&w), Some(LoadError::Offline));
    host.link(Link::Connected { head_seq: 0 });
    w.wait(1.0);
    assert_eq!(error(&w), None);
}

// ---- the chat beside ----

#[test]
fn a_message_goes_beside_and_its_answer_comes_there() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-side");
    assert_eq!(w.model.beside.side("s0"), None, "nobody wrote yet");
    w.say_beside("  O que é o carrinho? ");
    let wrote = host.wrote();
    assert!(
        matches!(&wrote[..], [Command::SendSideChat { session_id, message }]
        if session_id == "s0" && message == "O que é o carrinho?")
    );
    assert_eq!(w.beside(), "", "the box is empty again");
    let side = w
        .model
        .beside
        .side("s0")
        .expect("it has no session")
        .to_string();
    assert!(w.model.conversations[&side].load.shown().is_some());
    assert_eq!(w.model.open.as_deref(), Some("s0"), "the main one stays");
}

#[test]
fn what_the_host_refuses_stays_in_the_box() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-side");
    host.set(Scenario::BesideFails);
    w.say_beside("Oi");
    assert_eq!(w.beside(), "Oi");
    assert_eq!(w.told("A conversa ao lado ainda está respondendo."), 1);
    host.link(gone());
    w.turn();
    w.say_beside("Oi de novo");
    assert_eq!(w.beside(), "Oi de novo", "nor what was not sent");
}

#[test]
fn nothing_is_sent_beside_without_words() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-side");
    w.say_beside("   ");
    assert!(host.wrote().is_empty());
}

#[test]
fn the_chat_beside_is_drawn_in_every_state() {
    let nothing: fn(&mut State) = |_| {};
    let all = Pane::Side;
    drawn(
        all,
        Scenario::Beside,
        1.0,
        nothing,
        &["Uma conversa", "side-send"],
    );
    drawn(all, Scenario::BesideNoAnswer, 12.0, nothing, &["side-slow"]);
    drawn(all, Scenario::BesideFails, 1.0, nothing, &["side-failed"]);
    looked(
        all,
        Scenario::Beside,
        Some(gone()),
        1.0,
        nothing,
        &["side-failed"],
    );
}
