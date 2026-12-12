//! Card #507: the UI's actions post to the Host and continue in a spawn when it answers; the UI thread never waits for the actor.
//!
//! The actor is made busy on purpose (a message that holds it until the test lets go: a channel, no sleeps), so the timing claim is
//! measured against a real wait, not assumed. Once the actor is released and every posted message ran (`settle`: the barrier, then the
//! foreground tasks), the result is in the Host, in the snapshot the shell draws from, and in the order the actions were made.

use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use moe_host::queue::QueueAction;
use moe_host::session::PendingMessage;

use super::{add_session, moe, settle};
use crate::app::Moe;

/// A 60 Hz frame. The limit is the same in debug: a click posts a message and returns.
const FRAME: Duration = Duration::from_millis(16);

/// Holds the actor until the returned sender is used (or dropped).
fn busy_actor(m: &Entity<Moe>, vcx: &mut VisualTestContext) -> std::sync::mpsc::Sender<()> {
    let (release, held) = std::sync::mpsc::channel::<()>();
    m.update(vcx, |m, _| {
        m.hpost("test: busy actor", move |_| {
            held.recv().ok();
        });
    });
    release
}

fn queued(m: &Entity<Moe>, vcx: &mut VisualTestContext, id: u64) -> Vec<String> {
    m.update(vcx, |m, _| m.with_host(|h| h.sessions.iter().find(|s| s.id == id).map_or_default(|s| s.queued.iter().map(|q| q.text.clone()).collect())))
}

fn sleep_the_agent(m: &Entity<Moe>, vcx: &mut VisualTestContext) {
    m.update(vcx, |m, _| m.with_host(|h| h.sleeps.put(&moe_core::sleep::key("claude", None), i64::MAX / 2)));
}

/// Every action of the card, with the actor held: each returns inside a frame. After the release the effects are all there.
#[gpui::test]
fn a_click_stays_under_a_frame_with_the_actor_busy_and_the_result_arrives(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "aa-k", "chat", "/tmp/aa");
    sleep_the_agent(&m, vcx);
    // Queue entries the actions below work on (made before the actor is held).
    let mids: Vec<u64> = m.update(vcx, |m, _| {
        m.with_host(move |h| {
            let s = h.sessions.iter_mut().find(|s| s.id == id).unwrap();
            ["a", "b", "c"]
                .into_iter()
                .map(|t| {
                    let msg = PendingMessage::new(t.into(), vec![], None);
                    let mid = msg.id;
                    s.queued.push(msg);
                    mid
                })
                .collect()
        })
    });
    let project = std::env::temp_dir().join("moe-async-507");
    std::fs::create_dir_all(&project).unwrap();
    let before = m.update(vcx, |m, _| m.snap.clone());

    let release = busy_actor(&m, vcx);
    let mut took: Vec<(&str, Duration)> = vec![];
    let mut time = |what: &'static str, f: &mut dyn FnMut()| {
        let t0 = Instant::now();
        f();
        took.push((what, t0.elapsed()));
    };
    time("send_user", &mut || m.update(vcx, |m, cx| m.send_user(id, "sent".into(), vec![], cx)));
    time("send_system", &mut || m.update(vcx, |m, cx| m.send_system(id, "[moe] note".into(), "note", cx)));
    time("queue_action SendNow", &mut || m.update_in(vcx, |m, w, cx| m.queue_action(id, mids[2], QueueAction::SendNow, w, cx)));
    time("queue_action Remove", &mut || m.update_in(vcx, |m, w, cx| m.queue_action(id, mids[1], QueueAction::Remove, w, cx)));
    time("steer", &mut || m.update(vcx, |m, cx| m.steer(id, mids[0], true, cx)));
    time("cancel_turn", &mut || m.update(vcx, |m, cx| m.cancel_turn(id, cx)));
    time("send_queued", &mut || m.update(vcx, |m, cx| m.send_queued(id, cx)));
    time("set_choice", &mut || m.update(vcx, |m, cx| m.set_choice(Some("model-x".into()), None, cx)));
    time("set_agent", &mut || m.update(vcx, |m, cx| m.set_agent(moe_acp::AgentKind::Claude, cx)));
    time("set_perm_mode", &mut || m.update(vcx, |m, cx| m.set_perm_mode("default".into(), cx)));
    time("save_settings", &mut || m.update(vcx, |m, _| m.save_settings()));
    time("add_project", &mut || m.update(vcx, |m, cx| m.add_project(project.clone(), cx)));
    time("rename_project", &mut || m.update(vcx, |m, cx| m.rename_project(&project, "Async 507", cx)));
    time("set_plugin_enabled", &mut || m.update(vcx, |m, cx| m.set_plugin_enabled("nope", false, cx)));
    time("open_card_ref", &mut || m.update(vcx, |m, cx| m.open_card_ref(9_999_999, cx)));
    time("remove_project", &mut || m.update(vcx, |m, cx| m.remove_project(&project, cx)));
    for (what, t) in &took {
        assert!(*t < FRAME, "{what} held the UI thread for {t:?} with the actor busy (a frame is {FRAME:?})");
    }

    // Let the actor go: the barrier inside `settle` is the first thing it answers after every action above, in the order they were made.
    release.send(()).unwrap();
    settle(&m, vcx);
    // `c` was sent now (to the front), `b` removed, the note and the message queued behind; the agent sleeps, so nothing left the queue.
    assert_eq!(queued(&m, vcx, id), ["c", "a", "sent", "[moe] note"], "the actions ran in the order they were made");
    m.update(vcx, |m, cx| {
        // The result is on screen through the snapshot the actor published.
        m.refresh_snapshot(cx);
        assert!(!std::sync::Arc::ptr_eq(&before, &m.snap), "the actor published a new snapshot");
        assert_eq!(m.snap.session(id).map(|s| s.queued.len()), Some(4));
        assert_eq!(m.new_model.as_deref(), Some("model-x"), "the answer of set_choice reached the shell");
        assert!(!m.mirror.projects.contains(&project), "added, renamed and removed again, in that order");
    });
}

