//! Card #682 (A-5): what the permission card and the question card do today, written before they moved to `moe_ui` and docked above the
//! composer. The shapes are read through the debug selectors of the cards (`perm-*`, `ask-*`), which the new cards keep. Every answer
//! is read where it matters: on the Host's item (the answer the agent is given, `permission_537` in `moe-host` proves it reaches the
//! agent's stdin), so a click on a card is shown to end in the same `AnswerPermission` command it always did.

use std::time::Duration;

use gpui::{Entity, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::{Item, Level, Permission};
use moe_host::session::Session;
use serde_json::json;

use super::{moe, settle};
use crate::app::Moe;

fn frame(vcx: &mut VisualTestContext) {
    vcx.executor().advance_clock(Duration::from_millis(16));
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
}

pub(super) fn perm(tool: &str, command: Option<&str>, target: Option<&str>) -> Item {
    let p: Permission = serde_json::from_value(json!({
        "rpc_id": 7, "title": format!("Run {tool}"), "command": command, "answer": null, "tool": tool, "target": target,
        "options": [{"id": "yes", "name": "Allow", "kind": "allow_once"}, {"id": "no", "name": "Reject", "kind": "reject_once"}]
    }))
    .unwrap();
    Item::Permission(p)
}

pub(super) fn ask(n: usize) -> Item {
    let qs: Vec<_> = (0..n).map(|q| json!({"header": format!("q{q}"), "question": format!("Which {q}?"), "multi": false, "options": [["Postgres", "the old one"], ["SQLite", ""]]})).collect();
    let p: Permission = serde_json::from_value(json!({
        "rpc_id": 8, "title": "Questions", "command": null, "answer": null,
        "options": [{"id": "no", "name": "Dismiss", "kind": "reject_once"}],
        "questions": qs, "picked": vec![Vec::<usize>::new(); n]
    }))
    .unwrap();
    Item::Permission(p)
}

/// A Claude session on screen whose transcript ends with `item` (the permission is item 1).
pub(super) fn setup<'a>(cx: &'a mut gpui::TestAppContext, key: &str, item: Item) -> (Entity<Moe>, &'a mut VisualTestContext, u64) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    // Another test may have left the Chat tab open (the tab is saved with the last view): these are the Code tab's composer. The tab
    // first: switching it picks the session on screen.
    m.update(vcx, |m, cx| m.set_tab(moe_ui::tab::MainTab::Code, cx));
    settle(&m, vcx);
    let key = key.to_string();
    let id = m.update(vcx, |m, _| {
        let id = m.with_host(|h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, "/a682".into(), Level::default());
        s.key = format!("{key}-{id}");
        s.transcript_loaded = true;
        s.running = true;
        s.t.push_user("please".into(), vec![]);
        s.t.items.push(item);
        m.with_host(move |h| h.sessions.push(s));
        m.with_host(move |h| h.current = Some(id));
        id
    });
    m.update(vcx, |m, cx| {
        m.refresh_snapshot(cx);
        cx.notify();
    });
    settle(&m, vcx);
    assert!(m.update(vcx, |m, _| m.sessions().get(id).is_some()), "the shell sees the session");
    // The chat draws its rows once the mirror has delivered them: frames until the card (or its line) is on screen.
    let skey = m.update(vcx, |m, _| m.sessions().get(id).map(|s| s.key().to_string())).expect("the session is there");
    for _ in 0..60 {
        super::sync_mirror_of(&m, vcx, &[skey.as_str()]);
        frame(vcx);
        if ["perm-card", "ask-card", "perm-done"].iter().any(|s| vcx.debug_bounds(s).is_some()) {
            break;
        }
        settle(&m, vcx);
    }
    (m, vcx, id)
}

pub(super) fn answer(m: &Entity<Moe>, vcx: &mut VisualTestContext, id: u64) -> Option<String> {
    settle(m, vcx);
    m.update(vcx, |m, _| match m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().t.items[1].clone()) {
        Item::Permission(p) => p.answer,
        _ => None,
    })
}

fn picked(m: &Entity<Moe>, vcx: &mut VisualTestContext, id: u64) -> Vec<Vec<usize>> {
    settle(m, vcx);
    m.update(vcx, |m, _| match m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().t.items[1].clone()) {
        Item::Permission(p) => p.picked,
        _ => vec![],
    })
}

pub(super) fn click(m: &Entity<Moe>, vcx: &mut VisualTestContext, sel: &'static str) {
    let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(at.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    settle(m, vcx);
    frame(vcx);
}

fn drawn(vcx: &mut VisualTestContext, sel: &'static str) -> bool {
    vcx.debug_bounds(sel).is_some()
}

/// A tool asking: the card shows with Allow, Reject and, for a tool that takes a rule, "Always" and "Never"; Allow answers the agent
/// and the card turns into one quiet line.
#[gpui::test]
fn allow_answers_the_agent_and_the_card_becomes_a_line(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "a682-allow", perm("Bash", Some("ls -la"), Some("ls")));
    let seen: Vec<_> = ["perm-card", "perm-opt-0", "perm-opt-1", "perm-done", "composer-box"].iter().map(|s| (*s, drawn(vcx, s))).collect();
    let items = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).map(|s| s.t.items.len())));
    assert!(drawn(vcx, "perm-card") && drawn(vcx, "perm-opt-0") && drawn(vcx, "perm-opt-1"), "{seen:?} items={items:?} answer={:?}", answer(&m, vcx, id));
    assert!(drawn(vcx, "perm-always") && drawn(vcx, "perm-never"), "Bash takes a persistent rule");
    assert!(!drawn(vcx, "perm-done"));
    click(&m, vcx, "perm-opt-0");
    assert_eq!(answer(&m, vcx, id).as_deref(), Some("Allow"));
    assert!(!drawn(vcx, "perm-card") && drawn(vcx, "perm-done"), "answered: one line, no card");
}

