//! Card #612 (B of #355): the chat, the inspector, the ask and the badges read the session mirror, not `Session::t.items`.
//! Parity: the same transcript read through the old path (the session's own items) and through the mirror gives the same
//! rows and the same items in every row. Long session: a window of the newest page grows to the whole transcript as the
//! view scrolls up, with no row moving under the reader.

use gpui::TestAppContext;
use moe_core::{Item, Tool, ToolStatus};
use moe_proto::client::{FIRST_PAGE, ItemWindow, OLDER_PAGE};

use super::{add_session, moe, settle, sync_mirror_of};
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
        t.items.push(Item::Thought { text: format!("thinking {i}"), at: 0, ms: 0 });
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

fn load_all(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id: u64, key: &str) {
    for _ in 0..40 {
        if !m.update(vcx, |m, _| m.ask_older(id)) {
            return;
        }
        sync_mirror_of(m, vcx, &[key]);
    }
    panic!("older pages never ended");
}

#[gpui::test]
fn the_mirror_and_the_old_path_give_the_same_rows(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "p612-rows", "chat", "/tmp/p612");
    m.update(vcx, |m, _| fill(m, id, 10)); // 70 items: inside the first page
    sync_mirror_of(&m, vcx, &["p612-rows"]);
    m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        let old = rows_with_items(ItemWindow::whole(&s.transcript().items));
        let new = rows_with_items(m.items_of(s));
        assert!(m.items_rev(s).0, "the view reads the mirror");
        assert_ne!(old.len(), 0);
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
    sync_mirror_of(&m, vcx, &["p612-long"]);
    let total = m.update(vcx, |m, _| m.sessions().get(id).unwrap().transcript().items.len());
    assert_eq!(total, 1001);
    m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        let w = m.items_of(s);
        assert_eq!((w.len(), w.base()), (1001, 1001 - FIRST_PAGE), "opening holds the newest page only");
    });
    load_all(&m, vcx, id, "p612-long");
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
    sync_mirror_of(&m, vcx, &["p612-cut"]);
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

/// The view scrolls to the top and the pages come in one by one: the row the reader was looking at is the same row after each page
/// (the list moved its scroll anchor with the rows spliced in before it), and at the end every item is a row of the list.
#[gpui::test]
fn scrolling_to_the_top_of_1000_items_does_not_jump(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "p612-jump", "chat", "/tmp/p612");
    m.update(vcx, |m, _| {
        fill(m, id, 143); // 1001 items
        m.session_mut(id).unwrap().transcript_loaded = true;
        m.with_host(move |h| h.current = Some(id));
    });
    sync_mirror_of(&m, vcx, &["p612-jump"]);
    let frame = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| {
        m.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        sync_mirror_of(m, vcx, &["p612-jump"]);
        m.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
    };
    frame(&m, vcx);
    // The reader goes to the very top of what is loaded.
    m.update(vcx, |m, _| m.list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: gpui::px(0.) }));
    // What the reader looks at: the item index the row under the scroll anchor starts at.
    let anchor = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| {
        m.update(vcx, |m, _| {
            let s = m.sessions().get(id).unwrap();
            let rows = m.chat_rows(s);
            let top = m.list.logical_scroll_top();
            (rows.get(top.item_ix).map(|r| r.0), top.offset_in_item, m.items_of(s).base())
        })
    };
    let (mut pinned, _, mut base) = anchor(&m, vcx);
    assert!(pinned.is_some(), "the anchor is a row");
    let mut loads = 0;
    for _ in 0..40 {
        frame(&m, vcx);
        let (row, off, b) = anchor(&m, vcx);
        if b != base {
            loads += 1;
            base = b;
        }
        assert_eq!(row, pinned, "the row under the reader moved after a page came in (base {b})");
        assert_eq!(off, gpui::px(0.));
        if b == 0 {
            break;
        }
        // The reader keeps scrolling up: back to the top of the rows now loaded.
        m.update(vcx, |m, _| m.list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: gpui::px(0.) }));
        pinned = anchor(&m, vcx).0;
    }
    assert!(loads >= 1, "the view asked for older pages by itself");
    let (base, ends) = m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        (m.items_of(s).base(), m.chat_rows(s).last().map(|r| r.1))
    });
    assert_eq!(base, 0, "every page came in");
    assert_eq!(ends, Some(1001));
    // Every row of the old path is a row of the list, and the list has exactly that many (+ the footer).
    m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        assert_eq!(m.chat_rows(s).as_slice(), crate::view::transcript_rows(&s.transcript().items).as_slice());
        assert_eq!(m.list.item_count(), m.chat_rows(s).len() + 1);
    });
}

