//! Card #625: Moe opens on the chat (or board) the last run ended on. The key is saved when the screen changes, never at quit; an
//! archived or deleted chat falls back to what Moe always did; a transcript that grew while Moe was closed opens at its end.

use gpui::TestAppContext;
use moe_ui::last_view::{LastView, ScrollMark};
use moe_ui::nav::Screen;

use super::{add_session, moe, restart};

type M = gpui::Entity<super::Moe>;
type Vcx = gpui::VisualTestContext;

/// Saves the sessions' rows (the next run reads them) and waits until the writes are on disk.
fn persist(m: &M, vcx: &mut Vcx, ids: &[u64]) {
    let ids = ids.to_vec();
    m.update(vcx, |m, _| ids.iter().for_each(|&id| m.save(id)));
    assert!(m.update(vcx, |m, _| m.barrier()));
    moe_host::store::flush();
}

fn on_screen(m: &M, vcx: &mut Vcx) -> Screen {
    m.update(vcx, |m, _| m.current_screen())
}

#[gpui::test]
fn the_session_open_at_restart_is_open_again(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "n625-a", "chat", "/tmp/n625");
    let b = add_session(&m, vcx, "n625-b", "chat", "/tmp/n625");
    persist(&m, vcx, &[a, b]);
    m.update(vcx, |m, cx| {
        m.select(a, cx);
        m.select(b, cx);
    });
    let (m2, vcx2) = restart(cx);
    assert_eq!(on_screen(&m2, vcx2), Screen::Session("n625-b".into()));
    assert!(m2.update(vcx2, |m, _| m.current_id()).is_some());
}

#[gpui::test]
fn an_archived_or_deleted_chat_opens_as_usual(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "n625-c", "chat", "/tmp/n625c");
    persist(&m, vcx, &[a]);
    m.update(vcx, |m, cx| m.select(a, cx));
    // Archived since: the setting still names it.
    m.update(vcx, |m, cx| m.archive_sessions(vec![a], cx));
    persist(&m, vcx, &[a]);
    moe_host::store::set_setting("test", "last_view", &LastView { screen: Screen::Session("n625-c".into()), scroll: None }.encode());
    let (m2, vcx2) = restart(cx);
    assert_eq!(on_screen(&m2, vcx2), Screen::NewChat, "an archived chat is not reopened");
    // Gone altogether.
    moe_host::store::set_setting("test", "last_view", &LastView { screen: Screen::Session("n625-nobody".into()), scroll: None }.encode());
    let (m3, vcx3) = restart(cx);
    assert_eq!(on_screen(&m3, vcx3), Screen::NewChat, "a deleted chat is not reopened");
}

#[gpui::test]
fn the_board_tab_comes_back(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| m.open_board("/tmp/n625-board".into(), cx));
    let (m2, vcx2) = restart(cx);
    assert_eq!(on_screen(&m2, vcx2), Screen::Board("/tmp/n625-board".into()));
}

/// The scroll comes back where it was; if the chat grew, or the reader was at the end, it opens at the end.
#[gpui::test]
fn scroll_returns_unless_the_chat_has_news(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let rows: Vec<(usize, usize)> = (0..10).map(|i| (i, i + 1)).collect();
    let at = |m: &M, vcx: &mut Vcx| m.update(vcx, |m, _| m.list.logical_scroll_top().item_ix);
    let apply = |m: &M, vcx: &mut Vcx, mark: ScrollMark| {
        let rows = rows.clone();
        m.update(vcx, |m, _| {
            m.list.reset(10);
            m.restore_scroll = Some((7, mark));
            m.apply_restore_scroll(7, &rows, 10);
            assert!(m.restore_scroll.is_none(), "applied once");
        });
    };
    apply(&m, vcx, ScrollMark { item: 4, offset: 12.0, items: 10, follow: false });
    assert_eq!(at(&m, vcx), 4);
    assert!(!m.update(vcx, |m, _| m.list.is_following_tail()));
    apply(&m, vcx, ScrollMark { item: 4, offset: 0.0, items: 8, follow: false });
    assert_ne!(at(&m, vcx), 4, "two items arrived: the end, not the old place");
    apply(&m, vcx, ScrollMark { item: 4, offset: 0.0, items: 10, follow: true });
    assert_ne!(at(&m, vcx), 4, "the reader was at the end");
}

/// A screen change is one small write, and it carries the scroll of the chat it belongs to; it never waits for the quit.
#[gpui::test]
fn saving_the_view_is_one_small_write(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "n625-d", "chat", "/tmp/n625d");
    persist(&m, vcx, &[a]);
    m.update(vcx, |m, cx| m.select(a, cx));
    let mark = ScrollMark { item: 3, offset: 5.0, items: 9, follow: false };
    let limit = std::time::Duration::from_millis(50);
    let took = super::quickest(limit, || {
        m.update(vcx, |m, _| {
            m.scroll_mark = Some(("n625-d".into(), mark));
            let t = std::time::Instant::now();
            m.save_last_view();
            t.elapsed()
        })
    });
    assert!(took < limit, "one setting write took {took:?}; the quit budget is 500 ms");
    let saved = LastView::decode(&moe_host::store::setting("last_view").expect("written")).expect("readable");
    assert_eq!(saved, LastView { screen: Screen::Session("n625-d".into()), scroll: Some(mark) });
    // A mark of another chat is not this one's scroll.
    m.update(vcx, |m, _| {
        m.scroll_mark = Some(("other".into(), mark));
        m.save_last_view();
    });
    let saved = LastView::decode(&moe_host::store::setting("last_view").expect("written")).expect("readable");
    assert_eq!(saved.scroll, None);
}
