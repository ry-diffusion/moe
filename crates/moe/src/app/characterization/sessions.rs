//! Card #450: the session-set operations that moved to `Host` and write to the store (archive, fork, rewind, rename).
//! They live here, not in moe-host, because the host's own tests share one writer with its quit tests.

use gpui::TestAppContext;
use moe_core::Item;

use super::{add_session, moe};

#[gpui::test]
fn archiving_clears_the_screen_and_unarchiving_a_full_set_restores_them(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let (a, b, c) = (add_session(&m, vcx, "s450-a", "chat", "/tmp/s450"), add_session(&m, vcx, "s450-b", "chat", "/tmp/s450"), add_session(&m, vcx, "s450-c", "chat", "/tmp/s450"));
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.current = Some(a));
        m.with_host(move |h| h.archive_sessions(&[a, b]));
        let flags: Vec<bool> = [a, b, c].into_iter().map(|id| m.with_host(move |h| h.session(id).unwrap().archived)).collect();
        assert_eq!(flags, [true, true, false]);
        assert!(m.with_host(move |h| h.current.is_none()));
        m.with_host(move |h| h.archive_sessions(&[a, b]));
        assert!(!m.with_host(move |h| h.session(a).unwrap().archived && !h.session(b).unwrap().archived), "every row archived: unarchive");
    });
}

#[gpui::test]
fn a_fork_carries_the_conversation_and_a_rewind_cuts_it(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s450-fa", "chat", "/tmp/s450");
    let f = add_session(&m, vcx, "s450-fb", "chat", "/tmp/s450");
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.session_mut(a).unwrap().t.push_user("one".into(), vec![]));
        m.with_host(move |h| h.session_mut(a).unwrap().t.push_user("two".into(), vec![]));
        let seed = m.with_host(move |h| h.fork_seed(a, Some(0)).unwrap());
        assert_eq!(seed.items.len(), 1);
        m.with_host(move |h| h.plant_fork(f, seed));
        let n = m.with_host(move |h| h.session(f).unwrap().read_copy());
        assert!(n.fork_context && n.title.ends_with("(fork)") && n.t.items.len() == 1);
        assert_eq!(m.with_host(move |h| h.fork_seed(a, None).unwrap().items.len()), 2);
        let (text, _, _) = m.with_host(move |h| h.rewind_session(a, 1).unwrap());
        assert_eq!(text, "two");
        let s = m.with_host(move |h| h.session(a).unwrap().read_copy());
        assert!(matches!(&s.t.items.to_vec()[..], [Item::User { .. }]) && s.fork_context && s.t.resume.is_none());
        assert!(m.with_host(move |h| h.rewind_session(a, 5).is_none()));
    });
}

#[gpui::test]
fn renaming_locks_the_title_and_an_empty_name_changes_nothing(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "s450-ra", "chat", "/tmp/s450");
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.rename_session(a, ""));
        assert!(!m.with_host(move |h| h.session(a).unwrap().title_locked));
        m.with_host(move |h| h.rename_session(a, "Mine"));
        let s = m.with_host(move |h| h.session(a).unwrap().read_copy());
        assert!(s.title_locked && s.title == "Mine");
    });
}
