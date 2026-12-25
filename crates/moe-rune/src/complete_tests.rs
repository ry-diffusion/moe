//! What "/" and "@" open, how a line of it is picked, and Moe's own commands.

use moe_proto::Command;

use crate::bare::Bare;
use crate::fixture::{Scenario, TestHost, window};
use crate::load::LoadError;
use crate::model::Event;

fn on(host: &TestHost, session: &str) -> Bare {
    let mut w = Bare::new(window(vec![host.named("Exemplo")]));
    w.send(Event::Open(session.into()));
    w
}

fn types(w: &mut Bare, words: &str) {
    w.write(words);
    w.turn();
}

fn words(w: &Bare) -> &str {
    w.model.draft().map_or("", |d| &d.text.text)
}

fn lines(w: &Bare) -> Vec<String> {
    let rows = w.model.offered().map(|o| o.rows).unwrap_or_default();
    rows.into_iter().map(|c| c.name).collect()
}

#[test]
fn a_slash_lists_the_commands_and_a_picked_one_is_written_not_sent() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = on(&host, "s1");
    types(&mut w, "/");
    assert_eq!(lines(&w), ["clear", "remember", "map", "revisar"]);
    // Moe's own are for all that is written.
    types(&mut w, "antes /");
    assert_eq!(lines(&w), ["revisar"]);
    types(&mut w, "/");
    let at = |w: &Bare| w.model.offered().unwrap().at;
    w.model.point_by(-1);
    assert_eq!(at(&w), 3);
    w.model.point_by(1);
    w.model.point_by(1);
    assert_eq!(at(&w), 1);
    // Other words, another list: from its top.
    types(&mut w, "/re");
    assert_eq!(
        (lines(&w), at(&w)),
        (vec!["remember".into(), "revisar".into()], 0)
    );
    w.model.pick(1);
    assert_eq!(words(&w), "/revisar ");
    assert!(w.model.offered().is_none());
    assert_eq!(host.wrote(), []);
}

#[test]
fn a_name_is_put_where_the_caret_is_and_a_closed_list_stays_closed() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = on(&host, "s1");
    types(&mut w, "veja @manu e diga");
    assert!(w.model.offered().is_none(), "the caret is after it");
    w.model
        .draft_mut()
        .unwrap()
        .text
        .set_caret("veja @manu".len());
    w.turn();
    assert_eq!(lines(&w), ["docs/manual.md"]);
    w.model.pick(0);
    assert_eq!(words(&w), "veja @docs/manual.md  e diga");
    types(&mut w, "@man");
    w.model.point(None);
    w.turn();
    assert!(w.model.offered().is_none());
    types(&mut w, "@ma");
    assert!(!lines(&w).is_empty());
}

#[test]
fn a_group_chat_lists_who_can_be_called_by_names_with_spaces() {
    let host = TestHost::new(Scenario::Group);
    let mut w = on(&host, "s0");
    types(&mut w, "@");
    assert_eq!(lines(&w), ["Loja", "proj a", "Fujoshi"]);
    types(&mut w, "@proj a");
    assert_eq!(lines(&w), ["proj a"]);
    w.model.pick(0);
    assert_eq!(words(&w), "@proj a ");
    types(&mut w, "@proj a faz isso");
    assert!(w.model.offered().is_none());
}

#[test]
fn a_search_that_fails_says_why_and_other_words_ask_again() {
    let host = TestHost::new(Scenario::NamesFail);
    let mut w = on(&host, "s1");
    types(&mut w, "@ma");
    let of = w.model.offered().unwrap();
    assert_eq!(
        of.failed,
        Some(LoadError::Refused("falha de exemplo".into()))
    );
    host.set(Scenario::Ready);
    types(&mut w, "@manu");
    assert_eq!(lines(&w), ["docs/manual.md"]);
}

#[test]
fn moes_own_commands_do_not_reach_the_agent_and_a_refused_rule_comes_back() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = on(&host, "s1");
    let session_id = || "s1".to_string();
    w.write("/clear");
    w.send(Event::Submit(false));
    assert_eq!(
        host.wrote(),
        [Command::ClearSession {
            session_id: session_id()
        }]
    );
    w.write("/map");
    w.send(Event::Submit(false));
    let map = w.model.boxes.map().and_then(|f| f.load.shown());
    assert!(map.is_some_and(|m| m.contains("Pedido")));
    assert_eq!((words(&w), host.wrote().len()), ("", 1));
    w.write("/remember  use abas ");
    w.send(Event::Submit(false));
    let rule = "use abas".to_string();
    let command = Command::RememberRule {
        session_id: session_id(),
        rule,
    };
    assert_eq!(host.wrote().pop(), Some(command));
    assert_eq!(w.told("Salvo em .moe/memory.md"), 1);
    host.set(Scenario::Refuses);
    w.write("/remember outra");
    w.send(Event::Submit(false));
    assert_eq!(words(&w), "/remember outra");
}
