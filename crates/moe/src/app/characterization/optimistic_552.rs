//! Card #552: a session the shell creates shows at once (`Opt::Insert`) and the Host adopts it in the mailbox's order. The Host and the shell
//! run when told to (`settle`); no sleeps.

use std::sync::Arc;

use gpui::TestAppContext;
use moe_acp::AgentKind;

use super::{add_session, moe, settle};
use crate::app::optimistic::Opt;

fn ids(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext) -> Vec<u64> {
    m.update(vcx, |m, _| m.sessions().all().map(moe_proto::SessionRead::id).collect())
}

#[gpui::test]
fn a_created_session_shows_at_once_without_a_second_row_when_the_host_publishes(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s552-a", "chat", "/tmp/s552-a");
    settle(&m, vcx);
    let (new, key) = m.update(vcx, |m, cx| {
        let new = m.create_background_session(AgentKind::Claude, "/tmp/s552-a".into(), None, None, cx);
        // Nothing ran: the Host has not seen it, and the sidebar already has it, at the top, with the key the Host will keep.
        assert!(m.snap.session(new).is_none());
        let all: Vec<u64> = m.sessions().all().map(moe_proto::SessionRead::id).collect();
        assert_eq!(all.first(), Some(&new));
        (new, m.sessions().get(new).unwrap().key().to_string())
    });
    settle(&m, vcx);
    m.update(vcx, |m, _| {
        assert!(m.opt_pending.is_empty(), "the answer ended the overlay");
        assert_eq!(m.snap.session(new).unwrap().key, key, "what was shown is what the Host holds");
    });
    let all = ids(&m, vcx);
    assert_eq!(all.iter().filter(|i| **i == new).count(), 1, "no duplicate row");
    assert!(all.contains(&a));
}

#[gpui::test]
fn an_edit_right_after_a_create_lands_on_the_new_session(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s552-b", "chat", "/tmp/s552-b");
    settle(&m, vcx);
    let new = m.update(vcx, |m, cx| m.create_session(AgentKind::Claude, "/tmp/s552-b".into(), None, cx));
    settle(&m, vcx);
    m.update(vcx, |m, _| {
        assert_eq!(m.current_id(), Some(new), "the new session is on screen");
        assert_ne!(new, a);
        assert!(m.snap.session(new).is_some() && m.snap.session(a).is_some());
    });
}

fn insert(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, prev: Option<u64>, reply: Option<bool>) -> u64 {
    m.update(vcx, |m, cx| {
        let id = m.host.reserve_session_id();
        let s = moe_host::sessions::fresh_session(id, AgentKind::Claude, "/tmp/s552-r".into(), None, None, moe_core::Level::default(), "default");
        let token = m.opt_begin(Opt::Insert { session: Arc::new(s), prev });
        m.door_set_current(Some(id));
        assert_eq!(m.current_id(), Some(id));
        m.opt_settle(token, async move { reply }, cx);
        id
    })
}

#[gpui::test]
fn a_refused_insert_leaves_no_ghost_and_the_focus_goes_back(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s552-c", "chat", "/tmp/s552-r");
    settle(&m, vcx);
    m.update(vcx, |m, _| m.door_set_current(Some(a)));
    settle(&m, vcx);
    let ghost = insert(&m, vcx, Some(a), Some(false));
    assert!(ids(&m, vcx).contains(&ghost), "shown until the Host answers");
    settle(&m, vcx);
    assert!(!ids(&m, vcx).contains(&ghost), "the Host refused: the ghost is gone from the sidebar");
    m.update(vcx, |m, _| {
        assert!(m.opt_pending.is_empty() && m.sessions().get(ghost).is_none());
        assert_eq!(m.current_id(), Some(a), "whoever was on it goes to the session before");
    });
    assert!(ids(&m, vcx).contains(&a));
}

#[gpui::test]
fn a_failed_create_with_nothing_before_it_goes_to_no_session_without_panic(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    settle(&m, vcx);
    m.update(vcx, |m, _| m.door_set_current(None));
    settle(&m, vcx);
    // The Host never answered (`None`: the actor is gone or the message waited too long), and the one before it is gone too.
    let ghost = insert(&m, vcx, Some(9_999_999), None);
    settle(&m, vcx);
    m.update(vcx, |m, _| {
        assert!(m.sessions().get(ghost).is_none() && m.opt_pending.is_empty());
        assert_eq!(m.current_id(), None, "no session to go back to: none");
    });
}
