//! The members of a group chat, who is typing there, and a conversation that starts by calling a bot, with nothing drawn (ADR 0158).

use moe_proto::client::Link;
use moe_proto::{Command, Event};
use moe_rune::app::Surface;
use moe_rune::bare::Bare;
use moe_rune::fixture::{Scenario, TestHost, session, window};
use moe_rune::load::{Load, LoadError};
use moe_rune::model::{Event as Do, Patience, Read};

fn open(host: &TestHost) -> Bare {
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.send(Do::Open("s0".into()));
    w.turn();
    w
}

fn down() -> Link {
    Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    }
}

fn names(w: &Bare) -> Vec<(String, bool)> {
    let group = w.model.members().and_then(|f| f.shown());
    let all = group.into_iter().flat_map(|g| &g.members);
    all.map(|m| (m.name.clone(), m.working)).collect()
}

#[test]
fn the_members_of_a_group_come_with_it_and_again_when_someone_stops() {
    let host = TestHost::new(Scenario::Group);
    let mut w = open(&host);
    let all = [("Eu", false), ("Fujoshi", false), ("proj-a", true)];
    assert_eq!(names(&w), all.map(|(n, on)| (n.to_string(), on)));
    // Another answer, which is only seen if it is asked again.
    host.set(Scenario::GroupFails);
    host.emit(Event::SessionUpserted {
        session: session(1),
    });
    w.wait(0.1);
    let failed = w.model.members().and_then(|f| f.load.error().cloned());
    assert_eq!(failed, Some(LoadError::Refused("falha de exemplo".into())));
    assert_eq!(names(&w).len(), 3, "what was known stays");

    host.set(Scenario::Group);
    w.send(Do::Again(Read::Group("s0".into())));
    assert!(w.model.members().unwrap().load.error().is_none());
}

#[test]
fn a_conversation_that_is_no_group_has_no_members() {
    let host = TestHost::new(Scenario::Ready);
    let w = open(&host);
    assert!(w.model.members().is_none());
    let toggle = moe_rune::actions::find("group-members").unwrap();
    assert!(!toggle.is_listed(&w));
}

#[test]
fn the_members_wait_say_that_it_takes_long_and_come_back_with_the_connection() {
    let host = TestHost::new(Scenario::GroupNoAnswer);
    let mut w = open(&host);
    let patience = |w: &Bare| w.model.members().unwrap().patience;
    assert_eq!(patience(&w), Patience::Quiet);
    w.wait(1.0);
    assert_eq!(patience(&w), Patience::Waiting);
    w.wait(10.0);
    assert_eq!(patience(&w), Patience::Slow);

    host.link(down());
    w.turn();
    assert!(w.model.members().unwrap().load.is_offline());
    host.set(Scenario::Group);
    host.link(Link::Connected { head_seq: 1 });
    w.wait(0.1);
    assert!(matches!(w.model.members().unwrap().load, Load::Ready(_)));
}

#[test]
fn a_member_with_a_conversation_is_opened_and_the_column_is_turned_away() {
    let host = TestHost::new(Scenario::Group);
    let mut w = open(&host);
    w.act("group-members");
    assert!(w.bot.turned);
    w.act("group-members");
    assert!(!w.bot.turned);
    w.open_member("s1");
    assert_eq!(w.model.open.as_deref(), Some("s1"));
    assert!(w.model.members().is_none());
}

#[test]
fn calling_a_bot_starts_a_group_chat_and_opens_it() {
    let host = TestHost::new(Scenario::Group);
    let mut w = open(&host);
    w.send(Do::Open("s1".into()));
    w.act("chat-bot");
    assert_eq!(w.surface, Some(Surface::Bot));
    let bots = w.model.chat.bots.shown().unwrap();
    assert_eq!(bots.len(), 3);
    w.start_chat();
    assert!(host.wrote().is_empty(), "nothing was said to the bot yet");
    w.call("Moe", "arrume a vitrine");
    w.call("Revisora", "");
    assert_eq!(w.bot.message.text, "@Revisora arrume a vitrine");
    w.start_chat();
    w.wait(0.1);
    let start = Command::StartChat {
        project: Some("/exemplo/proj-a".into()),
        message: "@Revisora arrume a vitrine".into(),
    };
    assert_eq!(host.wrote().last(), Some(&start));
    assert_eq!(
        w.surface, None,
        "the dialog leaves with the new conversation"
    );
    assert!(
        w.model
            .open
            .as_deref()
            .is_some_and(|id| id.starts_with("new"))
    );
}

#[test]
fn a_bot_called_beside_a_project_starts_in_it_and_a_refusal_keeps_the_dialog() {
    let host = TestHost::new(Scenario::Refuses);
    let mut w = open(&host);
    w.act("chat-bot");
    w.call("Moe", "arrume");
    w.start_chat();
    w.wait(0.1);
    let start = Command::StartChat {
        project: Some("/exemplo/proj-a".into()),
        message: "@Moe arrume".into(),
    };
    assert_eq!(host.wrote().last(), Some(&start));
    assert_eq!(w.surface, Some(Surface::Bot));
    assert_eq!(w.model.notices.len(), 1, "why is said");
    assert_eq!(w.bot.message.text, "@Moe arrume");
}

#[test]
fn the_bots_that_do_not_come_say_why() {
    let host = TestHost::new(Scenario::GroupFails);
    let mut w = open(&host);
    w.send(Do::Open("s1".into()));
    w.act("chat-bot");
    assert!(w.model.chat.bots.load.error().is_some());
    host.link(down());
    w.send(Do::Again(Read::Bots));
    assert!(w.model.chat.bots.load.is_offline());
    host.set(Scenario::Group);
    host.link(Link::Connected { head_seq: 1 });
    w.wait(0.1);
    assert!(w.model.chat.bots.shown().is_some());
}

#[test]
fn with_no_bot_the_list_is_empty_and_alone_there_is_no_project_among_the_members() {
    let host = TestHost::new(Scenario::NoBots);
    let mut w = open(&host);
    w.send(Do::Open("s1".into()));
    w.act("chat-bot");
    assert!(w.model.chat.bots.shown().is_some_and(|b| b.is_empty()));

    let host = TestHost::new(Scenario::GroupAlone);
    let w = open(&host);
    let all = [("Eu", false), ("Fujoshi", false)];
    assert_eq!(names(&w), all.map(|(n, on)| (n.to_string(), on)));
}