/// The inspector's digest comes from the host over the whole transcript: a subagent call and a diff that sit far behind the newest page
/// (the mirror holds only that page) are still listed, exactly as the old path lists them, and the request goes out once per change.
#[gpui::test]
fn the_digest_of_a_long_session_has_what_the_old_part_holds(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "p612-digest", "chat", "/w612");
    m.update(vcx, |m, _| {
        let t = &mut m.session_mut(id).unwrap().t;
        t.apply(&serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call", "toolCallId": "a1", "title": "Agent: look around", "kind": "other", "status": "completed"}}));
        t.apply(&serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call", "toolCallId": "e1", "title": "edit", "kind": "edit", "status": "completed", "content": [{"type": "diff", "path": "/w612/old.rs", "oldText": "1", "newText": "2"}]}}));
    });
    m.update(vcx, |m, _| fill(m, id, 30)); // 210 more items: the two tools are behind the newest page
    sync_mirror_of(&m, vcx, &["p612-digest"]);
    let old = m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        assert!(m.items_of(s).base() > 2, "the mirror's window does not hold the old tools");
        moe_host::search::digest_of_transcript(s.transcript(), s.cwd())
    });
    assert_eq!((old.agent_tools.len(), old.review_files.len()), (1, 1));
    // First call asks; the answer lands once the host has served it.
    m.update(vcx, |m, _| assert_eq!(m.digest(m.sessions().get(id).unwrap()).agent_tools, vec![]));
    settle(&m, vcx);
    let got = m.update(vcx, |m, _| m.digest(m.sessions().get(id).unwrap()));
    assert_eq!(*got, old, "the host's digest is the whole transcript's");
    // Nothing changed: the same digest, no new request.
    let again = m.update(vcx, |m, _| m.digest(m.sessions().get(id).unwrap()));
    assert!(std::rc::Rc::ptr_eq(&got, &again));
}

/// ⌘F looks through the whole transcript, as it did before the chat read a window: the only match is in an old item, far behind the newest
/// page, and the find still finds it once the older pages came in (the chat fetches them while the find waits).
#[gpui::test]
fn chat_find_finds_a_match_in_an_old_item_beyond_the_first_page(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "p612-find", "chat", "/tmp/p612");
    m.update(vcx, |m, _| {
        m.session_mut(id).unwrap().t.items.push(Item::Agent { text: "the zzneedle sits in the oldest answer".into(), images: vec![] });
        fill(m, id, 143);
        m.session_mut(id).unwrap().transcript_loaded = true;
        m.with_host(move |h| h.current = Some(id));
    });
    sync_mirror_of(&m, vcx, &["p612-find"]);
    let frame = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| {
        m.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        sync_mirror_of(m, vcx, &["p612-find"]);
        m.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
    };
    frame(&m, vcx);
    m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        assert!(m.items_of(s).base() > 0, "the window does not hold the old item");
    });
    vcx.update(|w, cx| {
        m.update(cx, |m, cx| {
            m.chat_find.update(cx, |s, cx| s.set_value("zzneedle", w, cx));
            m.open_chat_find(w, cx);
        });
    });
    for _ in 0..40 {
        frame(&m, vcx);
        if !m.update(vcx, |m, _| m.ui.chat_find_wait) {
            break;
        }
    }
    m.update(vcx, |m, _| {
        let s = m.sessions().get(id).unwrap();
        assert_eq!(m.items_of(s).base(), 0, "the find brought every page in");
        assert!(!m.ui.chat_find_wait);
        // The same rows the whole transcript gives, and the match is the row of item 0.
        let want = crate::search::matching_rows(ItemWindow::whole(&s.transcript().items), &crate::view::transcript_rows(&s.transcript().items), "zzneedle");
        assert_eq!(want, vec![0]);
        assert_eq!(m.ui.chat_find_matches, want);
    });
}