#[gpui::test]
fn reject_answers_the_agent_with_the_second_option(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "a682-reject", perm("Edit", None, Some("/a682/x.rs")));
    click(&m, vcx, "perm-opt-1");
    assert_eq!(answer(&m, vcx, id).as_deref(), Some("Reject"));
}

/// A request with no tool and no target (an adapter that does not say) offers no persistent rule.
#[gpui::test]
fn a_request_without_a_tool_offers_no_always_or_never(cx: &mut gpui::TestAppContext) {
    let p = Item::Permission(serde_json::from_value(json!({"rpc_id": 7, "title": "Do it", "command": null, "answer": null, "options": [{"id": "yes", "name": "Allow", "kind": "allow_once"}]})).unwrap());
    let (_m, vcx, _id) = setup(cx, "a682-bare", p);
    assert!(drawn(vcx, "perm-opt-0") && !drawn(vcx, "perm-always") && !drawn(vcx, "perm-never"));
}

/// "Always in this project": answers (Allow) and the rule is remembered by the Host (`permission_537` proves the rule persists).
#[gpui::test]
fn always_answers_allow_and_never_answers_reject(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "a682-always", perm("Bash", Some("ls"), Some("ls")));
    click(&m, vcx, "perm-always");
    assert!(answer(&m, vcx, id).is_some_and(|a| !a.is_empty()), "answered");
    let (m, vcx, id) = setup(cx, "a682-never", perm("Bash", Some("rm x"), Some("rm x")));
    click(&m, vcx, "perm-never");
    assert!(answer(&m, vcx, id).is_some_and(|a| !a.is_empty()), "answered");
}

/// A question: clicking an option picks it, Submit sends the answers (the card goes), Skip answers "no preference".
#[gpui::test]
fn a_question_is_picked_by_click_and_submitted(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "a682-q", ask(1));
    assert!(drawn(vcx, "ask-card") && drawn(vcx, "ask-opt-0") && drawn(vcx, "ask-opt-1") && drawn(vcx, "ask-opt-2"), "two options and Other");
    assert!(drawn(vcx, "ask-send") && drawn(vcx, "ask-skip") && drawn(vcx, "ask-x"));
    click(&m, vcx, "ask-opt-1");
    assert_eq!(picked(&m, vcx, id), vec![vec![1]]);
    click(&m, vcx, "ask-send");
    let a = answer(&m, vcx, id);
    assert!(a.as_deref().is_some_and(|a| a.contains("SQLite")), "{a:?}");
    assert!(!drawn(vcx, "ask-card"), "answered: the form is a line");
}

#[gpui::test]
fn the_cross_dismisses_the_question(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "a682-qx", ask(1));
    click(&m, vcx, "ask-x");
    assert_eq!(answer(&m, vcx, id).as_deref(), Some("Dismiss"));
}

/// The keys of the card, as the app binds them in `main.rs`: 1-9 pick, Enter goes on (a single-select question), and the last question's
/// Enter submits. Two questions: the first Enter moves to the second.
#[gpui::test]
fn the_keys_pick_and_go_on(cx: &mut gpui::TestAppContext) {
    use crate::app::{AskEnter, AskPick};
    let (m, vcx, id) = setup(cx, "a682-keys", ask(2));
    vcx.update(|_, cx| {
        let ask = Some("AskCard && !Input");
        cx.bind_keys([gpui::KeyBinding::new("1", AskPick(0), ask), gpui::KeyBinding::new("2", AskPick(1), ask), gpui::KeyBinding::new("enter", AskEnter, ask)]);
    });
    vcx.update(|w, cx| m.update(cx, |m, cx| w.focus(&m.ask_focus, cx)));
    frame(vcx);
    vcx.simulate_keystrokes("2");
    settle(&m, vcx);
    assert_eq!(picked(&m, vcx, id)[0], vec![1], "the key 2 picks the second option of the first question");
    vcx.simulate_keystrokes("enter");
    settle(&m, vcx);
    assert!(answer(&m, vcx, id).is_none(), "Enter on the first of two goes to the second");
    vcx.simulate_keystrokes("1");
    settle(&m, vcx);
    vcx.simulate_keystrokes("enter");
    settle(&m, vcx);
    let a = answer(&m, vcx, id);
    assert!(a.is_some(), "the last Enter submits: {a:?}");
}

/// While the card draws in the flow of the chat, it is above the composer's box (the chat column ends where the composer starts).
#[gpui::test]
fn the_card_is_drawn_above_the_composer(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _id) = setup(cx, "a682-pos", perm("Bash", Some("ls"), Some("ls")));
    super::settle_layout(vcx, &["perm-card", "composer-box"]);
    let (card, boxb) = (vcx.debug_bounds("perm-card").unwrap(), vcx.debug_bounds("composer-box").unwrap());
    assert!(card.bottom() <= boxb.top(), "the card is above the composer's box");
}
