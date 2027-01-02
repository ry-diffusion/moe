//! What is said on an issue (MOE-1590): each state of it on the page, what the person writes and presses, and what the team is set to.

use moe_proto::{CardComment, CardTalk, Command};
use moe_ui::actions::find;
use moe_ui::app::{State, app};
use moe_ui::fixture::{Scenario, TestHost, window};
use rune::{Env, Key, KeyEvent, Runtime};

const A: &str = "project-/exemplo/proj-a";
const CARD: i64 = 12;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs * 60.0) as usize {
        rt.frame(1.0 / 60.0);
    }
}

fn said(
    id: i64,
    who: &str,
    name: &str,
    text: &str,
    reply_to: Option<i64>,
    state: &str,
) -> CardComment {
    CardComment {
        id,
        at: 1_780_000_000 + id,
        who: who.into(),
        name: name.into(),
        text: text.into(),
        reply_to,
        state: state.into(),
        ..CardComment::default()
    }
}

fn talk(comments: Vec<CardComment>) -> CardTalk {
    CardTalk {
        card: CARD,
        comments,
        ..CardTalk::default()
    }
}

fn on_issue(host: &TestHost) -> Runtime<State> {
    on_page(host, CARD)
}

/// The page of the issue, as tall as all that is on it.
fn on_page(host: &TestHost, card: i64) -> Runtime<State> {
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 3000.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.update(|s, tx| {
        s.at_row = Some(A.into());
        find("board-open").expect("it is there").press(s, tx);
    });
    run(&mut rt, 1.0);
    rt.click(&format!("card-at-{card}"));
    run(&mut rt, 1.0);
    rt
}

fn there(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    // Fluent puts marks around what it was given.
    let plain = |t: &str| t.replace(['\u{2068}', '\u{2069}'], "");
    let said = |t: &Option<String>| t.as_deref().is_some_and(|t| plain(t).contains(words));
    rt.elements()
        .iter()
        .any(|e| said(&e.text) || said(&e.label))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    run(rt, 1.0);
}

#[test]
fn an_issue_nobody_said_anything_on_says_so() {
    // A draft: its log has nothing anybody said.
    let rt = on_page(&TestHost::new(Scenario::Drafts), 81);
    assert!(there(&rt, "card-talk-empty"));
    assert!(there(&rt, "card-marks") && !there(&rt, "card-impact"));
    // What was said before there were comments is in the log, and is not "nobody said anything".
    let rt = on_issue(&TestHost::new(Scenario::Board));
    assert!(says(&rt, "Fica com a cor que já existe.") && !there(&rt, "card-talk-empty"));
    // Each says who wrote it, and the one from before that was kept says that.
    assert!(says(&rt, "Orquestrador") && says(&rt, "Autor não guardado"));
}

/// "Começar" was drawn over the chips of its line (2027-01-02).
#[test]
fn what_is_done_from_a_line_is_over_none_of_its_words() {
    for width in [1200.0, 1500.0] {
        let host = TestHost::new(Scenario::Board);
        let state = window(vec![host.named("Exemplo")]);
        let mut rt = app(state).headless_runtime((width, 900.0), Env::new(false, 1.0));
        run(&mut rt, 0.1);
        rt.update(|s, tx| {
            s.at_row = Some(A.into());
            find("board-open").expect("it is there").press(s, tx);
        });
        run(&mut rt, 1.0);
        let all = rt.elements();
        for id in [14, 40, 41] {
            let of = |key: String| {
                all.iter()
                    .find(|e| e.key.as_deref() == Some(&key))
                    .map(|e| e.rect)
            };
            let Some([from, y, _, h]) = of(format!("card-start-{id}")) else {
                continue;
            };
            let words = all.iter().filter(|e| e.text.is_some());
            let in_line = words.filter(|e| e.rect[1] > y && e.rect[1] < y + h && e.rect[0] < from);
            let end = in_line.map(|e| e.rect[0] + e.rect[2]).fold(0.0, f32::max);
            assert!(
                end > 0.0 && end <= from,
                "{id} at {width}: {end} over {from}"
            );
        }
    }
}

