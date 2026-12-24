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

/// What a restart would load: the rows of the database, read after the writer has drained.
fn on_disk(key: &str) -> Option<moe_host::session::Session> {
    moe_host::store::flush();
    let mut n = 1_000_000;
    moe_host::store::load_rows(|| {
        n += 1;
        n
    })
    .into_iter()
    .find(|s| s.key == key)
}

#[gpui::test]
fn an_archive_shows_at_once_and_survives_a_restart(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s536-aa", "chat", "/tmp/s536-a");
    let b = add_session(&m, vcx, "s536-ab", "chat", "/tmp/s536-a");
    m.update(vcx, |m, _| m.with_host(move |h| h.save(a)));
    m.update(vcx, |m, _| m.with_host(move |h| h.save(b)));
    settle(&m, vcx);
    m.update(vcx, |m, cx| {
        m.archive_sessions(vec![a], cx);
        assert!(m.sessions().get(a).unwrap().archived(), "shown before the Host answered");
        assert!(!m.snap.session(a).unwrap().archived);
        assert!(!m.sessions().get(b).unwrap().archived());
    });
    settle(&m, vcx);
    m.update(vcx, |m, _| {
        assert!(m.opt_pending.is_empty() && m.snap.session(a).unwrap().archived);
    });
    assert!(on_disk("s536-aa").is_some_and(|s| s.archived), "the archive is in the database a restart loads");
    assert!(on_disk("s536-ab").is_some_and(|s| !s.archived));
    // Archiving what is archived brings it back, through the same door.
    m.update(vcx, |m, cx| m.archive_sessions(vec![a], cx));
    settle(&m, vcx);
    assert!(on_disk("s536-aa").is_some_and(|s| !s.archived));
}

#[gpui::test]
fn a_delete_hides_at_once_forgets_when_it_lands_and_survives_a_restart(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s536-da", "chat", "/tmp/s536-d");
    let b = add_session(&m, vcx, "s536-db", "chat", "/tmp/s536-d");
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.save(a));
        m.with_host(move |h| h.save(b));
    });
    settle(&m, vcx);
    assert!(on_disk("s536-da").is_some());
    m.update(vcx, |m, cx| {
        m.selected_sessions.insert(a);
        m.delete_sessions(vec![a], cx);
        assert!(m.sessions().get(a).is_none(), "hidden before the Host answered");
        assert!(m.sessions().all().all(|s| s.id() != a));
        assert!(m.snap.session(a).is_some());
        assert!(m.sessions().get(b).is_some());
    });
    settle(&m, vcx);
    m.update(vcx, |m, _| {
        assert!(m.opt_pending.is_empty() && m.snap.session(a).is_none());
        assert!(!m.selected_sessions.contains(&a), "the shell's traces went when the Host answered");
    });
    assert!(on_disk("s536-da").is_none(), "gone from the database");
    assert!(on_disk("s536-db").is_some());
}

#[gpui::test]
fn a_delete_of_nothing_the_host_has_shows_the_rows_again(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s536-dc", "chat", "/tmp/s536-d");
    settle(&m, vcx);
    m.update(vcx, |m, cx| {
        let token = m.opt_begin(crate::app::optimistic::Opt::Delete { ids: vec![a] });
        assert!(m.sessions().get(a).is_none());
        m.opt_settle(token, async { Some(false) }, cx);
    });
    settle(&m, vcx);
    m.update(vcx, |m, _| assert!(m.sessions().get(a).is_some(), "refused: the row is back"));
}

#[gpui::test]
fn a_fork_and_a_rewind_show_in_the_sidebar_and_the_chat_through_the_snapshot(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s536-fa", "chat", "/tmp/s536-f");
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.session_mut(a).unwrap().t.push_user("one".into(), vec![]));
        m.with_host(move |h| h.session_mut(a).unwrap().t.push_user("two".into(), vec![]));
    });
    settle(&m, vcx);
    let new = m.update(vcx, |m, cx| {
        let before: std::collections::HashSet<u64> = m.sessions().all().map(moe_proto::SessionRead::id).collect();
        m.fork_at(a, 0, cx);
        // The new row is the Host's insert (it answers the id); what the fork planted in it comes by the snapshot.
        m.sessions().all().map(moe_proto::SessionRead::id).find(|id| !before.contains(id)).expect("the fork's session exists")
    });
    settle(&m, vcx);
    m.update(vcx, |m, _| {
        let f = m.sessions().get(new).unwrap();
        assert!(f.display_title().ends_with("(fork)"), "the sidebar shows it");
        assert_eq!(f.transcript().items.len(), 1, "the chat has the conversation up to the message");
        assert_eq!(m.current_id(), Some(new), "and it is on screen");
        assert_eq!(m.sessions().get(a).unwrap().transcript().items.len(), 2, "the original is untouched");
    });
    m.update(vcx, |m, _| m.hpost("rewind", move |h| drop(h.rewind_session(a, 1))));
    settle(&m, vcx);
    m.update(vcx, |m, _| {
        let s = m.sessions().get(a).unwrap();
        assert_eq!(s.transcript().items.len(), 1, "the chat shows the rewind");
    });
}

#[gpui::test]
fn a_move_reorders_the_sidebar_and_a_halt_stops_nothing_else(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let (a, b, c) = (add_session(&m, vcx, "s536-ma", "chat", "/tmp/s536-m"), add_session(&m, vcx, "s536-mb", "chat", "/tmp/s536-m"), add_session(&m, vcx, "s536-mc", "chat", "/tmp/s536-m"));
    settle(&m, vcx);
    let order = |m: &mut crate::app::Moe| -> Vec<u64> { m.sessions().all().map(moe_proto::SessionRead::id).filter(|id| [a, b, c].contains(id)).collect() };
    let before = m.update(vcx, |m, _| order(m));
    assert_eq!(before, [a, b, c]);
    m.update(vcx, |m, cx| m.move_session(c, a, cx));
    settle(&m, vcx);
    assert_eq!(m.update(vcx, |m, _| order(m)), [c, a, b]);
    m.update(vcx, |m, _| m.door_halt_session(b));
    settle(&m, vcx);
    m.update(vcx, |m, _| assert!(m.sessions().get(b).is_some() && !m.sessions().get(b).unwrap().running()));
}
