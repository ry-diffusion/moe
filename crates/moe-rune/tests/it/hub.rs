//! The Hub (ADR 0198) with nothing drawn (ADR 0158): how it is reached, what a button says, the line where the person stopped and the
//! conversations from before.

use moe_proto::Command;
use moe_rune::app::{State, Surface, app};
use moe_rune::bare::Bare;
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::model::Event as Do;
use rune::{Env, Runtime};

fn start(scenario: Scenario) -> (TestHost, Bare) {
    let host = TestHost::new(scenario);
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.turn();
    (host, w)
}

#[test]
fn the_hub_is_opened_from_anywhere_and_what_was_read_is_told() {
    let (host, mut w) = start(Scenario::Hub);
    assert!(w.model.open.is_none() || w.model.open.as_deref() != Some("s0"));
    w.act("hub-open");
    w.wait(0.1);
    assert_eq!(w.model.open.as_deref(), Some("s0"));
    let line = w.model.hub_line.expect("the line where the person stopped");
    let marks: Vec<_> = host
        .wrote()
        .into_iter()
        .filter(|c| matches!(c, Command::MarkHubSeen { .. }))
        .collect();
    assert_eq!(
        marks,
        [Command::MarkHubSeen {
            session_id: "s0".into(),
            upto: line + 2
        }],
        "once"
    );
    assert!(w.model.notices.is_empty(), "nothing is said of it");
}

#[test]
fn nothing_new_draws_no_line_and_an_empty_hub_marks_nothing() {
    for scenario in [Scenario::HubWaits, Scenario::HubEmpty] {
        let (host, mut w) = start(scenario);
        w.act("hub-open");
        w.wait(0.1);
        assert_eq!(w.model.hub_line, None, "{scenario:?}");
        assert!(
            !host
                .wrote()
                .iter()
                .any(|c| matches!(c, Command::MarkHubSeen { .. }))
        );
    }
}

#[test]
fn the_conversations_from_before_are_in_the_menu_of_the_hub() {
    let (_, mut w) = start(Scenario::Hub);
    let old = moe_rune::actions::find("hub-old-chats").unwrap();
    w.send(Do::Open("s1".into()));
    assert!(!old.is_listed(&w), "only in the Hub");
    w.act("hub-open");
    assert!(old.is_listed(&w));
    w.act("hub-old-chats");
    assert_eq!(w.surface, Some(Surface::OldChats));
}

#[test]
fn a_new_conversation_is_never_one_about_no_project() {
    let (host, mut w) = start(Scenario::Hub);
    w.act("hub-open");
    let bot = moe_rune::actions::find("chat-bot").unwrap();
    assert!(!bot.is_listed(&w));
    w.act("session-new");
    w.wait(0.1);
    let cwd = host.wrote().into_iter().find_map(|c| match c {
        Command::NewSession { cwd, .. } => Some(cwd),
        _ => None,
    });
    assert_eq!(
        cwd.as_deref(),
        Some(""),
        "the Host's own folder, not the one of the chats"
    );
}

fn drawn(scenario: Scenario, size: (f32, f32)) -> (TestHost, Runtime<State>) {
    let host = TestHost::new(scenario);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime(size, Env::new(false, 1.0));
    run(&mut rt);
    (host, rt)
}