/// What is rarely done has one way in, by its name, and the page is there when it closes.
#[test]
fn the_rare_actions_are_in_a_menu_over_the_page() {
    let host = TestHost::new(Scenario::Board);
    let mut rt = on_page(&host, 41);
    assert!(there(&rt, "open-card-start") && there(&rt, "open-card-edit"));
    assert!(!there(&rt, "open-card-bundle") && !there(&rt, "open-card-last"));
    press(&mut rt, "card-acts");
    assert!(there(&rt, "card-bundle") && there(&rt, "card-facts"));
    rt.key(KeyEvent::from(Key::Escape));
    run(&mut rt, 1.0);
    assert!(!there(&rt, "card-bundle") && there(&rt, "card-facts"));
    press(&mut rt, "open-card-urgent");
    let sent = host.wrote();
    let urgent = |c: &Command| {
        matches!(
            c,
            Command::EditCard {
                card: 41,
                urgent: Some(_),
                ..
            }
        )
    };
    assert!(sent.iter().any(urgent), "{sent:?}");
}

/// The button that asks for it stayed there after the person had pressed it (2027-01-02).
#[test]
fn what_was_accepted_says_so_and_is_not_asked_for_again() {
    let mut rt = on_page(&TestHost::new(Scenario::Board), 14);
    assert!(!there(&rt, "card-accepted"));
    press(&mut rt, "open-card-accept");
    press(&mut rt, "card-accept-yes");
    assert!(there(&rt, "card-accepted") && !there(&rt, "open-card-accept"));
}

#[test]
fn a_member_that_thinks_is_not_a_failure_and_its_answer_takes_the_place() {
    let host = TestHost::new(Scenario::Board);
    let question = said(1, "person", "", "@Conselho/UX pode?", None, "said");
    let mut waits = talk(vec![
        question.clone(),
        said(2, "member", "ux", "", Some(1), "thinking"),
    ]);
    waits.impact = Some("thinking".into());
    host.talk_is(waits);
    let mut rt = on_issue(&host);
    assert!(there(&rt, "comment-thinking"), "it is thinking");
    assert!(says(&rt, "Pensando no impacto"));
    assert!(!says(&rt, "Não deu") && !there(&rt, "comment-retry-2"));
    assert!(!there(&rt, "card-talk-empty"));

    host.talk_is(talk(vec![
        question,
        said(2, "member", "ux", "Pode, embaixo.", Some(1), "said"),
    ]));
    run(&mut rt, 1.0);
    assert!(says(&rt, "Pode, embaixo."), "without leaving the page");
    assert!(says(&rt, "Conselho de UX") && says(&rt, "Você"));
    assert!(!there(&rt, "comment-thinking") && !there(&rt, "card-impact"));
    // The answer is a step in from its question.
    let left = |key: &str| {
        let all = rt.elements();
        let one = all.iter().find(|e| e.key.as_deref() == Some(key));
        one.map(|e| e.rect[0]).expect("drawn")
    };
    assert!(left("comment-2") > left("comment-1"));
}

#[test]
fn what_could_not_be_said_says_why_and_is_asked_for_again() {
    let host = TestHost::new(Scenario::Board);
    let mut failed = talk(vec![
        said(1, "person", "", "@Conselho/UX pode?", None, "said"),
        said(
            2,
            "member",
            "ux",
            "O motor não respondeu.",
            Some(1),
            "failed",
        ),
    ]);
    failed.impact = Some("failed".into());
    host.talk_is(failed);
    let mut rt = on_issue(&host);
    assert!(says(&rt, "O motor não respondeu."));
    press(&mut rt, "comment-retry-2");
    press(&mut rt, "card-impact-retry");
    let sent = host.wrote();
    assert!(
        matches!(
            &sent[..],
            [
                Command::RetryComment {
                    card: CARD,
                    comment: Some(2)
                },
                Command::RetryComment {
                    card: CARD,
                    comment: None
                }
            ]
        ),
        "{sent:?}"
    );
    assert!(there(&rt, "comment-thinking") && !there(&rt, "card-impact-retry"));
}

