//! Card #533 (ADR 0052, 0055): the end of an Autopilot tick (the build, the announce and the restart) runs whole on the Host actor. What needs
//! the window comes back as a `UiEffect`. The build is a hook the test controls (so `bundle.sh` never runs) and the announce time is zero (so
//! nothing relaunches or waits): the test only checks the effect the Host asked for. In-memory store (see `test_db.rs`); the test waits on
//! `Change::Done` and `barrier`, never on a sleep.

use futures::StreamExt as _;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::agent_event::UiEffect;
use moe_host::host::{Change, Host};
use moe_host::orchestra::state::{RestartHooks, WindowQuiet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn moe_project(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("moe-533-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(d.join("crates/moe")).unwrap();
    std::fs::write(d.join("bundle.sh"), "exit 1").unwrap();
    moe_host::store::set_setting(
        "test: autopilot",
        &format!("autopilot:{}", moe_host::orchestra::project_key(&d)),
        "1",
    );
    moe_host::store::flush();
    d
}

fn barrier(h: &HostHandle) {
    h.test_read("barrier", |_| ()).expect("the actor answers");
}

/// Waits for `Change::Done` until `want` effects have been parked, and returns them.
fn effects(
    h: &HostHandle,
    changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>,
    want: usize,
) -> Vec<UiEffect> {
    let mut got = vec![];
    while got.len() < want {
        let Some(Change::Done) = futures::executor::block_on(changes.next()) else {
            continue;
        };
        got.extend(h.test_read("take", Host::take_done).unwrap().ui_effects);
    }
    got
}

/// A Host whose project builds Moe, one card landed there, and a build hook that counts calls and answers `build`.
fn start(
    project: &std::path::Path,
    build: Result<(), String>,
) -> (HostActor, HostHandle, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let card = moe_db::Card {
        id: 1,
        project: moe_host::orchestra::project_key(project),
        lane: "done".into(),
        title: "landed".into(),
        ..Default::default()
    };
    let mut host = Host::new();
    host.cards_sorted = Arc::new(vec![card]);
    host.autopilot.landed.push((1, "landed".into(), true));
    host.autopilot.hooks = Some(RestartHooks {
        bundle: Arc::new(move |_| {
            c.fetch_add(1, Ordering::SeqCst);
            build.clone()
        }),
        announce: std::time::Duration::ZERO,
    });
    let actor = HostActor::start(host);
    let h = actor.handle();
    (actor, h, calls)
}

#[test]
fn a_landed_moe_card_builds_announces_and_asks_the_window_to_restart() {
    let project = moe_project("restart");
    let (_actor, h, calls) = start(&project, Ok(()));
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    // 1. the build runs on the Host's runtime, through the hook; the landed card is shown when it is ready.
    h.post(Host::restart_pass);
    let first = effects(&h, &mut changes, 1);
    assert_eq!(
        first,
        [UiEffect::AutopilotLanded {
            cards: vec![(1, "landed".into(), true)]
        }]
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "one build, through the hook"
    );
    // 2. the next pass announces; the (zero) announce time passes on the runtime and the Host asks for the relaunch. Nothing relaunched here.
    h.post(Host::restart_pass);
    let second = effects(&h, &mut changes, 2);
    assert_eq!(
        second,
        [UiEffect::RestartAnnounce { n: 1 }, UiEffect::Restart]
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "the build was not run again"
    );
}

#[test]
fn text_in_the_composer_cancels_the_announced_restart() {
    let project = moe_project("typed");
    let (_actor, h, _calls) = start(&project, Ok(()));
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    // A long announce time, so the Host's own timer never fires inside the test: the test calls `restart_due` itself.
    h.post(|host| {
        host.autopilot.hooks.as_mut().unwrap().announce = std::time::Duration::from_secs(600)
    });
    h.post(Host::restart_pass);
    effects(&h, &mut changes, 1);
    h.post(Host::restart_pass);
    // The user types between the announce and the restart: the window posts it, the Host cancels.
    h.post(|host| {
        host.set_window_quiet(WindowQuiet {
            typed_text: true,
            popup_open: false,
        })
    });
    h.post(Host::restart_due);
    let got = effects(&h, &mut changes, 2);
    assert_eq!(
        got,
        [
            UiEffect::RestartAnnounce { n: 1 },
            UiEffect::RestartCancelled
        ]
    );
}

#[test]
fn a_failed_build_is_reported_and_nothing_restarts() {
    let project = moe_project("failed");
    let (_actor, h, calls) = start(&project, Err("boom".into()));
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    h.post(Host::restart_pass);
    assert_eq!(
        effects(&h, &mut changes, 1),
        [UiEffect::AutopilotBuildFailed {
            error: "boom".into()
        }]
    );
    barrier(&h);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(
        h.test_read("landed", |host| host.autopilot.landed.is_empty())
            .unwrap(),
        "a failed build forgets what landed"
    );
    assert!(
        h.test_read("restart", |host| host.autopilot.restart_at.is_none())
            .unwrap()
    );
}
