//! Card #571 (ADR 0070): watchers with a fake `gh` script, an injected clock and a temp database. Each trigger fires once, a closed PR ends
//! the watcher, and the watcher survives a restart (the same file opened again). No sleeps: the clock is an argument, the Host a plain value.
// The fake agent (or gh) is a /bin/sh script: unix only.
#![cfg(unix)]

use std::path::Path;

use moe_acp::AgentKind;
use moe_core::Level;
use moe_db::Db;
use moe_host::check_watches::{self, WatchStart};
use moe_host::checks::probe_with;
use moe_host::host::Host;
use moe_host::session::Session;
use moe_host::watchers::{Owner, State, Target, Trigger};
use serde_json::json;

/// The tests share the process-wide store, so they run one at a time.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct FakeGh {
    dir: moe_tmp::TempPath,
}

impl FakeGh {
    fn new(name: &str) -> Self {
        let dir = moe_tmp::TempPath::dir(name);
        let gh = dir.path().join("gh");
        std::fs::write(&gh, "#!/bin/sh\ncat \"$(dirname \"$0\")/pr.json\"\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Self { dir }
    }

    fn gh(&self) -> std::path::PathBuf {
        self.dir.path().join("gh")
    }

    /// What the next `gh pr view` prints.
    fn set(&self, state: &str, checks: serde_json::Value, reviews: usize, comments: usize) {
        let list = |n: usize| (0..n).map(|i| json!({"id": i})).collect::<Vec<_>>();
        let body = json!({"state": state, "headRefOid": "1234567890123456789012345678901234567890", "url": "https://github.com/o/r/pull/7",
            "statusCheckRollup": checks, "reviews": list(reviews), "comments": list(comments)});
        std::fs::write(self.dir.path().join("pr.json"), body.to_string()).unwrap();
    }
}

fn host_with_session(key: &str) -> Host {
    let mut h = Host::new();
    let mut s = Session::new(1, AgentKind::Claude, ".".into(), Level::Off);
    s.key = key.into();
    h.sessions.push(s);
    h
}

/// One poll round at `now`: the fake gh answers each due watcher, the Host decides. Returns the delivered messages.
fn round(host: &mut Host, gh: &Path, now: i64) -> Vec<String> {
    let results = host.watchers_due(now).into_iter().map(|(id, target)| (id, probe_with(gh, &target))).collect();
    host.check_results(results, now).unwrap().notes.into_iter().map(|n| n.message).collect()
}

fn passing() -> serde_json::Value {
    json!([{"status": "COMPLETED", "conclusion": "SUCCESS"}])
}

fn failing() -> serde_json::Value {
    json!([{"name": "build", "status": "COMPLETED", "conclusion": "FAILURE"}])
}

#[test]
fn each_trigger_fires_once_and_a_closed_pr_ends_the_watcher() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let gh = FakeGh::new("moe-watchers-571-a");
    let mut host = host_with_session("k-571");
    let started = host.watch_pr(1, &json!({"repo": "o/r", "pr": 7, "once": false, "triggers": ["checks_finished", "checks_failed", "review", "closed"]})).unwrap();
    assert!(started.contains("watches o/r#7"), "{started}");

    gh.set("OPEN", json!([{"status": "IN_PROGRESS"}]), 0, 0);
    assert_eq!(round(&mut host, &gh.gh(), 0).len(), 0, "pending: nothing");
    assert_eq!(host.watchers_due(10).len(), 0, "the 30 s wait is not over: no poll");

    gh.set("OPEN", failing(), 0, 0);
    let fired = round(&mut host, &gh.gh(), 30);
    assert_eq!(fired.len(), 1);
    assert!(fired[0].contains("Checks failed"), "{fired:?}");
    assert_eq!(round(&mut host, &gh.gh(), 60).len(), 0, "the same failure is not repeated");

    gh.set("OPEN", failing(), 1, 1);
    assert_eq!(round(&mut host, &gh.gh(), 90).len(), 1, "a new review/comment");
    assert_eq!(round(&mut host, &gh.gh(), 120).len(), 0);

    gh.set("OPEN", passing(), 1, 1);
    let fired = round(&mut host, &gh.gh(), 150);
    assert!(fired.len() == 1 && fired[0].contains("checks passed"), "{fired:?}");
    assert_eq!(round(&mut host, &gh.gh(), 180).len(), 0);
    assert_eq!(host.watchers[0].state, State::Fired);

    gh.set("MERGED", json!([]), 1, 1);
    let fired = round(&mut host, &gh.gh(), 210);
    assert!(fired.len() == 1 && fired[0].contains("MERGED"), "{fired:?}");
    assert_eq!(host.watchers[0].state, State::Ended);
    assert_eq!(host.watchers_due(100_000).len(), 0, "a closed PR is never polled again");
}

