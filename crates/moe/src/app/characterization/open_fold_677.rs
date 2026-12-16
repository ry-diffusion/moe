//! Card #677 (A-3): in a long transcript the step groups the person left open fold while they are scrolled far away, and are open
//! again, untouched, when they come back. `TranscriptView::Verbose` opens everything and never folds.

use gpui::{ListOffset, TestAppContext, VisualTestContext};
use moe_core::{Item, Tool, ToolStatus};
use moe_ui::chat::group_key;
use moe_ui::ui::TranscriptView;

use super::{add_session, moe};
use crate::app::Moe;

fn tool(n: usize) -> Item {
    Item::Tool(Tool {
        id: format!("t{n}"),
        title: format!("Run {n}"),
        kind: "execute".into(),
        status: ToolStatus::Done,
        command: Some("ls".into()),
        output: String::new(),
        diffs: vec![],
        images: vec![],
        server: None,
        name: None,
        input: None,
        activity: None,
        subagent_steps: vec![],
    })
}

fn frame(m: &gpui::Entity<Moe>, vcx: &mut VisualTestContext) {
    m.update(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
}

fn scroll_to_row(m: &gpui::Entity<Moe>, vcx: &mut VisualTestContext, ix: usize) {
    m.update(vcx, |m, _| m.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: gpui::px(0.) }));
    frame(m, vcx);
}

#[gpui::test]
fn old_open_groups_fold_when_scrolled_away_and_reopen_on_return(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "fold-677", "chat", "/tmp/fold-677");
    // 30 turns of a question and a tool call: 60 rows, the tool groups starting at the odd items.
    m.update(vcx, |m, _| {
        let mut s = m.session_mut(id).unwrap();
        for i in 0..30 {
            s.t.push_user(format!("question {i}"), vec![]);
            s.t.items.push(tool(i));
        }
        s.t.items.push(Item::TurnEnd { secs: 1, stop: "end_turn".into() });
        s.transcript_loaded = true;
        drop(s);
        m.with_host(move |h| h.current = Some(id));
    });
    frame(&m, vcx);
    let (first, last) = (1usize, 59usize);
    m.update(vcx, |m, cx| {
        m.toggle_open(id, group_key(first), cx);
        m.toggle_open(id, group_key(last), cx);
    });
    let folded = |m: &gpui::Entity<Moe>, vcx: &mut VisualTestContext, from: usize| m.update(vcx, |m, _| m.ui.folded.contains(&(id, group_key(from))));
    let open = |m: &gpui::Entity<Moe>, vcx: &mut VisualTestContext, from: usize| m.update(vcx, |m, _| m.open.contains(&(id, group_key(from))));

    // At the top: the first group is in view and stays open; the one 58 rows away folds.
    scroll_to_row(&m, vcx, 0);
    assert!(!folded(&m, vcx, first), "a group in view is not folded");
    assert!(folded(&m, vcx, last), "a group scrolled far away folds");
    // Down at the bottom the first one folds and the last is open.
    scroll_to_row(&m, vcx, 59);
    assert!(folded(&m, vcx, first));
    assert!(!folded(&m, vcx, last));
    // Back at the top: both are as the person left them (open), nothing they opened was closed.
    scroll_to_row(&m, vcx, 0);
    assert!(!folded(&m, vcx, first), "it reopens on return");
    assert!(open(&m, vcx, first) && open(&m, vcx, last), "the hand-open flags were never touched");

    // A group nobody opened is never "folded" bookkeeping.
    assert!(!folded(&m, vcx, 3));

    // Verbose wins: everything is open and nothing folds, wherever the list is.
    m.update(vcx, |m, cx| moe_ui::shell::ShellActions::set_view_mode(m, TranscriptView::Verbose, cx));
    frame(&m, vcx);
    scroll_to_row(&m, vcx, 0);
    assert!(m.update(vcx, |m, _| m.ui.folded.is_empty()), "Verbose never folds");
}
