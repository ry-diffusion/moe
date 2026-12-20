//! Card #671: a stop signal (SIGTERM, SIGHUP, SIGINT) quits the app like Cmd+Q: the sessions are saved, the signal is read by a thread
//! (the default action, dying unsaved, is gone) and `exit(128 + signal)` is called. The test signals only its own process (`raise`).
//! One test: the signal handlers are process-wide. The store points at a temp file, never the user's moe.db.
#![cfg(unix)]

use std::sync::mpsc;
use std::time::Duration;

use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_db::Db;
use moe_host::actor::HostActor;
use moe_host::host::Host;
use moe_host::lifecycle::{QUIT_EXTERNAL_BOUND, quit_save_bounded, signal_name, watch_stop_signals};

#[test]
fn a_stop_signal_saves_like_the_quit_and_then_exits_with_its_code() {
    let dir = moe_tmp::TempPath::dir("moe-stop-signal-671");
    let path = dir.path().join("moe.db");
    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());

    let mut host = Host::new();
    let id = host.insert_session(AgentKind::Claude, "/tmp/p671".into(), None, None, Level::default(), "default");
    let key = host.session(id).unwrap().key.clone();
    host.sessions.iter_mut().find(|s| s.id == id).unwrap().t.items.push(Item::Agent { text: "unsaved words".into(), images: vec![] });
    let actor = HostActor::start(host);
    let handle = actor.handle();

    // Bounded: a stuck writer cannot hold a shutdown past the bound.
    assert!(quit_save_bounded(&handle, "test", QUIT_EXTERNAL_BOUND).is_some());

    // Written after that save: only the signal's own save can put it on disk.
    handle.test_call("late words", move |h| h.sessions.iter_mut().find(|s| s.id == id).unwrap().t.items.push(Item::Agent { text: "late words".into(), images: vec![] })).expect("the actor answers");
    let (tx, rx) = mpsc::channel();
    watch_stop_signals(handle, move |code| {
        tx.send(code).ok();
    })
    .unwrap();
    // SAFETY: raise(3) signals the calling process only; the handler installed above catches it.
    #[allow(unsafe_code)]
    unsafe {
        libc::raise(libc::SIGTERM);
    }
    let code = rx.recv_timeout(Duration::from_secs(10)).expect("the signal thread called exit");
    assert_eq!(code, 128 + libc::SIGTERM, "exit code follows the shell convention for the signal");
    assert_eq!(signal_name(libc::SIGTERM), "SIGTERM");

    moe_host::store::replace_db_for_test(Db::open(&path).unwrap());
    let db = Db::open(&path).unwrap();
    let loaded = moe_host::store::load_transcripts(&db, &[key]).unwrap();
    let t = loaded.into_iter().next().unwrap().t.expect("the transcript parses");
    assert!(t.items.iter().any(|i| matches!(i, Item::Agent { text, .. } if text == "late words")), "the signal's save was on disk before exit was called");
}
