//! Card #721: `/clear` and the rewind shrink the transcript, and the screen (the session mirror the chat reads) shows what the Host has,
//! not the old conversation with the new message grafted in. The shell follows the sessions here, as in the app (card #639).
//! The mirror is read directly: `items_of` falls back to the session's own items while the mirror is not fetched, which would hide it.

use gpui::TestAppContext;
use moe_core::Item;

use super::{add_session, moe, settle, sync_mirror_of};
use crate::app::Moe;

fn on_screen(m: &Moe, key: &str) -> Vec<String> {
    let mirror = &m.session_client.as_ref().expect("the shell follows the sessions").1;
    let s = mirror.session(key).expect("the mirror knows the session");
    assert!(s.is_fetched(), "the mirror's page for {key} arrived");
    s.window().iter().map(|it| match it {
        Item::User { text, .. } => text.clone(),
        other => format!("{other:?}"),
    }).collect()
}

fn say(m: &mut Moe, id: u64, text: &str) {
    m.with_host({
        let text = text.to_string();
        move |h| h.session_mut(id).unwrap().t.push_user(text, vec![])
    });
}

#[gpui::test]
fn clear_shows_only_the_brief_and_then_the_brief_and_the_new_message(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let key = "p721-clear";
    let id = add_session(&m, vcx, key, "chat", "/tmp/p721-clear");
    m.update(vcx, |m, _| for i in 0..6 { say(m, id, &format!("old {i}")) });
    sync_mirror_of(&m, vcx, &[key]);
    m.update(vcx, |m, _| assert_eq!(on_screen(m, key).len(), 6));

    // /clear on a plain session plants nothing: the screen is empty.
    m.update(vcx, |m, cx| m.clear_session(id, cx));
    settle(&m, vcx);
    sync_mirror_of(&m, vcx, &[key]);
    m.update(vcx, |m, _| assert_eq!(on_screen(m, key), Vec::<String>::new(), "the old conversation is gone from the screen"));

    m.update(vcx, |m, _| say(m, id, "new message"));
    sync_mirror_of(&m, vcx, &[key]);
    m.update(vcx, |m, _| assert_eq!(on_screen(m, key), ["new message"], "only the new message, nothing of the old rows"));
}

#[gpui::test]
fn clear_with_a_brief_leaves_the_brief_and_the_message(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let key = "p721-brief";
    let id = add_session(&m, vcx, key, "chat", "/tmp/p721-brief");
    m.update(vcx, |m, _| for i in 0..6 { say(m, id, &format!("old {i}")) });
    sync_mirror_of(&m, vcx, &[key]);
    m.update(vcx, |m, _| {
        let cleared = m.door_edit_async(id, moe_host::edit::SessionEdit::Clear { instructions: Some("the brief".into()) });
        drop(cleared);
    });
    settle(&m, vcx);
    sync_mirror_of(&m, vcx, &[key]);
    let after_clear = m.update(vcx, |m, _| on_screen(m, key));
    assert_eq!(after_clear.len(), 1, "the screen shows only the brief: {after_clear:?}");
    assert!(!after_clear.iter().any(|t| t.starts_with("old")));
    m.update(vcx, |m, _| say(m, id, "new message"));
    sync_mirror_of(&m, vcx, &[key]);
    let now = m.update(vcx, |m, _| on_screen(m, key));
    assert_eq!(now.len(), 2, "{now:?}");
    assert_eq!(now[0], after_clear[0]);
    assert_eq!(now[1], "new message");
}

#[gpui::test]
fn a_rewind_shows_the_conversation_up_to_the_message_and_then_the_new_one(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let key = "p721-rewind";
    let id = add_session(&m, vcx, key, "chat", "/tmp/p721-rewind");
    m.update(vcx, |m, _| for i in 0..6 { say(m, id, &format!("m{i}")) });
    sync_mirror_of(&m, vcx, &[key]);
    m.update(vcx, |m, _| assert_eq!(on_screen(m, key).len(), 6));
    m.update(vcx, |m, _| m.hpost("rewind", move |h| drop(h.rewind_session(id, 2))));
    settle(&m, vcx);
    sync_mirror_of(&m, vcx, &[key]);
    m.update(vcx, |m, _| assert_eq!(on_screen(m, key), ["m0", "m1"], "the rows after the message are gone"));
    m.update(vcx, |m, _| say(m, id, "again"));
    sync_mirror_of(&m, vcx, &[key]);
    m.update(vcx, |m, _| assert_eq!(on_screen(m, key), ["m0", "m1", "again"]));
}

