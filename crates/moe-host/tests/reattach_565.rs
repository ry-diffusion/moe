//! Card #565: a restart reattaches each held agent exactly once (the launch's resume and a transcript load both ask), and what
//! is sent while the attach is in flight neither spawns a second holder nor attaches again (ADR 0033). The holders are bare
//! sockets under a temp HOME; nothing here touches the user's Moe.

use std::os::unix::net::UnixListener;

use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::host::Host;
use moe_host::session::Session;

fn session(id: u64, key: &str) -> Session {
    let mut s = Session::new(id, AgentKind::Claude, ".".into(), Level::Off);
    s.key = key.into();
    s.acp_id = Some(format!("acp-{id}"));
    s
}

#[test]
fn a_launch_reattaches_each_held_session_exactly_once() {
    // Short on purpose: a unix socket path tops out near 100 bytes on macOS.
    let home = std::path::PathBuf::from(format!("/tmp/m565-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    // SAFETY: the other tests here only read a socket path that exists in no HOME; none depends on the value.
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("HOME", &home);
    };
    std::fs::create_dir_all(moe_acp::hold::run_dir()).unwrap();
    assert!(
        moe_acp::hold::run_dir().starts_with(&home),
        "the sockets live under the temp HOME"
    );

    let keys = ["h1", "h2", "h3"];
    let _holders: Vec<UnixListener> = keys
        .iter()
        .map(|k| UnixListener::bind(moe_acp::hold::sock_path(k)).unwrap())
        .collect();
    let mut host = Host::new();
    for (i, k) in keys.iter().enumerate() {
        host.sessions.push(session(i as u64 + 1, k));
    }

    // The launch asks once per holder, and the transcript load asks again for each (the two paths of the log).
    for id in 1..=3 {
        let plan = host
            .begin_reattach(id)
            .expect("the first ask plans the attach");
        assert_eq!(
            plan.generation,
            host.sessions[id as usize - 1].connection.generation()
        );
    }
    let before: Vec<u64> = host
        .sessions
        .iter()
        .map(|s| s.connection.generation())
        .collect();
    for id in 1..=3 {
        assert!(
            host.begin_reattach(id).is_none(),
            "the second ask does nothing while the first is in flight"
        );
    }
    let after: Vec<u64> = host
        .sessions
        .iter()
        .map(|s| s.connection.generation())
        .collect();
    assert_eq!(
        before, after,
        "the first attach's connection is not replaced"
    );

    // A message sent while the attach is in flight does not spawn a holder; it stays queued for when the attach lands.
    assert!(!host.connect_allowed(1));
    // The attach failed: the guard is released and the queue may flush (and connect).
    let g = host.sessions[0].connection.generation();
    assert!(host.reattach_failed(1, g));
    assert!(
        host.connect_allowed(1) || !moe_acp::hold::alive("h1"),
        "released"
    );
    let _ = std::fs::remove_dir_all(&home);
}

/// ADR 0031/0032: the close of a replaced connection is not the agent's exit. Its `Exited` arrives under the old generation and
/// the Host refuses it, so the session keeps its client and no "agent exited" or detach happens.
#[test]
fn a_replaced_connection_closing_is_not_an_exit() {
    let mut host = Host::new();
    host.sessions.push(session(1, "r1"));
    host.sessions[0].running = true;
    let old = host.sessions[0].connection.generation();
    host.sessions[0].connection.advance();
    let items = host.sessions[0].t.items.len();
    let taken = host.take_event(
        1,
        old,
        moe_acp::Event::Exited("boom".into()),
        moe_i18n::Lang::detect(),
    );
    assert!(
        taken.is_none(),
        "an event of the replaced connection is dropped"
    );
    assert!(
        host.sessions[0].running && host.sessions[0].acp_id.is_some(),
        "the session is untouched"
    );
    assert_eq!(host.sessions[0].t.items.len(), items, "no error item");
}

/// A message sent while the attach is in flight waits in the queue instead of spawning a second holder; it goes out when the
/// attach lands (`reattach_landed` flushes the queue).
#[test]
fn a_message_during_the_reattach_waits_for_it() {
    let mut host = Host::new();
    host.sessions.push(session(1, "r2"));
    host.sessions[0].reattaching = true;
    assert!(
        !host.connect_allowed(1),
        "no holder is spawned over the attach in flight"
    );
}
