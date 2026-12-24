//! Card #506: a quit loses nothing. The store points at a temp file (never the user's moe.db), the Host runs as an actor with many sessions
//! and large transcripts, the quit is `lifecycle::quit_save`, and "the restart" opens the file again and loads every transcript. Two paths:
//! the actor runs the save, and the actor is held busy past the budget, so the caller saves the published snapshot itself (the bounded
//! fallback). This binary owns the store's connection: one test, both paths in order.
//!
//! No assert reads the clock (card MOE-1178): a quit ends in the writer's flush, so its duration is the disk's. What keeps it under the
//! half second of ADR 0055 is asserted instead: it writes only what changed, and it never waits for a held actor. The times are printed.

use std::time::Duration;

use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_db::Db;
use moe_host::actor::HostActor;
use moe_host::host::Host;
use moe_host::lifecycle::{QuitPath, quit_save_within};

/// A normal session list.
const NORMAL: (usize, usize) = (12, 120);
/// A stress list (about 10 MB of text): nothing may be lost.
const LARGE: (usize, usize) = (40, 600);

/// How long this test lets the actor be slow before it calls it stuck (the product keeps `QUEUE_BUDGET`).
const PATIENCE: Duration = Duration::from_secs(120);

fn text(s: usize, i: usize, round: u32) -> String {
    format!("s{s} item {i} round {round} {}", "x".repeat(400))
}

fn fill(host: &mut Host, ids: &[u64], items: usize, round: u32) {
    for (s, id) in ids.iter().enumerate() {
        let sess = host.sessions.iter_mut().find(|q| q.id == *id).unwrap();
        for i in 0..items {
            sess.t.items.push(if i % 2 == 0 {
                Item::User { text: text(s, i, round), images: vec![], files: vec![], at: 1_700_000_000, system: None }
            } else {
                Item::Agent { text: text(s, i, round), images: vec![] }
            });
        }
    }
}

/// Every session's transcript from a fresh connection to the file, as a starting app loads it.
fn reload(path: &std::path::Path) -> Vec<(String, usize, String)> {
    moe_host::store::replace_db_for_test(Db::open(path).unwrap());
    let mut n = 1_000_000;
    let rows = moe_host::store::load_rows(|| {
        n += 1;
        n
    });
    let keys: Vec<String> = rows.iter().map(|s| s.key.clone()).collect();
    let db = Db::open(path).unwrap();
    let loaded = moe_host::store::load_transcripts(&db, &keys).unwrap();
    let mut out: Vec<(String, usize, String)> = loaded
        .into_iter()
        .map(|l| {
            let t = l.t.unwrap_or_else(|_| panic!("the transcript of {} parses", l.key));
            let last = t.items.iter().next_back().map_or(String::new(), |i| match i {
                Item::User { text, .. } | Item::Agent { text, .. } => text.clone(),
                _ => String::new(),
            });
            (l.key, t.items.len(), last)
        })
        .collect();
    out.sort();
    out
}

