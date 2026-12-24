//! Board moves and lease epochs (card #343, area 4): a UI move against a fenced worker move, a stale epoch
//! refused, WIP counting, and the cards cache's fallback to the database.

use std::time::Duration;

use gpui::TestAppContext;
use moe_db::{Db, DbError, NewCard};
use serde_json::json;

use super::{adopt_card, db_card, moe, new_card};

const TTL: Duration = Duration::from_secs(600);

fn card(db: &Db, project: &str, title: &str) -> i64 {
    db.add_card(&NewCard { project: project.into(), title: title.into(), ..Default::default() }).unwrap()
}

/// The lease is the fencing token: each lease bumps the epoch and moves an inbox card to building; a move carrying
/// an older epoch is refused with `Fenced` and changes nothing; a move without an epoch (the UI) always goes.
#[test]
fn a_stale_epoch_is_fenced_and_a_ui_move_is_not() {
    let db = Db::memory().unwrap();
    let id = card(&db, "/p", "c");
    assert_eq!((db.card(id).unwrap().lane.as_str(), db.card(id).unwrap().lease_epoch), ("inbox", 0));
    let e1 = db.lease(id, "w1", Some("moe/card-1"), None, TTL).unwrap();
    let c = db.card(id).unwrap();
    assert_eq!((e1, c.lane.as_str(), c.session_key.as_deref(), c.attempts), (1, "building", Some("w1"), 1));
    // The right epoch moves it.
    assert_eq!(db.move_card(id, "needs_you", Some(e1), Some("question")).unwrap().lane, "needs_you");
    // A re-lease (a new worker) makes epoch 1 stale.
    let e2 = db.lease(id, "w2", None, None, TTL).unwrap();
    assert_eq!(e2, 2);
    match db.move_card(id, "validating", Some(e1), None) {
        Err(DbError::Fenced { card, given: 1, current: 2 }) => assert_eq!(card, id),
        other => panic!("expected Fenced, got {other:?}"),
    }
    assert_eq!(db.card(id).unwrap().lane, "needs_you", "a refused move changes nothing");
    // The UI passes no epoch: never fenced.
    assert_eq!(db.move_card(id, "validating", None, None).unwrap().lane, "validating");
    // An unknown lane is refused for everyone.
    assert!(db.move_card(id, "sideways", None, None).is_err());
}

/// Sending a card back to the inbox ends the lease (holder cleared, epoch bumped: the old worker is fenced);
/// `done` bumps the epoch too; any other move keeps the lease. Heartbeats only renew a current epoch.
#[test]
fn leaving_for_inbox_or_done_ends_the_lease() {
    let db = Db::memory().unwrap();
    let id = card(&db, "/p", "c");
    let e = db.lease(id, "w", None, None, TTL).unwrap();
    assert!(db.heartbeat(id, e, TTL).unwrap());
    assert!(!db.heartbeat(id, e + 1, TTL).unwrap(), "a stale or future epoch renews nothing");
    let c = db.move_card(id, "validating", Some(e), None).unwrap();
    assert_eq!((c.session_key.as_deref(), c.lease_epoch), (Some("w"), e), "validating keeps the lease");
    let c = db.move_card(id, "inbox", None, Some("back")).unwrap();
    assert_eq!((c.session_key, c.lease_until, c.lease_epoch), (None, None, e + 1));
    assert!(matches!(db.move_card(id, "building", Some(e), None), Err(DbError::Fenced { .. })), "the old worker lost the card");

    let id2 = card(&db, "/p", "d");
    let e = db.lease(id2, "w", None, None, TTL).unwrap();
    let c = db.move_card(id2, "done", None, None).unwrap();
    assert_eq!((c.lease_epoch, c.lease_until), (e + 1, None));
    assert!(matches!(db.move_card(id2, "building", Some(e), None), Err(DbError::Fenced { .. })), "a late move after integrate is fenced");
}

/// An expired lease sends a building card back to the inbox, holder cleared and epoch bumped; `needs_you` never expires.
#[test]
fn expired_leases_return_to_the_inbox() {
    let db = Db::memory().unwrap();
    let (a, b) = (card(&db, "/p", "a"), card(&db, "/p", "b"));
    let ea = db.lease(a, "wa", None, None, Duration::from_secs(1)).unwrap();
    let eb = db.lease(b, "wb", None, None, Duration::from_secs(1)).unwrap();
    db.move_card(b, "needs_you", Some(eb), None).unwrap();
    let later = moe_db::now() + 10;
    assert_eq!(db.expire_leases(later).unwrap(), [a]);
    let c = db.card(a).unwrap();
    assert_eq!((c.lane.as_str(), c.session_key, c.lease_epoch), ("inbox", None, ea + 1));
    assert_eq!(db.card(b).unwrap().lane, "needs_you");
}

