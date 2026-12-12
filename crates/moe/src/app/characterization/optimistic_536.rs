//! Card #536: the session edits the sidebar shows at once and the Host decides (rename, archive, delete), and the ones that only
//! post (fork, rewind, halt, move). Each test reads the same read model the sidebar reads (`Moe::sessions`), never the Host's list.
//! The Host and the shell run when told to (`settle`); no sleeps.

use gpui::TestAppContext;

use super::{add_session, moe, settle};

fn title(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, id: u64) -> Option<String> {
    m.update(vcx, |m, _| m.sessions().get(id).map(|s| s.display_title().to_string()))
}

#[gpui::test]
fn a_rename_shows_before_the_host_answers_and_is_in_the_snapshot_after(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s536-ra", "chat", "/tmp/s536-r");
    settle(&m, vcx);
    m.update(vcx, |m, cx| {
        m.door_rename_session(a, "Mine", cx);
        // Nothing ran yet: the Host has not seen the message, and the sidebar already shows the name.
        assert_eq!(m.sessions().get(a).unwrap().display_title(), "Mine");
        assert!(!m.snap.session(a).unwrap().title_locked);
    });
    settle(&m, vcx);
    m.update(vcx, |m, _| {
        assert!(m.opt_pending.is_empty(), "the answer ended the optimistic edit");
        assert_eq!(m.snap.session(a).unwrap().title, "Mine", "the snapshot carries it");
        assert!(m.snap.session(a).unwrap().title_locked);
    });
    assert_eq!(title(&m, vcx, a).as_deref(), Some("Mine"));
}

#[gpui::test]
fn a_refused_rename_goes_back(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s536-rb", "chat", "/tmp/s536-r");
    settle(&m, vcx);
    let before = title(&m, vcx, a).unwrap();
    m.update(vcx, |m, cx| {
        let token = m.opt_begin(crate::app::optimistic::Opt::Rename { id: a, title: "Nope".into() });
        assert_eq!(m.sessions().get(a).unwrap().display_title(), "Nope");
        m.opt_settle(token, async { Some(false) }, cx);
    });
    settle(&m, vcx);
    assert_eq!(title(&m, vcx, a).unwrap(), before, "the Host refused: the row is back");
    // A session the Host does not have refuses for real.
    m.update(vcx, |m, cx| m.door_rename_session(9_999_999, "Ghost", cx));
    settle(&m, vcx);
    m.update(vcx, |m, _| assert!(m.opt_pending.is_empty() && m.sessions().get(9_999_999).is_none()));
}
