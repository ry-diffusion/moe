//! Card #612 (B of #355): the chat, the inspector, the ask and the badges read the session mirror, not `Session::t.items`.
//! Parity: the same transcript read through the old path (the session's own items) and through the mirror gives the same
//! rows and the same items in every row. Long session: a window of the newest page grows to the whole transcript as the
//! view scrolls up, with no row moving under the reader.

use gpui::TestAppContext;
use moe_core::{Item, Tool, ToolStatus};
use moe_proto::client::{FIRST_PAGE, ItemWindow, OLDER_PAGE};

use super::{add_session, moe, settle, sync_mirror};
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

/// A conversation with every row shape: questions, one answer split in two chunks, runs of tool calls, a thought, a turn end.
fn fill(m: &mut Moe, id: u64, turns: usize) {
    let t = &mut m.session_mut(id).unwrap().t;
    for i in 0..turns {
        t.push_user(format!("question {i}"), vec![]);
        t.items.push(Item::Thought { text: format!("thinking {i}") });
        t.items.push(tool(i * 3));
        t.items.push(tool(i * 3 + 1));
        t.items.push(Item::Agent { text: format!("answer {i} part one. "), images: vec![] });
        t.items.push(Item::TurnEnd { secs: 1, stop: "end_turn".into() });
        t.items.push(Item::Agent { text: format!("part two {i}."), images: vec![] });
    }
}

/// Rows with the items each one holds, read from a window.
fn rows_with_items(win: ItemWindow<'_>) -> Vec<((usize, usize), Vec<Item>)> {
    crate::view::rows_in(win).into_iter().map(|(a, b)| ((a, b), win.range(a..b).cloned().collect())).collect()
}

fn load_all(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id: u64) {
    for _ in 0..40 {
        if !m.update(vcx, |m, _| m.ask_older(id)) {
            return;
        }
        sync_mirror(m, vcx);
    }
    panic!("older pages never ended");
}

#[gpui::test]
fn the_mirror_and_the_old_path_give_the_same_rows(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "p612-rows", "chat", "/tmp/p612");
    m.update(vcx, |m, _| fill(m, id, 10)); // 70 items: inside the first page
    sync_mirror(&m, vcx);
    m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        let old = rows_with_items(ItemWindow::whole(&s.transcript().items));
        let new = rows_with_items(m.items_of(s));
        assert!(m.items_rev(s).0, "the view reads the mirror");
        assert!(!old.is_empty());
        assert_eq!(new, old, "the same rows with the same items");
        assert_eq!(m.chat_rows(s).as_slice(), old.iter().map(|r| r.0).collect::<Vec<_>>().as_slice());
        assert_eq!(m.items_of(s).len(), s.transcript().items.len());
    });
}

#[gpui::test]
fn a_long_session_shows_every_item_after_scrolling_to_the_top(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "p612-long", "chat", "/tmp/p612");
    m.update(vcx, |m, _| fill(m, id, 143)); // 1001 items
    sync_mirror(&m, vcx);
    let total = m.update(vcx, |m, _| m.sessions().get(id).unwrap().transcript().items.len());
    assert_eq!(total, 1001);
    m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        let w = m.items_of(s);
        assert_eq!((w.len(), w.base()), (1001, 1001 - FIRST_PAGE), "opening holds the newest page only");
    });
    load_all(&m, vcx, id);
    m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        let w = m.items_of(s);
        assert_eq!((w.base(), w.len()), (0, 1001));
        let seen: Vec<Item> = rows_with_items(w).into_iter().flat_map(|r| r.1).collect();
        let old: Vec<Item> = rows_with_items(ItemWindow::whole(&s.transcript().items)).into_iter().flat_map(|r| r.1).collect();
        assert_eq!(seen, old, "scrolling to the top shows every item the old path shows");
        assert_eq!(rows_with_items(w), rows_with_items(ItemWindow::whole(&s.transcript().items)));
        let _ = OLDER_PAGE;
    });
}

#[gpui::test]
fn the_first_row_of_a_partial_window_is_never_a_cut_run(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "p612-cut", "chat", "/tmp/p612");
    m.update(vcx, |m, _| fill(m, id, 30)); // 210 items, the window starts mid-turn
    sync_mirror(&m, vcx);
    m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        let w = m.items_of(s);
        assert!(w.has_older());
        let rows = m.chat_rows(s);
        let whole = crate::view::transcript_rows(&s.transcript().items);
        // Every row shown is a row of the whole transcript, with the same bounds.
        for r in rows.iter() {
            assert!(whole.contains(r), "{r:?} is not a row of the whole transcript");
        }
        assert!(rows.first().is_some_and(|r| r.0 >= w.base()));
    });
    settle(&m, vcx);
}