#[test]
fn a_quit_on_the_actor_and_on_the_fallback_loses_nothing() {
    let dir = moe_tmp::TempPath::dir("moe-quit-506");
    let path = dir.path().join("moe.db");
    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());

    // A normal list, on the actor path.
    let (actor, ids, keys) = start(NORMAL);
    let h = actor.handle();
    let (stats, took, taken) = quit_save_within(&h, PATIENCE);
    assert_eq!(taken, QuitPath::Actor);
    assert_eq!((stats.sessions, stats.full_saves), (NORMAL.0, NORMAL.0));
    eprintln!("quit 506: normal {} sessions x {} items, actor path {} ms, {stats:?}", NORMAL.0, NORMAL.1, took.as_millis());
    // The first save of a process runs before the writer has turned the sliced saves on, so it remembers no slices and the next one
    // writes every transcript once more. From that one on, a quit costs what changed: nothing, then one session after one changed.
    quit_save_within(&h, PATIENCE);
    let (stats, _, _) = quit_save_within(&h, PATIENCE);
    assert_eq!((stats.row_writes, stats.full_saves), (0, 0), "unchanged sessions were written again");
    let one = ids[0];
    h.test_call("one more item", move |host| {
        let sess = host.sessions.iter_mut().find(|q| q.id == one).unwrap();
        sess.t.items.push(Item::Agent { text: "one more".into(), images: vec![] });
    })
    .expect("the actor answers");
    let (stats, _, _) = quit_save_within(&h, PATIENCE);
    assert_eq!((stats.row_writes, stats.full_saves), (0, 1), "only the changed session is written");
    check_with(&path, &keys, |s| if s == 0 { (NORMAL.1 + 1, "one more".into()) } else { (NORMAL.1, text(s, NORMAL.1 - 1, 1)) });
    drop(actor);

    // The large list: the actor path keeps all of it, and so does the fallback when the actor is held past the budget.
    let dir = moe_tmp::TempPath::dir("moe-quit-506-large");
    let path = dir.path().join("moe.db");
    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());
    let (actor, ids2, keys) = start(LARGE);
    let h = actor.handle();
    let (stats, took, taken) = quit_save_within(&h, PATIENCE);
    assert_eq!(taken, QuitPath::Actor);
    assert_eq!(stats.sessions, LARGE.0);
    eprintln!("quit 506: large {} sessions x {} items, actor path {} ms, {stats:?}", LARGE.0, LARGE.1, took.as_millis());
    check(&path, &keys, LARGE.1, 1);

    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());
    h.test_call("round 2", move |host| fill(host, &ids2, LARGE.1, 2)).expect("the actor answers");
    let (hold_tx, hold_rx) = std::sync::mpsc::channel::<()>();
    // Held until the quit returned. A quit that waited for the actor would outlast the hold and come back on the actor path.
    h.post_named("test: hold the actor", move |_| {
        hold_rx.recv_timeout(PATIENCE).ok();
    });
    let (stats, took, taken) = quit_save_within(&h, Duration::from_millis(150));
    assert_eq!(taken, QuitPath::Fallback, "the held actor never ran the save");
    assert_eq!(stats.sessions, LARGE.0);
    eprintln!("quit 506: large fallback path {} ms, {stats:?}", took.as_millis());
    hold_tx.send(()).ok();
    h.test_read("barrier", |_| ()).expect("the actor answers again");
    check(&path, &keys, LARGE.1 * 2, 2);
    drop(actor);
}

fn start((sessions, items): (usize, usize)) -> (HostActor, Vec<u64>, Vec<String>) {
    let mut host = Host::new();
    let ids: Vec<u64> = (0..sessions).map(|i| host.insert_session(AgentKind::Claude, format!("/tmp/quit-506-{i}").into(), None, None, Level::default(), "default")).collect();
    let keys: Vec<String> = ids.iter().map(|id| host.session(*id).unwrap().key.clone()).collect();
    fill(&mut host, &ids, items, 1);
    (HostActor::start_with_budget(host, PATIENCE), ids, keys)
}

/// After "the restart": every session is on disk with its whole transcript, ending on the last text written (`round`).
fn check(path: &std::path::Path, keys: &[String], items: usize, round: u32) {
    check_with(path, keys, |s| (items, text(s, items_last(items, round), round)));
}

/// [`check`] with each session's item count and last text given by its index.
fn check_with(path: &std::path::Path, keys: &[String], want: impl Fn(usize) -> (usize, String)) {
    let got = reload(path);
    assert_eq!(got.len(), keys.len(), "sessions on disk after the quit: {:?}", got.iter().map(|g| (g.0.clone(), g.1)).collect::<Vec<_>>());
    for (s, key) in keys.iter().enumerate() {
        let row = got.iter().find(|(k, _, _)| k == key).expect("every session is on disk");
        let (items, last) = want(s);
        assert_eq!(row.1, items, "session {s} lost items");
        assert_eq!(row.2, last, "session {s} lost its last item");
    }
}

/// The index of the last item written: round 2 appends after round 1's items.
fn items_last(items: usize, round: u32) -> usize {
    if round == 2 { items / 2 - 1 } else { items - 1 }
}
