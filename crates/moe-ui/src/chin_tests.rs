//! A choice shows at once, goes back when it is refused, and stays while the Host says of itself what it did.

use moe_proto::Command;

use crate::bare::Bare;
use crate::fixture::{Scenario, TestHost, window};
use crate::model::Event;

fn on(host: &TestHost) -> Bare {
    let mut w = Bare::new(window(vec![host.named("Exemplo")]));
    w.send(Event::Open("s0".into()));
    w.turn();
    w.turn();
    w
}

fn mode(w: &Bare) -> String {
    w.model.offers().unwrap().perm_mode.clone()
}

fn set_mode(mode: &str) -> Event {
    Event::Write(Command::SetPermMode {
        session_id: "s0".into(),
        mode: mode.into(),
    })
}

fn set_model(model: &str, effort: Option<&str>) -> Event {
    Event::Write(Command::SetSessionModel {
        session_id: "s0".into(),
        agent: None,
        model: Some(model.into()),
        effort: effort.map(Into::into),
        script: None,
        stop: false,
    })
}

#[test]
fn a_choice_shows_at_once_and_goes_back_when_it_is_refused() {
    let host = TestHost::new(Scenario::HoldsWrites);
    let mut w = on(&host);
    assert_eq!(mode(&w), "default");
    w.send(set_mode("plan"));
    w.send(set_model("leve", None));
    assert_eq!(mode(&w), "plan");
    assert_eq!(w.model.offers().unwrap().model.as_deref(), Some("leve"));
    host.set(Scenario::Refuses);
    host.release(false);
    w.turn();
    assert_eq!(mode(&w), "default");
    assert_eq!(w.model.offers().unwrap().model.as_deref(), Some("grande"));
    assert_eq!(w.told("O modo não foi trocado"), 1);
    assert_eq!(w.told("O modelo não foi trocado"), 1);
}

#[test]
fn what_was_taken_does_not_flash_back_before_the_host_is_read_again() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = on(&host);
    w.send(set_mode("plan"));
    for _ in 0..4 {
        assert_eq!(mode(&w), "plan");
        w.turn();
    }
    assert!(w.model.pending.is_empty());
}

#[test]
fn a_choice_for_one_conversation_is_not_shown_in_another() {
    let host = TestHost::new(Scenario::HoldsWrites);
    let mut w = on(&host);
    w.send(set_mode("plan"));
    w.send(Event::Open("s1".into()));
    w.turn();
    assert_eq!(mode(&w), "default");
    w.send(Event::Open("s0".into()));
    w.turn();
    assert_eq!(mode(&w), "plan");
}

#[test]
fn where_the_tasks_run_is_read_with_the_conversation_and_changes_at_once() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = on(&host);
    let project = w.model.project_here().expect("a project of the list");
    assert!(w.model.places[&project].load.shown().is_some());
    assert_eq!(w.model.here().unwrap().task_machine(), None);
    let to = |machine: Option<&str>| {
        Event::Write(Command::SetTaskPlace {
            project: project.clone(),
            machine: machine.map(Into::into),
        })
    };
    host.set(Scenario::HoldsWrites);
    w.send(to(Some("oficina")));
    assert_eq!(w.model.here().unwrap().task_machine(), Some("oficina"));
    host.set(Scenario::Ready);
    host.release(false);
    w.turn();
    assert_eq!(w.model.here().unwrap().task_machine(), Some("oficina"));
    w.send(to(None));
    w.turn();
    assert_eq!(w.model.here().unwrap().task_machine(), None);
}

#[test]
fn an_account_that_sleeps_can_be_woken() {
    let host = TestHost::new(Scenario::Asleep);
    let mut w = on(&host);
    let asleep = |w: &Bare| w.model.about.as_ref().unwrap().asleep_until.is_some();
    assert!(asleep(&w));
    w.send(Event::Write(Command::WakeSession {
        session_id: "s0".into(),
    }));
    w.turn();
    assert!(!asleep(&w));
}

#[test]
fn a_conversation_that_opens_before_the_projects_are_known_reads_the_machines_after() {
    let host = TestHost::new(Scenario::Ready);
    let mut state = window(vec![host.named("Exemplo")]);
    state.open_first = Some("s0".into());
    let mut w = Bare::new(state);
    for _ in 0..4 {
        w.turn();
    }
    let project = w.model.project_here().expect("a project of the list");
    assert!(w.model.places[&project].load.shown().is_some());
}