/// WIP is the project's cards that hold a lease in building or `needs_you`; validating, ready, done and unleased cards are not.
#[test]
fn wip_counts_leased_building_and_needs_you_only() {
    let db = Db::memory().unwrap();
    let ids: Vec<i64> = (0..5).map(|i| card(&db, "/wip", &format!("c{i}"))).collect();
    card(&db, "/other", "elsewhere");
    assert_eq!(db.wip("/wip").unwrap(), 0, "inbox cards hold no slot");
    let epochs: Vec<i64> = ids.iter().map(|id| db.lease(*id, &format!("w{id}"), None, None, TTL).unwrap()).collect();
    assert_eq!(db.wip("/wip").unwrap(), 5);
    db.move_card(ids[0], "needs_you", Some(epochs[0]), None).unwrap();
    assert_eq!(db.wip("/wip").unwrap(), 5, "needs_you still holds its worker's slot");
    db.move_card(ids[1], "validating", Some(epochs[1]), None).unwrap();
    db.move_card(ids[2], "ready", None, None).unwrap();
    db.move_card(ids[3], "done", None, None).unwrap();
    assert_eq!(db.wip("/wip").unwrap(), 2, "validating, ready and done leave the count");
    db.release(ids[4]).unwrap();
    assert_eq!(db.wip("/wip").unwrap(), 1, "a released lease frees the slot, the card keeps its lane");
    assert!(db.card(ids[0]).unwrap().in_wip() && !db.card(ids[1]).unwrap().in_wip() && !db.card(ids[4]).unwrap().in_wip());
    assert_eq!(db.wip("/other").unwrap(), 0);
}

/// A UI move (`Moe::move_card`) changes the cache at once and queues the write with no epoch; moving to the inbox
/// ends the lease, so the worker's old epoch is then refused by the worker-facing `board_move`.
#[gpui::test]
fn ui_move_against_a_fenced_worker_move(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/343-fence";
    let id = new_card(project, "fenced");
    let epoch = moe_host::store::with("test: lease", |db| db.lease(id, "fence-w", None, None, TTL)).unwrap();
    adopt_card(&m, vcx, id);
    let w = super::add_session(&m, vcx, "fence-w", "worker", project);
    m.update(vcx, |m, _| m.session_mut(w).unwrap().card_id = Some(id));

    // Worker, right epoch: allowed, and answers with the new lane.
    let args = json!({"card": id, "lane": "needs_you", "epoch": epoch});
    let r = super::mcp_call(&m, vcx, "board_move", args, "fence-w").unwrap();
    assert_eq!(r, format!("card {id_code} is now in needs_you", id_code = moe_host::store::code_of(id)));
    assert_eq!(db_card(id).lane, "needs_you");

    // UI move to the inbox: cache first, database after the writer drains.
    let task = m.update(vcx, |m, cx| m.move_card_task(id, "inbox", Some("take it back"), cx));
    let moved = super::finish(&m, vcx, task).unwrap();
    assert_eq!((moved.lane.as_str(), moved.session_key.clone(), moved.lease_epoch), ("inbox", None, epoch + 1));
    assert_eq!(m.update(vcx, |m, _| m.with_host(move |h| h.cached_card(id)).unwrap().lane), "inbox");
    let c = db_card(id);
    assert_eq!((c.lane.as_str(), c.session_key, c.lease_epoch, c.note.as_deref()), ("inbox", None, epoch + 1, Some("take it back")));

    // The old worker is fenced off.
    let args = json!({"card": id, "lane": "building", "epoch": epoch});
    let e = super::mcp_call(&m, vcx, "board_move", args, "fence-w").unwrap_err();
    assert_eq!(e, "move refused (stale lease epoch or bad lane)");
    assert_eq!(db_card(id).lane, "inbox");
}

/// `cached_card`: a card the cache holds, a card only the database holds (the cache missed), and an unknown id.
/// (#314 made the fallback call itself and recursed forever on a miss; fixed on develop in 12a6bcd.)
#[gpui::test]
fn cached_card_falls_back_to_the_database_on_a_miss(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let cached = new_card("/nonexistent/343-cc", "cached");
    let only_db = new_card("/nonexistent/343-cc", "only in the database");
    adopt_card(&m, vcx, cached);
    assert_eq!(m.update(vcx, |m, _| m.with_host(move |h| h.cached_card(cached))).map(|c| c.title), Some("cached".to_string()));
    assert_eq!(m.update(vcx, |m, _| m.with_host(move |h| h.cached_card(only_db))).map(|c| c.title), Some("only in the database".to_string()));
    assert!(m.update(vcx, |m, _| m.with_host(move |h| h.cached_card(9_999_999))).is_none(), "unknown id: None, no recursion");
}