#[test]
fn a_busy_session_keeps_the_note_until_it_is_free_and_gh_errors_back_off() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let gh = FakeGh::new("moe-watchers-571-b");
    let mut host = host_with_session("k-571b");
    host.watch_pr(1, &json!({"repo": "o/r", "pr": 7})).unwrap();
    // No pr.json yet: the fake gh fails.
    assert_eq!(round(&mut host, &gh.gh(), 0).len(), 0);
    assert!(host.watchers_due(59).is_empty() && !host.watchers_due(60).is_empty(), "the first retry waits twice the base");
    gh.set("OPEN", passing(), 0, 0);
    host.sessions[0].queued.push(moe_host::session::PendingMessage::new("x".into(), vec![], None));
    assert_eq!(round(&mut host, &gh.gh(), 60).len(), 0, "the session is busy: held, not lost");
    assert_eq!(host.watchers[0].outbox.len(), 1);
    host.sessions[0].queued.clear();
    assert_eq!(round(&mut host, &gh.gh(), 90).len(), 1, "delivered once it is free");
    assert_eq!(host.watchers[0].outbox.len(), 0);
}

#[test]
fn limits_pause_resume_and_remove() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut host = host_with_session("k-571c");
    for n in 1..=8 {
        host.watch_pr(1, &json!({"repo": "o/r", "pr": n})).unwrap();
    }
    assert!(host.watch_pr(1, &json!({"repo": "o/r", "pr": 9})).unwrap_err().contains("at most 8"));
    assert!(host.watch_pr(1, &json!({"repo": "o/r", "pr": 3})).unwrap().contains("already watches"));
    let id = host.watchers[0].id.clone();
    host.watcher_set_paused(&id, true).unwrap();
    assert_eq!(host.watchers_due(0).len(), 7, "a paused watcher is not polled");
    host.watcher_set_paused(&id, false).unwrap();
    assert_eq!(host.watchers_due(0).len(), 8);
    host.watcher_remove(&id).unwrap();
    assert_eq!(host.watchers.len(), 7);
    assert!(host.watcher_remove(&id).is_err());
    assert_eq!(host.watch_pr(1, &json!({"action": "nope"})).unwrap_err(), "action must be start, list, stop, pause, resume or renew (got nope)");
}

#[test]
fn the_board_owns_a_watcher_and_it_survives_a_restart() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = moe_tmp::TempPath::dir("moe-watchers-571-db");
    let path = dir.path().join("moe.db");
    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());

    let mut host = Host::new();
    let started = host.watcher_add_for_board("/tmp/proj-571", "https://github.com/o/r/pull/7", &[Trigger::ReviewActivity, Trigger::Closed]).unwrap();
    let WatchStart::Registered(id) = started else { panic!("registered expected") };
    assert!(matches!(host.watcher_add_for_board("/tmp/proj-571", "o/r#7", &[]).unwrap(), WatchStart::Existing(_)));
    assert_eq!(host.watchers_view("/tmp/proj-571").len(), 1);
    host.watcher_set_paused(&id, true).unwrap();
    moe_host::store::flush();

    // The restart: the same file, a new connection, what a starting app loads.
    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());
    let loaded = check_watches::load();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].id, id);
    assert_eq!(loaded[0].state, State::Paused);
    assert_eq!(loaded[0].owner, Owner::Board { project: "/tmp/proj-571".into() });
    assert_eq!(loaded[0].target, Target::github_pr("o/r", 7).unwrap());
    assert_eq!(loaded[0].triggers, vec![Trigger::ReviewActivity, Trigger::Closed]);
}

#[test]
fn the_old_check_monitors_are_imported_once() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = moe_tmp::TempPath::dir("moe-watchers-571-import");
    let path = dir.path().join("moe.db");
    let db = Db::open(&path).unwrap();
    let old = json!([{"id": "w1", "session": "k", "repo": "o/r", "pr": 3, "on_finish": "go", "started": 5, "errors": 0, "result": null},
                     {"id": "w2", "session": "k", "repo": "o/r", "pr": 4, "on_finish": "", "started": 5, "errors": 0, "result": "PR is CLOSED."}]);
    db.set_setting("github_check_watches", &old.to_string()).unwrap();
    moe_host::store::replace_db_for_test(db);
    let rows = check_watches::load();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].state, rows[0].once), (State::Watching, true));
    assert_eq!((rows[1].state, rows[1].outbox.len()), (State::Ended, 1), "a finished one keeps its result to deliver");
    moe_host::store::flush();
    assert_eq!(check_watches::load().len(), 2, "the second load reads the table and does not import again");
}
