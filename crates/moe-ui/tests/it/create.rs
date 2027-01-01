//! An app made from an idea, with nothing drawn (ADR 0158): the plan, the yes, the steps left to the person, and what a remote connection
//! cannot do.

use moe_proto::Command;
use moe_proto::client::Link;
use moe_ui::app::Connection;
use moe_ui::bare::Bare;
use moe_ui::fixture::{Scenario, TestHost, window};
use moe_ui::model::{Event as Do, Patience};

const IDEA: &str = "um jogo no Roblox";
const MADE: &str = "/exemplo/jogo-de-ia";

fn open(host: &TestHost) -> Bare {
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.send(Do::Open("s0".into()));
    w.act("create-app");
    w
}

#[test]
fn from_another_computer_it_is_there_and_off_with_why() {
    let host = TestHost::new(Scenario::Ready);
    let remote = Connection {
        open_host: None,
        peer: None,
        ..host.named("a")
    };
    let w = Bare::new(window(vec![remote]));
    let action = moe_ui::actions::find("create-app").unwrap();
    assert!(action.is_listed(&w));
    let why = action.blocked(&w).unwrap();
    assert_eq!(why, "Só dá para fazer no computador onde o Moe roda.");
}

#[test]
fn an_idea_becomes_a_plan_a_project_and_its_steps() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = open(&host);
    assert!(w.model.create.shown && w.model.open.is_none());
    w.see_plan("   ");
    assert!(w.model.create.plan.load.is_idle(), "there is no idea yet");
    w.see_plan(IDEA);
    let plan = w.model.create.plan.shown().unwrap().clone();
    assert_eq!(plan.name, "jogo-de-ia");
    assert!(host.wrote().is_empty(), "a plan writes nothing");

    w.send(Do::CreateIn("/outra".into()));
    let parent = w.model.create.plan.shown().unwrap().parent.clone();
    assert_eq!(parent, "/outra", "the plan is made again for the folder");
    w.send(Do::CreateIn("/exemplo".into()));

    // What is left and comes back is as it was.
    w.send(Do::Open("s0".into()));
    assert!(!w.model.create.shown);
    w.act("create-app");
    assert!(w.model.create.plan.shown().is_some());

    w.confirm_plan();
    w.wait(0.1);
    let create = Command::CreateProject {
        idea: IDEA.into(),
        parent: "/exemplo".into(),
        name: "jogo-de-ia".into(),
    };
    assert_eq!(host.wrote().last(), Some(&create));
    let done = w.model.create.done.as_ref().unwrap();
    assert_eq!(done.project, MADE);
    let setup = w.model.create.setup.shown().unwrap();
    let left = setup
        .steps
        .iter()
        .filter(|s| w.model.create.left(s))
        .count();
    assert_eq!((setup.steps.len(), left), (4, 3));

    // Looked at again while something is left.
    host.set(Scenario::SetupFails);
    w.wait(2.5);
    assert!(w.model.create.setup.load.error().is_some());
    assert!(
        w.model.create.setup.shown().is_some(),
        "what was seen stays"
    );

    w.send(Do::Board(MADE.into()));
    assert!(!w.model.create.shown);
}

#[test]
fn a_refused_project_keeps_the_plan_and_says_why() {
    let host = TestHost::new(Scenario::Refuses);
    let mut w = open(&host);
    w.see_plan(IDEA);
    w.confirm_plan();
    w.wait(0.1);
    assert!(w.model.create.done.is_none());
    assert!(w.model.create.plan.shown().is_some());
    assert_eq!(w.model.notices.len(), 1);
    w.send(Do::EditIdea);
    assert!(w.model.create.plan.load.is_idle());
    assert_eq!(w.create.idea.text, IDEA);
}

#[test]
fn the_plan_waits_fails_and_comes_back_with_the_connection() {
    let host = TestHost::new(Scenario::PlanNoAnswer);
    let mut w = open(&host);
    w.see_plan(IDEA);
    w.wait(1.0);
    assert_eq!(w.model.create.plan.patience, Patience::Waiting);
    w.wait(10.0);
    assert_eq!(w.model.create.plan.patience, Patience::Slow);

    host.link(Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    });
    w.turn();
    assert!(w.model.create.plan.load.is_offline());
    host.set(Scenario::PlanFails);
    host.link(Link::Connected { head_seq: 1 });
    w.wait(0.1);
    assert!(w.model.create.plan.load.error().is_some());
    host.set(Scenario::Ready);
    w.see_plan(IDEA);
    assert!(w.model.create.plan.shown().is_some());
}

#[test]
fn after_leaving_the_steps_of_an_app_the_next_one_starts_from_an_empty_idea() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = open(&host);
    w.create.idea = rune::TextEdit::new(IDEA);
    w.see_plan(IDEA);
    w.confirm_plan();
    w.wait(0.1);
    assert!(w.model.create.done.is_some());

    w.send(Do::Open("s0".into()));
    w.act("create-app");
    assert!(w.model.create.shown && w.model.create.done.is_none());
    assert!(w.model.create.plan.load.is_idle());
    assert!(w.create.idea.text.is_empty());

    w.see_plan("um site para a loja");
    w.confirm_plan();
    w.wait(0.1);
    assert_eq!(host.wrote().len(), 2);
    assert!(w.model.create.done.is_some());

    // The board of what was made is a way out too.
    w.send(Do::Board(MADE.into()));
    w.act("create-app");
    assert!(w.model.create.done.is_none());
}

#[test]
fn the_steps_are_read_again_when_the_connection_comes_back() {
    let host = TestHost::new(Scenario::SetupNoAnswer);
    let mut w = open(&host);
    w.see_plan(IDEA);
    w.confirm_plan();
    w.wait(0.1);
    host.link(Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    });
    w.turn();
    assert!(w.model.create.setup.load.is_offline());
    host.set(Scenario::Ready);
    host.link(Link::Connected { head_seq: 1 });
    w.wait(0.1);
    assert!(w.model.create.setup.shown().is_some());
}

#[test]
fn a_new_plan_that_is_refused_keeps_the_one_of_before_and_says_why() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = open(&host);
    w.see_plan(IDEA);
    host.set(Scenario::PlanFails);
    w.send(Do::CreateIn("/outra".into()));
    assert!(w.model.create.plan.load.error().is_some());
    assert_eq!(w.model.create.plan.shown().unwrap().parent, "/exemplo");
}

#[test]
fn a_step_moe_runs_is_typed_in_a_shell_of_the_orchestrator() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = open(&host);
    w.see_plan(IDEA);
    w.confirm_plan();
    w.wait(0.1);
    let chat = w.model.create.done.as_ref().unwrap().session_id.clone();
    w.run_step("serve", "rojo serve");
    w.wait(0.1);
    let tab = w
        .model
        .create
        .run
        .as_ref()
        .and_then(|r| r.tab.clone())
        .unwrap();
    let wrote = host.wrote();
    let opened = |c: &Command| matches!(c, Command::TermOpen { session_id: Some(s), title: Some(t), .. } if *s == chat && t == "rojo serve");
    assert!(wrote.iter().any(opened), "{wrote:?}");
    // "rojo serve" and Return, in base64.
    let typed = Command::TermInput {
        tab: tab.clone(),
        data: "cm9qbyBzZXJ2ZQ0=".into(),
    };
    assert_eq!(wrote.last(), Some(&typed));
    w.stop_step();
    let stop = Command::TermInput {
        tab,
        data: "Aw==".into(),
    };
    assert_eq!(host.wrote().last(), Some(&stop));
    assert!(w.model.create.run.is_none());
}
