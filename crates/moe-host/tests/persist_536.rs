//! Card #536: an archive and a delete the Host made are in the database file after a restart. The store is pointed at a temp file (never the
//! user's moe.db; the data dir is a temp dir under `test-support`), the Host runs as an actor, and "the restart" opens the same file again with
//! a new connection and loads the rows as a starting app does. This test binary has no other test: it owns the store's connection.
//! The Host is awaited with its mailbox (`barrier`), never with a sleep.

use moe_acp::AgentKind;
use moe_core::Level;
use moe_db::Db;
use moe_host::actor::HostActor;
use moe_host::host::Host;

#[test]
fn archive_and_delete_survive_a_restart_on_a_temp_file() {
    let dir = moe_tmp::TempPath::dir("moe-persist-536");
    let path = dir.path().join("moe.db");
    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());

    let mut host = Host::new();
    let ids: Vec<u64> = (0..3)
        .map(|i| {
            host.insert_session(
                AgentKind::Claude,
                format!("/tmp/persist-536-{i}").into(),
                None,
                None,
                Level::default(),
                "default",
            )
        })
        .collect();
    for id in &ids {
        host.save(*id);
    }
    let keys: Vec<String> = ids
        .iter()
        .map(|id| host.session(*id).unwrap().key.clone())
        .collect();
    let actor = HostActor::start(host);
    let h = actor.handle();
    let (archive, delete, keep) = (ids[0], ids[1], ids[2]);
    assert_eq!(
        h.test_call("archive", move |host| host.archive_sessions(&[archive])),
        Some(true)
    );
    let deleted = h
        .test_call("delete", move |host| host.delete_sessions(vec![delete]))
        .expect("the actor answers");
    assert_eq!(deleted.ids.len(), 1);
    h.test_read("barrier", |_| ()).expect("the actor answers");

    // The restart: the same file, a new connection, the rows a starting app loads.
    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());
    let mut n = 1_000_000;
    let rows = moe_host::store::load_rows(|| {
        n += 1;
        n
    });
    let find = |key: &str| rows.iter().find(|s| s.key == key);
    assert!(
        find(&keys[0]).is_some_and(|s| s.archived),
        "the archive is on disk"
    );
    assert!(find(&keys[1]).is_none(), "the delete is on disk");
    assert!(
        find(&keys[2]).is_some_and(|s| !s.archived),
        "the one left alone is as it was"
    );
    assert_eq!(keep, ids[2]);
}
