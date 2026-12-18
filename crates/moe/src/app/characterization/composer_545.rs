//! Card #545: the composer's writes (`Send`, `Steer`, `Cancel`, `Stop`) keep their order and their effect while the shell stops
//! waiting for the Host on them. These were written before the dispatch changed: a Send followed by a Steer reaches the session in
//! that order, and the stop button stops. Each waits for the effect with `finish`/`barrier`, never with a sleep.

use gpui::TestAppContext;
use moe_proto::{Command, Delivery};

use super::{add_session, moe, ui_writes};

fn send(key: &str, message: &str, priority: Option<Delivery>) -> Command {
    Command::Send { session_id: key.into(), message: message.into(), priority, images: vec![], files: vec![], uploads: vec![] }
}

#[gpui::test]
fn a_send_followed_by_a_steer_arrives_in_that_order(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "c545-order", "chat", "/tmp/c545");
    m.update(vcx, |m, _| m.session_mut(id).unwrap().running = true);
    // All three are issued before any answer is awaited: what the composer does when the user types fast.
    let cmds = vec![send("c545-order", "one", None), Command::Steer { session_id: "c545-order".into(), message: "two".into() }, send("c545-order", "three", Some(Delivery::Later))];
    let answers = ui_writes(&m, vcx, cmds);
    assert!(answers.iter().all(Result::is_ok), "{answers:?}");
    assert!(m.update(vcx, |m, _| m.barrier()));
    let queued = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().queued.iter().map(|q| q.text.clone()).collect::<Vec<_>>()));
    assert_eq!(queued, ["one", "two", "three"]);
    m.update(vcx, |m, _| {
        m.session_mut(id).unwrap().queued.clear();
        m.persist_pending();
    });
}

#[gpui::test]
fn the_stop_button_still_stops(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "c545-stop", "chat", "/tmp/c545");
    m.update(vcx, |m, _| m.session_mut(id).unwrap().running = true);
    let stopped = |m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext| m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().user_stopped));
    assert!(!stopped(&m, vcx));
    let answers = ui_writes(&m, vcx, vec![Command::Cancel { session_id: "c545-stop".into() }]);
    assert!(answers[0].as_ref().is_ok_and(|r| crate::client::payload_json(r)["message"].as_str().unwrap().starts_with("cancelled: ")), "{answers:?}");
    assert!(m.update(vcx, |m, _| m.barrier()));
    assert!(stopped(&m, vcx), "the Host asked the agent to cancel the turn");
    // And a Stop that ends the session, after the Cancel, in order.
    let answers = ui_writes(&m, vcx, vec![Command::Stop { session_id: "c545-stop".into(), end: Some(true), reason: None, lane: None }]);
    assert!(answers[0].is_ok(), "{answers:?}");
    assert!(m.update(vcx, |m, _| m.barrier()));
    assert!(m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().archived)));
}
