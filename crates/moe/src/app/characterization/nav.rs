//! Card #450: every screen change is one history entry, so ⌘[ / ⌘] and the toolbar ‹ › walk them.

use gpui::TestAppContext;
use moe_ui::nav::Screen;

use super::{add_session, moe};

/// Open A, then B, then the board, then a new chat: back walks new chat → board → B → A and forward walks back.
#[gpui::test]
fn back_and_forward_walk_a_b_the_board_and_a_new_chat(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "n450-a", "chat", "/tmp/n450");
    let b = add_session(&m, vcx, "n450-b", "chat", "/tmp/n450");
    let at = |m: &gpui::Entity<super::Moe>, vcx: &mut gpui::VisualTestContext| m.update(vcx, |m, _| m.current_screen());
    m.update(vcx, |m, cx| {
        m.select(a, cx);
        m.select(b, cx);
        m.open_board("/tmp/n450".into(), cx);
        m.navigate(Screen::NewChat, cx);
    });
    assert_eq!(at(&m, vcx), Screen::NewChat);
    let mut back = vec![];
    while m.update(vcx, |m, _| m.can_go(true)) {
        m.update(vcx, |m, cx| m.go(true, cx));
        back.push(at(&m, vcx));
    }
    assert_eq!(back, [Screen::Board("/tmp/n450".into()), Screen::Session("n450-b".into()), Screen::Session("n450-a".into())]);
    assert_eq!(m.update(vcx, |m, _| m.with_host(move |h| h.current)), Some(a));
    let mut forth = vec![];
    while m.update(vcx, |m, _| m.can_go(false)) {
        m.update(vcx, |m, cx| m.go(false, cx));
        forth.push(at(&m, vcx));
    }
    assert_eq!(forth, [Screen::Session("n450-b".into()), Screen::Board("/tmp/n450".into()), Screen::NewChat]);
    // The history was saved, so a restart gets it back (keys, not ids).
    let saved = moe_host::store::setting("nav_history").expect("saved");
    assert_eq!(moe_ui::nav::Nav::decode(&saved).entries().len(), 4);
}

/// A board opened from the sidebar clears the session, and selecting a session from the board leaves it.
#[gpui::test]
fn the_board_is_a_screen_and_selecting_leaves_it(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "n450-c", "chat", "/tmp/n450c");
    m.update(vcx, |m, cx| {
        m.open_board("/tmp/n450c".into(), cx);
        assert!(m.board.is_some() && m.with_host(move |h| h.current.is_none()));
        m.select(a, cx);
        assert!(m.board.is_none() && m.with_host(move |h| h.current == Some(a)));
        m.go(true, cx);
        assert!(m.board.is_some());
    });
}
