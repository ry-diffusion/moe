//! Card #510: dragging a card and switching sessions never wait for the actor. The actor is held on purpose (a channel, no sleeps), so the
//! 16 ms claim is measured against a real wait. The board shows the new lane at once (a guess), the Host confirms it, or the guess is undone.

use std::path::Path;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use moe_proto::Lane;

use super::{adopt_card, add_session, db_card, moe, new_card, settle};
use crate::app::Moe;

const FRAME: Duration = Duration::from_millis(16);

fn busy_actor(m: &Entity<Moe>, vcx: &mut VisualTestContext) -> std::sync::mpsc::Sender<()> {
    let (release, held) = std::sync::mpsc::channel::<()>();
    m.update(vcx, |m, _| {
        m.hpost("test: busy actor", move |_| {
            held.recv().ok();
        });
    });
    release
}

/// The lane the board mirror shows for the card (what the board draws).
fn shown(m: &Entity<Moe>, vcx: &mut VisualTestContext, project: &str, id: i64) -> Option<Lane> {
    m.update(vcx, |m, cx| m.board_cards_via_client(Path::new(project), cx).iter().find(|c| c.id == id).map(|c| c.lane))
}

/// A card the board mirror already holds (the first pull asks the Host, the answer folds in on the next).
fn on_board(m: &Entity<Moe>, vcx: &mut VisualTestContext, project: &str, key: &str) -> i64 {
    let id = new_card(project, key);
    adopt_card(m, vcx, id);
    let _ = shown(m, vcx, project, id);
    settle(m, vcx);
    assert_eq!(shown(m, vcx, project, id), Some(Lane::Inbox), "the board holds the card");
    id
}

#[gpui::test]
fn a_drag_does_not_wait_for_the_actor_and_the_board_shows_the_new_lane(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/510-drag";
    let id = on_board(&m, vcx, project, "drag");
    let release = busy_actor(&m, vcx);
    let t0 = Instant::now();
    m.update(vcx, |m, cx| m.move_card_via_client(id, "building", cx)).unwrap();
    let took = t0.elapsed();
    assert!(took < FRAME, "the drop held the UI thread for {took:?} with the actor busy");
    assert_eq!(shown(&m, vcx, project, id), Some(Lane::Building), "the board shows the lane before the Host answered");
    release.send(()).unwrap();
    settle(&m, vcx);
    assert_eq!(shown(&m, vcx, project, id), Some(Lane::Building), "and the Host's answer agrees");
    assert_eq!(db_card(id).lane, "building", "the move was written");
}

#[gpui::test]
fn a_refused_drag_puts_the_board_back(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/510-refused";
    let real = on_board(&m, vcx, project, "refused");
    // A card the board shows but neither the Host nor the database has (it was removed behind the mirror): the Host refuses the move.
    let id = 9_000_510;
    let mut view = super::board_cards(&m, vcx, project).iter().find(|c| c.id == real).cloned().unwrap();
    view.id = id;
    m.update(vcx, |m, _| m.hub.card_changed(view));
    settle(&m, vcx);
    let _ = shown(&m, vcx, project, id);
    assert_eq!(shown(&m, vcx, project, id), Some(Lane::Inbox), "the mirror holds the ghost");
    let release = busy_actor(&m, vcx);
    m.update(vcx, |m, cx| m.move_card_via_client(id, "building", cx)).unwrap();
    assert_eq!(shown(&m, vcx, project, id), Some(Lane::Building), "guessed while the actor is busy");
    release.send(()).unwrap();
    settle(&m, vcx);
    assert_eq!(shown(&m, vcx, project, id), Some(Lane::Inbox), "refused: the board is back where it was");
    assert_eq!(db_card(real).lane, "inbox", "nothing was written");
    assert!(m.update(vcx, |m, cx| m.move_card_via_client(id, "sideways", cx)).is_err(), "a bad lane is refused on the spot");
}

#[gpui::test]
fn switching_session_does_not_wait_for_the_actor(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let a = add_session(&m, vcx, "nav-a", "chat", "/tmp/510a");
    let b = add_session(&m, vcx, "nav-b", "chat", "/tmp/510b");
    let release = busy_actor(&m, vcx);
    let t0 = Instant::now();
    m.update(vcx, |m, _| m.door_set_current(Some(a)));
    m.update(vcx, |m, _| m.door_set_current(Some(b)));
    let took = t0.elapsed();
    assert!(took < FRAME, "two clicks held the UI thread for {took:?} with the actor busy");
    assert_eq!(m.update(vcx, |m, _| m.door_current_id()), Some(b), "the shell shows the last pick at once");
    release.send(()).unwrap();
    settle(&m, vcx);
    m.update(vcx, Moe::refresh_snapshot);
    assert_eq!(m.update(vcx, |m, _| m.snap.current), Some(b), "the Host ran the picks in order and the snapshot carries the last");
    assert_eq!(m.update(vcx, |m, _| m.door_current_id()), Some(b));
}

#[gpui::test]
fn a_worker_that_resumes_takes_its_card_back_to_building_on_the_actor(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/510-resume";
    let id = new_card(project, "resume");
    let epoch = moe_host::store::with("test: lease", |db| db.lease(id, "res-w", None, None, Duration::from_secs(600))).unwrap();
    moe_host::store::with("test: needs_you", |db| db.move_card(id, "needs_you", Some(epoch), Some("q"))).unwrap();
    adopt_card(&m, vcx, id);
    let w = add_session(&m, vcx, "res-w", "worker", project);
    m.update(vcx, |m, _| m.session_mut(w).unwrap().card_id = Some(id));
    let release = busy_actor(&m, vcx);
    let t0 = Instant::now();
    m.update(vcx, |m, _| m.hpost("test: resumed", move |h| h.worker_resumed_moves(w)));
    assert!(t0.elapsed() < FRAME, "the resume held the UI thread with the actor busy");
    release.send(()).unwrap();
    settle(&m, vcx);
    assert_eq!(db_card(id).lane, "building");
}
