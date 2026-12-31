//! A permission and a form are answered once, whole, and a refusal leaves the form as it was filled.

use moe_core::{Item, PermOption, Permission, Question, RpcId};
use moe_proto::{Command, Event as Wire, Remember};

use super::Reply;
use crate::bare::Bare;
use crate::fixture::{ITEMS, Scenario, TestHost, window};
use crate::model::Event;

fn asks(id: i64, questions: Vec<Question>) -> Item {
    let option = |id: &str, kind: &str| PermOption {
        id: id.into(),
        name: id.into(),
        kind: kind.into(),
    };
    Item::Permission(Permission {
        rpc_id: RpcId::Num(id),
        title: "cargo test".into(),
        command: Some("cargo test".into()),
        tool: Some("Bash".into()),
        target: Some("cargo test".into()),
        session_always: false,
        options: vec![option("sim", "allow_once"), option("nao", "reject_once")],
        answer: None,
        questions,
        picked: vec![],
        page: 0,
        other: vec![],
        skipped: vec![],
        cursor: 0,
        council: None,
    })
}

fn question(words: &str, multi: bool) -> Question {
    Question {
        header: String::new(),
        question: words.into(),
        multi,
        options: ["a", "b"].map(|l| (l.to_string(), String::new())).into(),
        previews: vec![],
    }
}

fn on(host: &TestHost, item: Item) -> Bare {
    let mut w = Bare::new(window(vec![host.named("Exemplo")]));
    w.send(Event::Open("s0".into()));
    host.emit(Wire::ItemAppended {
        session_id: "s0".into(),
        index: ITEMS,
        item,
    });
    w.turn();
    w
}

fn answer(option: Option<&str>, remember: Option<Remember>, answers: &[(&str, &str)]) -> Command {
    let all = answers.iter().map(|(q, a)| (q.to_string(), a.to_string()));
    Command::AnswerPermission {
        session_id: "s0".into(),
        index: ITEMS,
        option_id: option.map(Into::into),
        answers: (!answers.is_empty()).then(|| all.collect()),
        remember,
    }
}

#[test]
fn a_permission_is_answered_once_by_its_option_or_with_a_rule() {
    for (with, sent) in [
        (Reply::Option(0), answer(Some("sim"), None, &[])),
        (Reply::Option(1), answer(Some("nao"), None, &[])),
        (
            Reply::Remember(Remember::Never),
            answer(None, Some(Remember::Never), &[]),
        ),
    ] {
        let host = TestHost::new(Scenario::HoldsWrites);
        let mut w = on(&host, asks(1, vec![]));
        w.send(Event::Reply(with));
        assert!(w.model.answering());
        w.send(Event::Reply(Reply::Option(0)));
        host.set(Scenario::Ready);
        host.release(false);
        w.turn();
        assert_eq!(host.wrote(), [sent]);
        assert!(w.model.asks().is_none(), "it is answered");
    }
}

#[test]
fn a_form_goes_question_by_question_and_leaves_whole() {
    let host = TestHost::new(Scenario::Refuses);
    let form = asks(1, vec![question("Um?", false), question("Dois?", true)]);
    let mut w = on(&host, form);
    // Nothing chosen: it does not go on.
    w.send(Event::Reply(Reply::Next));
    assert_eq!(w.model.asks().unwrap().1.page, 0);
    w.send(Event::Reply(Reply::Cursor { down: true }));
    w.send(Event::Reply(Reply::Next));
    assert_eq!(w.model.asks().unwrap().1.page, 1);
    w.send(Event::Reply(Reply::Pick(0)));
    w.send(Event::Reply(Reply::Pick(2)));
    let other = w.model.other_mut().unwrap();
    other.replace_text("à minha maneira");
    w.send(Event::Reply(Reply::Next));
    let whole = answer(None, None, &[("Um?", "b"), ("Dois?", "a, à minha maneira")]);
    assert_eq!(host.wrote(), std::slice::from_ref(&whole));
    // Refused, the person has it all there to send again.
    assert_eq!(w.told("A resposta não foi enviada"), 1);
    assert_eq!(w.model.other().unwrap().text, "à minha maneira");
    host.set(Scenario::Ready);
    w.send(Event::Reply(Reply::Next));
    assert_eq!(host.wrote(), [whole.clone(), whole]);
    assert!(w.model.asks().is_none());
}

#[test]
fn a_question_that_is_skipped_says_so_and_another_question_starts_empty() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = on(&host, asks(1, vec![question("Um?", false)]));
    w.send(Event::Reply(Reply::Pick(2)));
    w.model.other_mut().unwrap().replace_text("quase");
    // The transcript was made again, and another question is in the same place.
    host.emit(Wire::ItemUpdated {
        session_id: "s0".into(),
        index: ITEMS,
        item: asks(2, vec![question("Outra?", false)]),
    });
    w.turn();
    assert!(w.model.asks().unwrap().1.picked.is_empty());
    w.send(Event::Reply(Reply::Skip));
    let skipped = moe_core::NO_PREFERENCE;
    assert_eq!(host.wrote(), [answer(None, None, &[("Outra?", skipped)])]);
}