/// Card #1150: when the files cannot go back, the conversation stays and the window says so; without files it goes back and the message
/// returns to the composer.
#[gpui::test]
fn a_rewind_whose_files_fail_keeps_the_conversation_and_says_so(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "p1150-rewind", "chat", "/nonexistent/p1150-rewind");
    m.update(vcx, |m, cx| {
        for i in 0..3 { say(m, id, &format!("m{i}")) }
        m.select(id, cx);
    });
    settle(&m, vcx);
    let items = |m: &mut Moe| m.with_host(move |h| h.session(id).unwrap().t.items.len());
    m.update_in(vcx, |m, w, cx| m.perform_rewind(id, 1, true, w, cx));
    // Git is asked off the actor: wait for the answer, whatever thread it comes from.
    for _ in 0..200 {
        settle(&m, vcx);
        if m.update(vcx, |m, _| !m.toasts.shown().is_empty()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    m.update(vcx, |m, cx| {
        assert!(!m.toasts.shown().is_empty(), "the user is told");
        assert_eq!(items(m), 3);
        assert_eq!(m.composer.read(cx).value().to_string(), "");
    });
    m.update_in(vcx, |m, w, cx| m.perform_rewind(id, 1, false, w, cx));
    settle(&m, vcx);
    m.update(vcx, |m, cx| {
        assert_eq!(items(m), 1);
        assert_eq!(m.composer.read(cx).value().to_string(), "m1");
    });
}

/// Card #1150: the answer of a rewind comes late. What was typed meanwhile stays, after the message that comes back.
#[gpui::test]
fn a_draft_typed_before_the_rewind_answers_is_kept(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "p1150-draft", "chat", "/tmp/p1150-draft");
    m.update(vcx, |m, cx| {
        for i in 0..3 { say(m, id, &format!("m{i}")) }
        m.select(id, cx);
    });
    settle(&m, vcx);
    m.update_in(vcx, |m, w, cx| {
        m.perform_rewind(id, 1, false, w, cx);
        m.composer.update(cx, |s, cx| s.set_value("typed since", w, cx));
        m.files = vec![moe_core::FileRef { path: "/tmp/p1150-draft/a.txt".into(), ..Default::default() }];
    });
    settle(&m, vcx);
    m.update(vcx, |m, cx| {
        assert_eq!(m.composer.read(cx).value().to_string(), "m1\n\ntyped since");
        assert_eq!(m.files.len(), 1, "what was attached stays too");
    });
}

/// Card #1150: the composer is one for every session. A message that comes back while another session is open waits for its own.
#[gpui::test]
fn a_message_that_comes_back_waits_for_its_own_session(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "p1150-mine", "chat", "/tmp/p1150-mine");
    let other = add_session(&m, vcx, "p1150-other", "chat", "/tmp/p1150-other");
    m.update(vcx, |m, cx| {
        for i in 0..3 { say(m, id, &format!("m{i}")) }
        m.select(id, cx);
    });
    settle(&m, vcx);
    m.update_in(vcx, |m, w, cx| {
        m.perform_rewind(id, 1, false, w, cx);
        m.select(other, cx);
        m.composer.update(cx, |s, cx| s.set_value("for the other", w, cx));
    });
    let draw = |vcx: &mut gpui::VisualTestContext| {
        settle(&m, vcx);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
    };
    draw(vcx);
    m.update(vcx, |m, cx| {
        assert_eq!(m.current_id(), Some(other));
        assert_eq!(m.with_host(move |h| h.session(id).unwrap().t.items.len()), 1, "the rewind was done");
        assert_eq!(m.composer.read(cx).value().to_string(), "for the other");
        assert_eq!(m.rewound.len(), 1, "it is kept");
    });
    m.update_in(vcx, |m, w, cx| {
        m.composer.update(cx, |s, cx| s.set_value("", w, cx));
        m.select(id, cx);
    });
    draw(vcx);
    m.update(vcx, |m, cx| {
        assert_eq!(m.composer.read(cx).value().to_string(), "m1");
        assert!(m.rewound.is_empty());
    });
}