/// Card #540: `spawn_coordinator` answers by a future. The call returns before the board is read (nothing exists yet, the UI did not wait),
/// and the id arrives once moe-io and the Host have answered.
#[gpui::test]
fn spawn_coordinator_returns_its_id_asynchronously(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let project = std::path::PathBuf::from("/nonexistent/540-coord");
    let task = m.update(vcx, |m, cx| m.spawn_coordinator(project.clone(), None, cx));
    assert!(m.update(vcx, |m, _| m.coordinator(&project)).is_none(), "no session yet: the call did not wait for the board");
    // The board read is a job on moe-io; this one queues behind it, so it has run when this returns.
    moe_host::store::with("test: drain", |_| Ok(()));
    let id = super::finish(&m, vcx, task).expect("the host answered");
    // The coordinator's role is a posted edit (#554): the Host has served it and the shell took the snapshot once settled.
    super::settle(&m, vcx);
    assert_eq!(m.update(vcx, |m, _| m.coordinator(&project)), Some(id));
}

/// Card #1124: the rule moved to the Host; from the window a promotion still replaces the project's orchestrator without asking, and
/// switching it off still archives it.
#[gpui::test]
fn promoting_a_chat_replaces_the_orchestrator_and_stopping_archives_it(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/1124-promote";
    let old = super::add_session(&m, vcx, "1124-old", "coordinator", project);
    let chat = super::add_session(&m, vcx, "1124-chat", "chat", project);
    let archived = |m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, id: u64| m.update(vcx, |m, _| m.sessions().get(id).is_some_and(moe_proto::SessionRead::archived));
    m.update(vcx, |m, cx| m.promote_to_orchestrator(chat, cx));
    super::settle(&m, vcx);
    assert_eq!(m.update(vcx, |m, _| m.coordinator(std::path::Path::new(project))), Some(chat));
    assert!(archived(&m, vcx, old) && !archived(&m, vcx, chat));
    m.update(vcx, |m, cx| m.stop_orchestrator(std::path::Path::new(project), cx));
    super::settle(&m, vcx);
    assert!(archived(&m, vcx, chat));
}

/// Card #1124: the Host lists the toasts on screen for its clients, and a client's dismissal takes the toast off the window.
#[gpui::test]
fn the_host_knows_the_toasts_and_a_clients_dismissal_removes_one(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, _| {
        m.notify("1124", moe_core::notice::Notification { title: "hello".into(), body: None, color: moe_core::notice::Color::Accent, progress: moe_core::notice::Progress::None, sticky: true, buttons: vec![] });
        m.pump_toasts(std::time::Instant::now(), true);
    });
    super::settle(&m, vcx);
    let open = |m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext| m.update(vcx, |m, _| m.with_host(|h| h.notices.iter().any(|n| n.id == "1124" && n.open)));
    assert!(open(&m, vcx));
    m.update(vcx, |m, cx| m.run_ui_effect(moe_host::agent_event::UiEffect::DismissNotice { owner: crate::toast::APP.into(), id: "1124".into() }, cx));
    m.update(vcx, |m, _| {
        assert!(m.toasts.shown().is_empty());
        m.pump_toasts(std::time::Instant::now(), true);
    });
    super::settle(&m, vcx);
    assert!(!open(&m, vcx));
}

/// Card #540: `/clear` on a coordinator reads the board on moe-io and builds the prompt on the Host. The UI call waits for neither: the
/// conversation is cleared, with the fresh briefing, when the answer lands.
#[gpui::test]
fn clearing_a_coordinator_builds_its_briefing_off_the_ui_thread(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/540-clear";
    new_card(project, "the card the briefing names");
    let boss = super::add_session(&m, vcx, "clear-boss", "coordinator", project);
    let waits = moe_host::actor::blocking_calls();
    m.update(vcx, |m, cx| m.clear_session(boss, cx));
    assert_eq!(moe_host::actor::blocking_calls(), waits, "the call did not wait for the mailbox");
    // The board read is a job on moe-io and its wake-up reaches the executor from that thread: settle until the chain (read, Host, edit) is through.
    let mut preamble = None;
    for _ in 0..50 {
        moe_host::store::with("test: drain", |_| Ok(()));
        super::settle(&m, vcx);
        preamble = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == boss).and_then(|s| s.preamble.clone())));
        if preamble.is_some() {
            break;
        }
    }
    assert!(preamble.is_some_and(|p| p.contains("the card the briefing names")), "the briefing carries the board as it is now");
}