/// The order of what the user does is the order the Host sees it, however many actions are made before it answers (the mailbox is FIFO and
/// an action's own steps are chained, never concurrent).
#[gpui::test]
fn actions_keep_the_order_they_were_made_in(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "ao-k", "chat", "/tmp/ao");
    sleep_the_agent(&m, vcx);
    let release = busy_actor(&m, vcx);
    m.update(vcx, |m, cx| {
        for i in 0..20 {
            m.send_user(id, format!("m{i}"), vec![], cx);
        }
    });
    release.send(()).unwrap();
    settle(&m, vcx);
    let want: Vec<String> = (0..20).map(|i| format!("m{i}")).collect();
    assert_eq!(queued(&m, vcx, id), want);
    let snap = crate::app::characterization::pending_on_disk(&m, vcx);
    assert_eq!(snap.queued["ao-k"].iter().map(|q| q.text.clone()).collect::<Vec<_>>(), want, "and the saved queue is the same");
}

/// Steer priority is today's (card #507 hard gate): "send now" puts the message ahead of the queue, and on a running session that
/// cannot steer it asks the agent to cancel; the others keep their order behind it.
#[gpui::test]
fn send_now_goes_first_and_the_rest_keep_their_order(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "as-k", "chat", "/tmp/as");
    sleep_the_agent(&m, vcx);
    let mids: Vec<u64> = m.update(vcx, |m, _| {
        m.with_host(move |h| {
            let s = h.sessions.iter_mut().find(|s| s.id == id).unwrap();
            s.running = true;
            s.agent = moe_acp::AgentKind::Agy;
            ["one", "two", "three"]
                .into_iter()
                .map(|t| {
                    let msg = PendingMessage::new(t.into(), vec![], None);
                    let mid = msg.id;
                    s.queued.push(msg);
                    mid
                })
                .collect()
        })
    });
    m.update_in(vcx, |m, w, cx| m.queue_action(id, mids[2], QueueAction::SendNow, w, cx));
    settle(&m, vcx);
    assert_eq!(queued(&m, vcx, id), ["three", "one", "two"], "now goes ahead; the others keep their order");
    m.update_in(vcx, |m, w, cx| m.queue_action(id, mids[0], QueueAction::Remove, w, cx));
    settle(&m, vcx);
    assert_eq!(queued(&m, vcx, id), ["three", "two"]);
}

/// Card #510: dragging a card to another lane and switching session do not wait for the actor (a frame, actor held); once it answers, the
/// board shows the new lane and the Host's current session is the one picked, in the order the picks were made.
#[gpui::test]
fn a_card_drag_and_a_session_switch_do_not_wait_for_the_actor(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/510-drag";
    let card = super::new_card(project, "drag me");
    super::adopt_card(&m, vcx, card);
    let first = add_session(&m, vcx, "nav-a", "chat", "/tmp/nav-a");
    let second = add_session(&m, vcx, "nav-b", "chat", "/tmp/nav-b");
    let release = busy_actor(&m, vcx);
    let t0 = Instant::now();
    m.update(vcx, |m, cx| m.move_card_via_client(card, "building", cx)).unwrap();
    let drag = t0.elapsed();
    let t0 = Instant::now();
    m.update(vcx, |m, cx| {
        m.select(first, cx);
        m.select(second, cx);
    });
    let switch = t0.elapsed();
    assert!(drag < FRAME, "the drag held the UI thread for {drag:?} with the actor busy");
    assert!(switch < FRAME, "switching session held the UI thread for {switch:?} with the actor busy");
    assert_eq!(m.update(vcx, |m, _| m.current().map(moe_proto::SessionRead::id)), Some(second), "the shell shows the pick while the Host is busy");
    release.send(()).unwrap();
    settle(&m, vcx);
    assert_eq!(m.update(vcx, |m, _| m.snap.current), Some(second), "the Host runs the picks in order and ends on the last");
    let cards = super::board_cards(&m, vcx, project);
    assert_eq!(cards.iter().find(|c| c.id == card).unwrap().lane, moe_proto::Lane::Building, "the board shows the new lane");
}