fn run(rt: &mut Runtime<State>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn there(rt: &Runtime<State>, key: &str) -> bool {
    let all = rt.elements();
    all.iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

#[test]
fn a_button_of_a_post_says_it_to_the_message_it_is_under() {
    let (host, mut rt) = drawn(Scenario::HubWaits, (1280.0, 900.0));
    rt.click("rail-hub");
    run(&mut rt);
    assert!(there(&rt, "post-card-2") && there(&rt, "post-open-5"));
    assert!(
        !there(&rt, "post-option-3-0"),
        "an answered post has no buttons"
    );
    rt.click("post-option-2-1");
    run(&mut rt);
    let answer = Command::ReplyInGroup {
        session_id: "s0".into(),
        index: 2,
        message: "Esperar amanhã".into(),
    };
    assert!(host.wrote().contains(&answer), "{:?}", host.wrote());
}

#[test]
fn on_a_phone_the_hub_is_a_place_of_the_bar_beside_the_projects() {
    let (_, mut rt) = drawn(Scenario::Hub, (390.0, 844.0));
    rt.click("nav-hub");
    run(&mut rt);
    assert_eq!(rt.state.model.open.as_deref(), Some("s0"));
    assert!(there(&rt, "nav-bar") && there(&rt, "hub-new") && there(&rt, "composer"));
    rt.click("nav-projects");
    run(&mut rt);
    assert!(there(&rt, "projects"));
}

/// Card MOE-1343: what the list has is of the projects, so the Hub has the whole window, and out of it the list is as it was left.
#[test]
fn the_list_hides_in_the_hub_and_is_as_it_was_out_of_it() {
    let (_, mut rt) = drawn(Scenario::Hub, (1280.0, 900.0));
    assert!(there(&rt, "sidebar") && there(&rt, "rail-hub"));
    rt.click("rail-hub");
    run(&mut rt);
    assert!(
        !there(&rt, "sidebar") && there(&rt, "rail-hub"),
        "and the way out stays"
    );
    // On a Mac the window's own buttons stand in the column, and Rune is told how much room they need: it is the only one to size it.
    let told = |rt: &Runtime<State>| rt.titlebar_set().titlebar;
    let column = cfg!(target_os = "macos").then_some(moe_kit::values::TITLEBAR_COLUMN);
    assert_eq!(told(&rt), column);
    rt.click("rail-home");
    run(&mut rt);
    assert_eq!(told(&rt), None);
    assert!(there(&rt, "sidebar"));
    // Asked for in the Hub, it is there the next time too.
    rt.click("rail-hub");
    run(&mut rt);
    rt.click("sidebar-toggle");
    run(&mut rt);
    assert!(there(&rt, "sidebar"));
    let kept = rt.state.seen().pages.expect("the list came");
    let mut again = window(vec![TestHost::new(Scenario::Hub).named("a")]);
    moe_rune::kept::read(&mut again, &kept);
    assert!(again.side_in_hub && !again.sidebar_hidden);
}

#[test]
fn every_project_is_a_member_and_the_bar_keeps_only_what_the_hub_does() {
    let (_, mut rt) = drawn(Scenario::Hub, (1280.0, 900.0));
    rt.click("rail-hub");
    run(&mut rt);
    let members = rt.state.model.members().and_then(|f| f.shown());
    let names: Vec<_> = members.into_iter().flat_map(|g| &g.members).collect();
    assert_eq!(
        names.len(),
        6,
        "the person, the companion and every project"
    );
    assert!(there(&rt, "conversation-find") && there(&rt, "group-members"));
    for gone in ["conversation-plan", "detail", "panels", "folder-open"] {
        assert!(!there(&rt, gone), "{gone}");
    }
}

#[test]
fn the_middle_of_a_long_talk_between_two_projects_is_behind_one_line() {
    let (_, mut rt) = drawn(Scenario::HubTalk, (1280.0, 900.0));
    rt.click("rail-hub");
    run(&mut rt);
    let fold = rt
        .elements()
        .into_iter()
        .find_map(|e| e.key.filter(|k| k.starts_with("hub-more-")));
    let fold = fold.expect("the line that holds the middle");
    rt.click(&fold);
    run(&mut rt);
    assert!(!there(&rt, &fold));
}

/// MOE-1400: who is called in a message is a chip that opens their conversation, and a quote has only its words.
#[test]
fn who_is_called_in_the_hub_is_a_way_to_them() {
    let (_, mut rt) = drawn(Scenario::HubTalk, (1280.0, 1400.0));
    rt.click("rail-hub");
    run(&mut rt);
    let all = rt.elements();
    let called = |id: &str| {
        let to = format!("who:{id}");
        all.iter()
            .filter(|e| e.role == "link" && e.key.as_deref() == Some(to.as_str()))
            .count()
    };
    // One in what the person asked, one in what they were told.
    assert_eq!(called("project:/exemplo/proj-a"), 2);
    assert_eq!(called("project:/exemplo/proj-b"), 1);
    assert_eq!(called("you"), 1, "by the first name of the account");
    let said: Vec<_> = all.iter().filter_map(|e| e.text.clone()).collect();
    assert!(
        said.iter()
            .any(|t| t == "O menu recolhido NavLink, é bug ou é de prop…"),
        "{said:?}"
    );
}
