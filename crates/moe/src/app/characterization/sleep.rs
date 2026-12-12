//! Card #509: a plan limit puts the agent to sleep and the wake ends it, whole on the Host actor. The shell posts the failed turn and
//! the "Wake now" click, and only shows what the Host parks (`Done::sleep_effects`) and the snapshot. No sleeps: `settle` is the barrier.

use gpui::TestAppContext;

use super::{add_session, moe, settle};

#[gpui::test]
fn a_quota_limit_puts_the_session_to_sleep_and_wake_now_ends_it(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "sl-k", "chat", "/tmp/sl-509");
    // The settings live in a database every test of the binary shares: start from the default mode and from nobody asleep.
    m.update(vcx, |m, _| {
        m.with_host(move |h| {
            h.limit_mode = moe_core::sleep::LimitMode::default();
            h.sleeps = moe_core::sleep::Sleeps::default();
        });
    });
    // The turn is running when the limit hits: the Host cuts it.
    m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter_mut().find(|s| s.id == id).unwrap().running = true));
    m.update(vcx, |m, cx| m.turn_failed(id, "You've hit your usage limit", None, cx));
    settle(&m, vcx);
    let (until, cut) = m.update(vcx, |m, _| (m.sleeping_until(id), m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().sleep_cut)));
    assert!(until.is_some(), "the snapshot the shell draws from shows the sleep");
    assert!(cut, "the running turn was cut by the limit");
    // The turn ended; "Wake now" posts to the Host, which clears the sleep and the cut.
    m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter_mut().find(|s| s.id == id).unwrap().running = false));
    m.update(vcx, |m, cx| m.wake_now(id, cx));
    settle(&m, vcx);
    let (until, cut) = m.update(vcx, |m, _| (m.sleeping_until(id), m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().sleep_cut)));
    assert_eq!(until, None);
    assert!(!cut);
}

/// A click on a session the Host does not have yet is refused quietly.
#[gpui::test]
fn wake_now_for_an_unknown_session_does_not_panic(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| m.wake_now(987_654, cx));
    m.update(vcx, |m, cx| m.turn_failed(987_654, "You've hit your usage limit", None, cx));
    settle(&m, vcx);
}