#[test]
fn of_many_comments_the_newest_are_shown_and_the_older_ones_asked_for() {
    let host = TestHost::new(Scenario::Board);
    let all = (1..=30).map(|n| said(n, "person", "", &format!("Recado {n}."), None, "said"));
    host.talk_is(talk(all.collect()));
    let mut rt = on_issue(&host);
    assert!(says(&rt, "Recado 30.") && says(&rt, "Recado 11."));
    assert!(!says(&rt, "Recado 10."));
    press(&mut rt, "card-talk-older");
    assert!(says(&rt, "Recado 1.") && !there(&rt, "card-talk-older"));
}

#[test]
fn with_no_connection_the_page_says_so() {
    let host = TestHost::new(Scenario::Board);
    host.talk_is(talk(vec![said(
        1,
        "person",
        "",
        "Um recado.",
        None,
        "said",
    )]));
    let mut rt = on_issue(&host);
    host.link(moe_proto::client::Link::Reconnecting {
        attempt: 3,
        reason: "gone".into(),
    });
    run(&mut rt, 1.0);
    assert!(there(&rt, "card-talk-offline"));
    assert!(says(&rt, "Um recado."), "what was read stays");
}

#[test]
fn the_team_says_what_each_member_has_loaded_and_whether_agents_may_ask() {
    let host = TestHost::new(Scenario::Board);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime((1200.0, 3000.0), Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.update(|s, tx| {
        s.at_row = Some(A.into());
        find("board-open").expect("it is there").press(s, tx);
    });
    run(&mut rt, 1.0);
    rt.update(|s, tx| find("board-team").expect("it is there").press(s, tx));
    run(&mut rt, 1.0);
    assert!(says(&rt, "gud-ux"), "what UX starts with");
    assert!(there(&rt, "team-skill-product") && !there(&rt, "team-skill-back-ux"));
    press(&mut rt, "team-asks");
    rt.update(|s, tx| {
        s.sheets.skills[3] = rune::TextEdit::new("outra-skill");
        moe_ui::sheets::pick_skill(s, tx.clock(), 3, Some(()));
    });
    run(&mut rt, 1.0);
    assert!(says(&rt, "outra-skill"));
    press(&mut rt, "team-skill-back-ux");
    let sent = host.wrote();
    assert!(
        matches!(
            &sent[..],
            [
                Command::SetMemberAsk { on: false, .. },
                Command::SetMemberSkill { skill: one, .. },
                Command::SetMemberSkill { skill: none, .. }
            ] if one == "outra-skill" && none.is_empty()
        ),
        "{sent:?}"
    );
}

#[test]
fn a_member_is_called_by_name_from_the_box_and_marked_on_the_issue() {
    let host = TestHost::new(Scenario::Board);
    let mut rt = on_issue(&host);
    rt.click("card-decide-box");
    rt.key(KeyEvent::from(Key::Text("Pode? @ux".into())));
    run(&mut rt, 0.5);
    press(&mut rt, "card-call-0");
    rt.update(|s, _| assert_eq!(s.board.decision.text, "Pode? @Conselho/UX "));
    press(&mut rt, "open-card-decide");
    press(&mut rt, "card-mark-risk");
    let sent = host.wrote();
    assert!(
        matches!(
            &sent[..],
            [
                Command::CommentCard {
                    card: CARD,
                    reply_to: None,
                    ..
                },
                Command::MarkCardMember {
                    card: CARD,
                    on: true,
                    ..
                }
            ]
        ),
        "{sent:?}"
    );
    assert!(there(&rt, "comment-thinking"), "the one that was called");
}
