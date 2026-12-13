//! Card #502 (ADR 0055 stage (a), ADR 0061): the Host lives on its own thread and everything else talks to it by message. These
//! tests hold the mailbox to its rules and run the invariants of the old in-entity Host through the actor: the generation guards
//! (ADR 0031/0033), the reattach plan (ADR 0042), steer priority now/next/later, the lease epoch fence, the files an old build wrote.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;
use moe_host::mcp_rules::Delivery;
use moe_host::session::Session;

fn session(id: u64, key: &str) -> Session {
    let mut s = Session::new(id, AgentKind::Claude, ".".into(), Level::Off);
    s.key = key.into();
    s
}

fn actor_with(keys: &[&str]) -> HostActor {
    let mut h = Host::new();
    for (i, k) in keys.iter().enumerate() {
        h.sessions.push(session(i as u64 + 1, k));
    }
    HostActor::start(h)
}

// ---- the mailbox ----

#[test]
fn messages_run_one_at_a_time_in_order_on_the_actor_thread() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    for n in 0..20 {
        let o = order.clone();
        h.post(move |_| o.lock().unwrap().push(n));
    }
    let name = h
        .test_call("order", |_| {
            std::thread::current().name().map(str::to_string)
        })
        .unwrap();
    assert_eq!(name.as_deref(), Some("moe-host-actor"));
    assert_eq!(
        *order.lock().unwrap(),
        (0..20).collect::<Vec<_>>(),
        "FIFO: the call came after the posts"
    );
    assert_ne!(
        std::thread::current().name(),
        name.as_deref(),
        "not the caller's thread"
    );
}

/// Card #545: nothing of the handle waits for the mailbox but the two helpers of the tests, and nothing in the actor is `unsafe`: a message is owned
/// and `'static`, never a borrow of the sender's stack. The source says so; a new `unsafe` or a new blocking method fails here.
#[test]
fn the_actor_has_no_unsafe_and_the_handle_no_blocking_door() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/actor.rs"),
    )
    .unwrap();
    // The test module (if any) and comments are not code: look at the lines that are.
    let code: Vec<&str> = src
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//"))
        .collect();
    for needle in ["unsafe", "transmute", "fn erase", "allow(unsafe_code)"] {
        assert!(
            code.iter().all(|l| !l.contains(needle)),
            "actor.rs still has `{needle}`"
        );
    }
    for door in ["pub fn call<", "pub fn read<", "pub fn call_quiet<"] {
        assert!(
            !src.contains(door),
            "HostHandle still has a blocking `{door}`"
        );
    }
}

#[test]
fn the_snapshot_holds_the_change_when_the_call_returns() {
    let actor = actor_with(&["a", "b"]);
    let h = actor.handle();
    for round in 0..200 {
        h.test_call("rename", move |host| {
            host.sessions[0].title = format!("t{round}")
        })
        .unwrap();
        assert_eq!(
            h.snapshot().sessions[0].title,
            format!("t{round}"),
            "published before the caller was woken"
        );
    }
}

#[test]
fn a_read_does_not_republish_and_a_call_does() {
    let actor = actor_with(&["a"]);
    let h = actor.handle();
    let before = h.snapshot();
    h.test_read("noop", |_| ()).unwrap();
    assert!(std::sync::Arc::ptr_eq(&before, &h.snapshot()));
    h.test_call("noop", |_| ()).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&before, &h.snapshot()));
}

#[test]
fn a_panic_in_a_message_reaches_the_caller_and_the_actor_keeps_serving() {
    let actor = actor_with(&["a"]);
    let h = actor.handle();
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        h.test_call("boom", |_| panic!("boom"))
    }));
    assert!(
        caught.is_err(),
        "the caller sees the panic, as it did when Host was in the entity"
    );
    assert_eq!(
        h.test_read("still here", |host| host.sessions.len()),
        Some(1)
    );
}

#[test]
fn a_message_that_waits_too_long_in_the_mailbox_is_cancelled_and_never_runs() {
    let actor = HostActor::start_with_budget(Host::new(), Duration::from_millis(80));
    let h = actor.handle();
    let (release, hold) = std::sync::mpsc::channel::<()>();
    h.post(move |_| {
        hold.recv().ok();
    });
    let ran = std::sync::Arc::new(AtomicUsize::new(0));
    let r = ran.clone();
    let started = Instant::now();
    let out = h.test_call("late", move |_| {
        r.fetch_add(1, Ordering::SeqCst);
    });
    assert!(out.is_none(), "the caller gave up");
    assert!(started.elapsed() < Duration::from_secs(2));
    release.send(()).unwrap();
    // The actor is free again and the cancelled message is skipped.
    assert_eq!(h.test_read("after", |_| 7), Some(7));
    assert_eq!(
        ran.load(Ordering::SeqCst),
        0,
        "a cancelled message never runs (its borrows are gone)"
    );
}

#[test]
fn a_call_on_a_stopped_actor_is_refused_not_hung() {
    let actor = actor_with(&[]);
    let h: HostHandle = actor.handle();
    drop(actor);
    assert!(h.test_call("gone", |_| ()).is_none());
    assert!(h.test_read("gone", |_| ()).is_none());
}

#[test]
fn the_hook_runs_after_each_message_and_on_a_wake() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    let n = std::sync::Arc::new(AtomicUsize::new(0));
    let c = n.clone();
    h.set_hook(move |_| {
        c.fetch_add(1, Ordering::SeqCst);
    });
    h.test_call("one", |_| ()).unwrap();
    h.test_call("two", |_| ()).unwrap();
    assert_eq!(n.load(Ordering::SeqCst), 2);
    h.wake();
    h.test_read("sync", |_| ()).unwrap();
    assert_eq!(
        n.load(Ordering::SeqCst),
        4,
        "the wake ran the hook, and so did the read after it"
    );
    h.test_call_quiet("quiet", |_| ()).unwrap();
    assert_eq!(n.load(Ordering::SeqCst), 4, "a quiet call skips the hook");
}

#[test]
fn a_wait_inside_a_frame_is_counted() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    let before = moe_host::actor::render_waits();
    h.test_read("outside a frame", |_| ()).unwrap();
    assert_eq!(moe_host::actor::render_waits(), before);
    {
        let _frame = moe_host::actor::render_scope();
        h.test_read("inside a frame", |_| ()).unwrap();
    }
    assert_eq!(moe_host::actor::render_waits(), before + 1);
    assert!(moe_host::actor::render_wait_names().contains(&"inside a frame"));
}

#[test]
fn the_mailbox_reports_its_latency_and_depth() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    moe_host::actor::take_stats();
    for _ in 0..50 {
        h.test_read("stat", |_| ()).unwrap();
    }
    let s = moe_host::actor::take_stats();
    assert!(s.calls >= 50 && s.max_queue >= 1, "{s:?}");
}

// ---- the invariants, through the actor ----

/// ADR 0031/0033: the callbacks of a replaced connection change nothing; only the current generation acts.
#[test]
fn generation_guards_hold_on_the_actor() {
    let actor = actor_with(&["g"]);
    let h = actor.handle();
    let old = h
        .test_call("supersede", |host| {
            host.sessions[0].reattaching = true;
            let old = host.sessions[0].connection.generation();
            host.sessions[0].connection.advance();
            host.reattach_superseded(1, old);
            assert!(
                host.sessions[0].reattaching,
                "someone else owns the state now"
            );
            host.sessions[0].acp_id = Some("a".into());
            host.sessions[0].running = true;
            host.reattach_failed(1, old);
            assert!(
                host.sessions[0].running && host.sessions[0].acp_id.is_some(),
                "a stale failure changes nothing"
            );
            old
        })
        .unwrap();
    let now = h
        .test_call("current", |host| host.sessions[0].connection.generation())
        .unwrap();
    assert!(now > old);
    let (stale, fresh) = h
        .test_read("is_current", move |host| {
            (
                moe_host::connect::is_current_connection(&host.sessions, 1, old),
                moe_host::connect::is_current_connection(&host.sessions, 1, now),
            )
        })
        .unwrap();
    assert!(!stale && fresh);
    h.test_call("fail now", move |host| host.reattach_failed(1, now))
        .unwrap();
    let s = h.snapshot();
    assert!(
        !s.sessions[0].running && !s.sessions[0].reattaching && s.sessions[0].acp_id.is_none(),
        "the current generation's failure clears the state"
    );
}

/// ADR 0042: a reattach needs an agent session, a live holder and a loaded transcript; without them it does nothing, and the
/// plan is decided on the actor with nothing left half-set.
#[test]
fn the_reattach_plan_is_decided_on_the_actor() {
    let actor = actor_with(&["r"]);
    let h = actor.handle();
    assert!(
        h.test_call("no acp id", |host| host.begin_reattach(1))
            .unwrap()
            .is_none()
    );
    h.test_call("acp id", |host| {
        host.sessions[0].acp_id = Some("acp".into())
    })
    .unwrap();
    assert!(
        h.test_call("no holder", |host| host.begin_reattach(1))
            .unwrap()
            .is_none(),
        "no holder is alive for this key"
    );
    assert!(
        !h.snapshot().sessions[0].reattaching,
        "nothing was left marked in flight"
    );
    h.test_call("unloaded", |host| {
        host.sessions[0].transcript_loaded = false
    })
    .unwrap();
    assert!(
        h.test_call("unloaded", |host| host.begin_reattach(1))
            .unwrap()
            .is_none()
    );
}

/// Card #508: the reattach lands on the actor under the generation guard (ADR 0031/0033/0042). A stale landing changes and parks
/// nothing; a current failure frees the session, drops the agent session and parks one outcome for the shell; a superseded attach
/// only clears the in-flight mark.
#[test]
fn a_reattach_lands_on_the_actor_only_for_the_current_generation() {
    let actor = actor_with(&["r"]);
    let h = actor.handle();
    let err = || Some(Err(moe_acp::AcpError::Hold("no holder".into())));
    // Mark one in flight by hand (the holder does not exist in a test), then take the generation.
    let generation = h
        .test_call("in flight", |host| {
            host.sessions[0].reattaching = true;
            host.sessions[0].running = true;
            host.sessions[0].acp_id = Some("acp".into());
            host.sessions[0].connection.advance()
        })
        .unwrap();
    // A landing for an older generation: nothing changes, nothing is parked.
    h.test_call("stale", move |host| {
        host.reattach_landed(1, generation - 1, err())
    })
    .unwrap();
    let (reattaching, running, parked) = h
        .test_call("after stale", |host| {
            (
                host.sessions[0].reattaching,
                host.sessions[0].running,
                host.take_done().reattached.len(),
            )
        })
        .unwrap();
    assert!(
        reattaching && running && parked == 0,
        "a superseded connection changes nothing: {reattaching} {running} {parked} gen {generation}"
    );
    // The current one failed: the session is idle, has no agent session, and one outcome is parked.
    h.test_call("failed", move |host| {
        host.reattach_landed(1, generation, err())
    })
    .unwrap();
    let (reattaching, running, acp, parked) = h
        .test_call("after failure", |host| {
            (
                host.sessions[0].reattaching,
                host.sessions[0].running,
                host.sessions[0].acp_id.clone(),
                host.take_done().reattached,
            )
        })
        .unwrap();
    assert!(!reattaching && !running && acp.is_none());
    assert_eq!(parked.len(), 1);
    assert!(parked[0].events.is_none() && parked[0].sid == 1 && parked[0].generation == generation);
    // The attach never started because the connection moved on: only the in-flight mark clears.
    h.test_call("again", |host| host.sessions[0].reattaching = true)
        .unwrap();
    h.test_call("superseded", move |host| {
        host.reattach_landed(1, generation, None)
    })
    .unwrap();
    assert!(
        !h.test_call("after", |host| host.sessions[0].reattaching)
            .unwrap()
    );
}

/// `now` interrupts a running turn, `next` joins it (steer) where the agent can, `later` waits; an idle session just sends.
#[test]
fn steer_priority_now_next_later_is_decided_on_the_actor() {
    let actor = actor_with(&["claude", "agy"]);
    let h = actor.handle();
    h.test_call("setup", |host| {
        host.sessions[0].running = true;
        host.sessions[1].agent = AgentKind::Agy;
        host.sessions[1].running = true;
    })
    .unwrap();
    let ask = |id: u64, p: &'static str| {
        h.test_read("delivery", move |host| host.delivery_how(false, id, p))
            .unwrap()
    };
    assert_eq!(ask(1, "now"), Ok(Delivery::Interrupt));
    assert_eq!(ask(1, "next"), Ok(Delivery::Steer));
    assert_eq!(ask(1, "later"), Ok(Delivery::Queue));
    assert_eq!(
        ask(2, "next"),
        Ok(Delivery::Queue),
        "agy speaks plain ACP: no steer, so next waits for the turn's end"
    );
    assert!(ask(1, "soon").is_err());
    h.test_call("idle", |host| host.sessions[0].running = false)
        .unwrap();
    for p in ["now", "next", "later"] {
        assert_eq!(ask(1, p), Ok(Delivery::Send), "idle: a turn of its own");
    }
}

/// #314: a worker or reviewer holding an older lease epoch than the card's current one is fenced out before anything is written, even
/// when it races the re-lease: the actor takes one message at a time, so the check and the write never interleave with another.
#[test]
fn the_lease_epoch_fence_is_a_check_and_set_on_the_actor() {
    use moe_host::orchestra::cards::set_deps_fenced;
    let actor = actor_with(&[]);
    let h = actor.handle();
    let db = std::sync::Arc::new(std::sync::Mutex::new(moe_db::Db::memory().unwrap()));
    let mk = |t: &str| {
        db.lock()
            .unwrap()
            .add_card(&moe_db::NewCard {
                project: "p".into(),
                title: t.into(),
                ..Default::default()
            })
            .unwrap()
    };
    let (a, b, c) = (mk("a"), mk("b"), mk("c"));
    db.lock().unwrap().set_card_deps(c, &[a]).unwrap();
    let e1 = db
        .lock()
        .unwrap()
        .lease(c, "w1", None, None, Duration::from_secs(60))
        .unwrap();
    assert_eq!(
        db.lock()
            .unwrap()
            .expire_leases(i64::MAX / 2)
            .unwrap()
            .len(),
        1
    );
    let e2 = db
        .lock()
        .unwrap()
        .lease(c, "w2", None, None, Duration::from_secs(60))
        .unwrap();
    assert!(e2 > e1);
    // The fenced worker's writes race each other from four threads; every one goes through the mailbox and every one is refused.
    let refused = std::sync::Arc::new(AtomicUsize::new(0));
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let (h, db, refused) = (h.clone(), db.clone(), refused.clone());
            let db2 = db.clone();
            std::thread::Builder::new()
                .name("moe-stale-writer".into())
                .spawn(move || {
                    for _ in 0..25 {
                        let r = h
                            .test_call("stale write", {
                                let db = db2.clone();
                                move |_| {
                                    set_deps_fenced(
                                        &mut db.lock().unwrap(),
                                        "worker",
                                        c,
                                        Some(e1),
                                        &[b],
                                    )
                                }
                            })
                            .unwrap();
                        if r.is_err() {
                            refused.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                })
                .unwrap()
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(
        refused.load(Ordering::SeqCst),
        100,
        "a stale epoch never wins"
    );
    assert_eq!(
        db.lock().unwrap().card_deps(c).unwrap(),
        vec![a],
        "dependencies untouched"
    );
    // The current holder writes, and a missing epoch or an unknown card fails closed.
    let fenced = |epoch: Option<i64>, role: &'static str, card: i64, deps: Vec<i64>| {
        let db = db.clone();
        h.test_call("fenced write", move |_| {
            set_deps_fenced(&mut db.lock().unwrap(), role, card, epoch, &deps)
        })
    };
    assert!(fenced(Some(e2), "worker", c, vec![b]).unwrap().is_ok());
    assert!(fenced(None, "worker", c, vec![]).unwrap().is_err());
    assert!(fenced(Some(1), "reviewer", 9_999, vec![]).unwrap().is_err());
    assert_eq!(db.lock().unwrap().card_deps(c).unwrap(), vec![b]);
}

// ---- what an old build wrote ----

/// ADR 0035/0038/0045, card #500: the pre-card-500 database still reads through the actor, item for item, and its pending queues
/// land on the sessions the same way.
#[test]
fn the_pre_card_500_fixture_loads_through_the_actor() {
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pre-card-500.db");
    let dir = moe_tmp::TempPath::dir("moe-actor-fixture");
    let copy = dir.path().join("moe.db");
    std::fs::copy(&fixture, &copy).unwrap();
    let actor = actor_with(&["fixture-session"]);
    let h = actor.handle();
    let n = h
        .test_call("load fixture", move |host| {
            let db = moe_db::Db::open(&copy).unwrap();
            let loaded = moe_host::store::load_transcripts(&db, &["fixture-session".to_string()])
                .unwrap()
                .remove(0);
            host.sessions[0].transcript_loaded = false;
            assert!(host.sessions[0].apply_transcript(loaded.t));
            host.sessions[0].t.items.len()
        })
        .unwrap();
    assert_eq!(n, 120);
    assert_eq!(
        h.snapshot().sessions[0].t.items.len(),
        120,
        "the snapshot shares the blocks the actor holds"
    );
}

#[test]
fn a_call_from_the_actors_own_thread_is_refused_instead_of_waiting_for_itself() {
    let a = actor_with(&["a"]);
    let h = a.handle();
    let inner = h.clone();
    // In a debug build the refusal is also an assert; the job's panic reaches the caller. Either way it returns, never hangs.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        h.test_call("outer", move |_| {
            let nested = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                inner.test_call("nested", |_| 1)
            }));
            nested.is_err() || matches!(nested, Ok(None))
        })
    }));
    let v = outcome.unwrap_or_else(|_| {
        panic!("the outer job must survive: the nested panic is caught inside it")
    });
    assert_eq!(v, Some(true), "the nested call must be refused with None");
    assert_eq!(
        h.test_call("after", |h| h.sessions.len()),
        Some(1),
        "the actor is still alive and serving"
    );
}

// ---- card #505: posting, async answers and the mirror ----

/// A posted message publishes a snapshot and wakes the shell once per message; the version only goes up.
#[test]
fn a_post_publishes_and_wakes_the_shell() {
    let actor = actor_with(&["a"]);
    let h = actor.handle();
    let wakes = std::sync::Arc::new(AtomicUsize::new(0));
    let w = wakes.clone();
    h.set_notifier(move || {
        w.fetch_add(1, Ordering::SeqCst);
    });
    let v0 = h.version();
    h.post(|host| host.sessions[0].title = "posted".into());
    h.test_call("barrier", |_| ()).unwrap();
    assert_eq!(h.snapshot().sessions[0].title, "posted");
    assert!(h.version() > v0);
    assert_eq!(
        wakes.load(Ordering::SeqCst),
        1,
        "one wake for the one post (the call is not a post)"
    );
}

/// The wake-up is only a hint: a shell that lost every one of them (or got them late) re-reads the snapshot by its version and sees the
/// last state, never an older one.
#[test]
fn the_mirror_converges_when_the_wakes_are_lost_or_late() {
    let actor = actor_with(&["a"]);
    let h = actor.handle();
    h.set_notifier(|| {}); // every wake-up is lost
    let held = h.snapshot();
    let held_version = h.version();
    for n in 0..50 {
        h.post(move |host| host.sessions[0].title = format!("t{n}"));
    }
    h.test_call("barrier", |_| ()).unwrap();
    assert_eq!(held.sessions[0].title, "", "the copy the shell held is old");
    assert_ne!(
        h.version(),
        held_version,
        "the version says the shell's copy is behind"
    );
    let fresh = h.snapshot();
    assert_eq!(
        fresh.sessions[0].title, "t49",
        "the next read is the last state, whatever the order the wakes arrived in"
    );
    // A late wake that re-reads an already current snapshot changes nothing.
    assert_eq!(h.snapshot().sessions[0].title, "t49");
    let versions: Vec<u64> = (0..3).map(|_| h.version()).collect();
    assert!(versions.windows(2).all(|w| w[0] <= w[1]));
}

/// `call_async` does not wait; its answer arrives, and the snapshot already holds the change when it does (no stale frame).
#[test]
fn call_async_delivers_its_answer_with_the_snapshot_already_fresh() {
    let actor = actor_with(&["a"]);
    let h = actor.handle();
    let before = moe_host::actor::blocking_calls();
    let fut = h.call_async("rename", |host| {
        host.sessions[0].title = "async".into();
        7_u32
    });
    assert_eq!(
        moe_host::actor::blocking_calls(),
        before,
        "posting the message did not wait"
    );
    let answer = futures::executor::block_on(fut);
    assert_eq!(answer, Some(7));
    assert_eq!(h.snapshot().sessions[0].title, "async");
}

#[test]
fn call_async_on_a_stopped_actor_answers_none() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    drop(actor);
    assert_eq!(
        futures::executor::block_on(h.call_async("late", |_| 1)),
        None
    );
}

#[test]
fn a_panic_in_a_posted_message_does_not_end_the_actor() {
    let actor = actor_with(&["a"]);
    let h = actor.handle();
    h.post(|_| panic!("boom in a post"));
    assert_eq!(h.test_call("after", |h| h.sessions.len()), Some(1));
}

/// A queued message leaves the queue once: posts that race for it around a reattach (which holds the queue back while it is in flight)
/// deliver it exactly once.
#[test]
fn a_queued_message_is_delivered_exactly_once_across_a_reattach() {
    use moe_host::session::PendingMessage;
    let actor = actor_with(&["q"]);
    let h = actor.handle();
    h.test_call("queue", |host| {
        host.sessions[0]
            .queued
            .push(PendingMessage::new("hello".into(), vec![], None));
        // A reattach in flight: the transcript is not loaded yet, which holds the queue back.
        host.sessions[0].transcript_loaded = false;
        host.sessions[0].reattaching = true;
    })
    .unwrap();
    let delivered = std::sync::Arc::new(AtomicUsize::new(0));
    let try_flush = |h: &HostHandle| {
        let d = delivered.clone();
        h.post(move |host| {
            if host.next_queued(1, false).is_some() {
                d.fetch_add(1, Ordering::SeqCst);
            }
        });
    };
    for _ in 0..3 {
        try_flush(&h);
    }
    h.test_call("barrier", |_| ()).unwrap();
    assert_eq!(
        delivered.load(Ordering::SeqCst),
        0,
        "held back while the reattach is in flight"
    );
    let generation = h
        .test_call("gen", |host| host.sessions[0].connection.generation())
        .unwrap();
    h.post(move |host| {
        host.reattach_superseded(1, generation);
        host.sessions[0].transcript_loaded = true;
    });
    for _ in 0..5 {
        try_flush(&h);
    }
    h.test_call("barrier", |_| ()).unwrap();
    assert_eq!(
        delivered.load(Ordering::SeqCst),
        1,
        "delivered once, never twice"
    );
    assert!(h.snapshot().sessions[0].queued.is_empty());
}

// ---- card #514: the state connect depends on lives on the Host and reaches the shell by the snapshot ----

#[test]
fn thinking_display_set_from_the_window_reaches_the_host_and_the_snapshot() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    assert_eq!(
        h.snapshot().thinking_display,
        "summarized",
        "the default of the setting"
    );
    h.post(|host| host.thinking_display = "omitted".into());
    h.test_read("barrier", |_| ()).unwrap();
    assert_eq!(h.snapshot().thinking_display, "omitted");
    // What the next connect reads is the Host's own value, the same one the settings are saved from.
    assert_eq!(
        h.test_read("next connect", |host| host.thinking_display.clone())
            .unwrap(),
        "omitted"
    );
}

#[test]
fn discovered_models_reach_the_picker_by_the_snapshot_and_a_live_list_wins() {
    let actor = actor_with(&["a"]);
    let h = actor.handle();
    let fallback = h.snapshot().models_for(AgentKind::Codex);
    assert_eq!(
        fallback,
        moe_host::session::default_models(AgentKind::Codex),
        "nothing found yet: the built-in list"
    );
    let found = vec![moe_host::session::ModelOpt {
        id: "gpt-x".into(),
        name: "GPT X".into(),
        efforts: vec![],
    }];
    let f = found.clone();
    h.post(move |host| host.models_discovered(vec![(AgentKind::Codex, f)]));
    h.test_read("barrier", |_| ()).unwrap();
    let ids = |v: Vec<moe_host::session::ModelOpt>| v.into_iter().map(|m| m.id).collect::<Vec<_>>();
    assert_eq!(ids(h.snapshot().models_for(AgentKind::Codex)), ["gpt-x"]);
    // An agent that connects and lists its models replaces the discovered list for its engine.
    let live = vec![moe_host::session::ModelOpt {
        id: "gpt-live".into(),
        name: "Live".into(),
        efforts: vec![],
    }];
    h.post(move |host| {
        host.discovered_models.insert(AgentKind::Codex, live);
    });
    h.test_read("barrier", |_| ()).unwrap();
    assert_eq!(ids(h.snapshot().models_for(AgentKind::Codex)), ["gpt-live"]);
    // Later discovery never overwrites it (a startup race).
    h.post(move |host| host.models_discovered(vec![(AgentKind::Codex, found)]));
    h.test_read("barrier", |_| ()).unwrap();
    assert_eq!(ids(h.snapshot().models_for(AgentKind::Codex)), ["gpt-live"]);
}

#[test]
fn the_plugins_shared_state_is_published_by_the_host() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    let published = h.snapshot().plugin_shared.clone();
    let owned = h
        .test_read("shared", |host| host.plugins.shared.clone())
        .unwrap();
    assert!(
        std::sync::Arc::ptr_eq(&published, &owned),
        "the views and the connect read the one the Host owns"
    );
}

#[test]
fn the_language_of_the_host_follows_the_setting_with_one_instance() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    h.post(|host| host.set_lang(moe_i18n::Lang::PtBr));
    let t = h
        .test_read("t", |host| host.i18n.t("connect-hint"))
        .unwrap();
    assert!(t.starts_with("Se o agente"), "{t}");
    h.post(|host| host.set_lang(moe_i18n::Lang::En));
    let t = h
        .test_read("t", |host| host.i18n.t("connect-hint"))
        .unwrap();
    assert!(t.starts_with("If the agent"), "{t}");
    // The text the migration answers an open permission with is the Host's too.
    assert_eq!(
        h.test_read("t", |host| host.i18n.t("migrate-permission-expired"))
            .unwrap(),
        "Expired on migration"
    );
    h.post(|host| host.set_lang(moe_i18n::Lang::PtBr));
    assert_eq!(
        h.test_read("t", |host| host.i18n.t("migrate-permission-expired"))
            .unwrap(),
        "Expirada na migração"
    );
}

/// Card #514: a connect lands on the actor under the generation guard (ADR 0031/0033). A superseded open changes and parks nothing; the
/// current one that failed puts the error and the hint (in the Host's language) in the transcript and parks nothing for the shell.
#[test]
fn a_connect_lands_on_the_actor_only_for_the_current_generation() {
    let actor = actor_with(&["c"]);
    let h = actor.handle();
    h.post(|host| host.set_lang(moe_i18n::Lang::PtBr));
    let generation = h
        .test_call("connecting", |host| {
            host.sessions[0].connecting = true;
            host.sessions[0].connection.advance()
        })
        .unwrap();
    let failed = || Err(moe_acp::AcpError::Hold("no agent".into()));
    let channel = || futures::channel::mpsc::unbounded().1;
    let items = |h: &HostHandle| {
        h.test_read("items", |host| {
            (
                host.sessions[0].connecting,
                host.sessions[0].failed,
                host.sessions[0].t.items.len(),
                host.done.lock().unwrap().connected.len(),
            )
        })
        .unwrap()
    };
    // A stale landing: nothing changes.
    h.test_call("stale", move |host| {
        host.connect_landed(1, generation - 1, failed(), channel())
    })
    .unwrap();
    assert_eq!(
        items(&h),
        (true, false, 0, 0),
        "a superseded connection changes nothing"
    );
    // The current one failed: the session stops connecting, keeps the failure, and the hint follows the error.
    h.test_call("failed", move |host| {
        host.connect_landed(1, generation, failed(), channel())
    })
    .unwrap();
    let (connecting, failed, n, parked) = items(&h);
    assert!(!connecting && failed && n == 1 && parked == 0);
    let text = h
        .test_read("text", |host| match &host.sessions[0].t.items[0] {
            moe_core::Item::Error { text } => text.clone(),
            other => panic!("{other:?}"),
        })
        .unwrap();
    assert!(text.ends_with("Se o agente pedir login, rode ele uma vez no terminal (claude, codex ou agy) e tente de novo."), "{text}");
}

/// Card #514: the connect is refused while a reattach is in flight (ADR 0042): nothing is marked connecting, nothing is spawned.
#[test]
fn a_connect_is_refused_while_a_reattach_is_in_flight() {
    let actor = actor_with(&["c"]);
    let h = actor.handle();
    h.post(|host| host.sessions[0].reattaching = true);
    h.post(|host| host.connect(1));
    h.test_read("barrier", |_| ()).unwrap();
    assert!(!h.snapshot().sessions[0].connecting);
    // And a session that is not there is not an error.
    h.post(|host| host.connect(99));
    h.test_read("barrier", |_| ()).unwrap();
}

/// Card #514: an action for a session the Host does not have (not added yet, or already deleted) is refused quietly, never a panic: a
/// connect, the token landing of a connect, a connect landing, and a migration all leave the Host as they found it.
#[test]
fn actions_for_a_session_the_host_does_not_have_are_refused_quietly() {
    let actor = actor_with(&["only"]);
    let h = actor.handle();
    h.post(|host| host.connect(99));
    h.post(|host| host.connect_with_token(99, Some("t".into())));
    h.post(|host| host.migrate_session(99, AgentKind::Codex, None, None));
    h.post(|host| {
        host.connect_landed(
            99,
            1,
            Err(moe_acp::AcpError::Hold("x".into())),
            futures::channel::mpsc::unbounded().1,
        )
    });
    h.test_read("barrier", |_| ()).unwrap();
    let (n, parked) = h
        .test_read("state", |host| {
            let done = host.done.lock().unwrap();
            (
                host.sessions.len(),
                done.connected.len() + done.ui_effects.len(),
            )
        })
        .unwrap();
    assert_eq!((n, parked), (1, 0));
    assert!(
        h.test_call("still serving", |_| true).unwrap(),
        "the actor is alive"
    );
}

// ---- card #509: sleep, limits and the probe run whole on the actor ----

const NOW: i64 = 1_800_000_000;

fn sleep_effects(h: &HostHandle) -> Vec<moe_host::sleep_host::SleepEffect> {
    h.test_call("effects", |host| host.take_done().sleep_effects)
        .unwrap()
}

/// A plan limit on a running turn puts the agent to sleep and cuts the turn; the wake sends "continue" to the cut session, once.
/// The mailbox is FIFO, so `call` is the barrier: no sleeps.
#[test]
fn a_quota_limit_puts_the_agent_to_sleep_and_the_wake_continues_the_cut_turn() {
    use moe_core::sleep::Wake;
    use moe_host::sleep_host::SleepEffect;
    let actor = actor_with(&["a", "b"]);
    let h = actor.handle();
    h.test_call("running", |host| host.sessions[0].running = true)
        .unwrap();
    h.post(|host| host.turn_failed(1, "You've hit your usage limit", None, NOW));
    let (until, cut, idle_cut) = h
        .test_read("state", |host| {
            (
                host.sleeps.until("claude"),
                host.sessions[0].sleep_cut,
                host.sessions[1].sleep_cut,
            )
        })
        .unwrap();
    assert!(until.is_some_and(|u| u > NOW), "{until:?}");
    assert!(cut && !idle_cut, "only the running turn is cut");
    let effects = sleep_effects(&h);
    assert!(
        matches!(
            effects.as_slice(),
            [SleepEffect::Asleep {
                first: true,
                sessions: 2,
                ..
            }]
        ),
        "{effects:?}"
    );
    // A second failure of the same account is not a first sleep: no second note to the orchestrator.
    h.post(|host| host.turn_failed(2, "You've hit your usage limit", None, NOW + 1));
    let effects = sleep_effects(&h);
    assert!(
        effects
            .iter()
            .all(|e| !matches!(e, SleepEffect::Asleep { first: true, .. })),
        "{effects:?}"
    );

    // The turn ended (the cut one is no longer running): waking sends "continue" to it and clears the sleep.
    h.test_call("ended", |host| host.sessions[0].running = false)
        .unwrap();
    h.post(|host| host.wake_now(1));
    let (until, cut) = h
        .test_read("state", |host| {
            (host.sleeps.until("claude"), host.sessions[0].sleep_cut)
        })
        .unwrap();
    assert_eq!((until, cut), (None, false));
    let effects = sleep_effects(&h);
    // Session 2 failed while the account slept, so its turn was cut too: both continue, in id order.
    assert!(
        matches!(
            effects.as_slice(),
            [
                SleepEffect::Send {
                    sid: 1,
                    wake: Wake::Continue
                },
                SleepEffect::Send {
                    sid: 2,
                    wake: Wake::Continue
                }
            ]
        ),
        "{effects:?}"
    );
    // Waking again changes nothing.
    h.post(|host| host.wake_now(1));
    assert!(sleep_effects(&h).is_empty());
}

#[test]
fn in_migrate_mode_a_quota_limit_asks_for_the_toast_and_does_not_sleep() {
    use moe_host::sleep_host::SleepEffect;
    let actor = actor_with(&["a"]);
    let h = actor.handle();
    h.post(|host| host.limit_mode = moe_core::sleep::LimitMode::Migrate);
    h.post(|host| host.turn_failed(1, "You've hit your usage limit", None, NOW));
    assert_eq!(
        h.test_read("until", |host| host.sleeps.until("claude"))
            .unwrap(),
        None
    );
    let effects = sleep_effects(&h);
    assert!(
        matches!(
            effects.as_slice(),
            [SleepEffect::SuggestMigration {
                agent: AgentKind::Claude,
                profile: None
            }]
        ),
        "{effects:?}"
    );
}

/// The probe answers on the actor: a window still blocked pushes the sleep back; no blocking window (or no answer) wakes; an answer for
/// a sleep that changed meanwhile is dropped.
#[test]
fn the_probe_answer_pushes_the_sleep_back_or_wakes_it_on_the_actor() {
    let actor = actor_with(&["a"]);
    let h = actor.handle();
    h.test_call("asleep", |host| {
        host.sleeps.put("claude", NOW - 10);
        host.sleep_probing.insert("claude".into());
    })
    .unwrap();
    // The sleep was moved since the probe started: its answer is ignored, the flag clears.
    h.post(|host| host.sleep_probed("claude".into(), NOW - 99, None, NOW));
    let (until, probing) = h
        .test_read("state", |host| {
            (
                host.sleeps.until("claude"),
                host.sleep_probing.contains("claude"),
            )
        })
        .unwrap();
    assert_eq!((until, probing), (Some(NOW - 10), false));
    // No limits came back: the agent wakes.
    h.post(|host| host.sleep_probed("claude".into(), NOW - 10, None, NOW));
    assert_eq!(
        h.test_read("until", |host| host.sleeps.until("claude"))
            .unwrap(),
        None
    );
}

#[test]
fn a_due_sleep_of_an_unknown_agent_wakes_without_a_probe_and_the_flag_is_a_cas() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    h.test_call("ghost", |host| {
        host.sleeps.put("ghost", NOW - 3600);
        host.wake_due(NOW);
    })
    .unwrap();
    assert_eq!(
        h.test_read("state", |host| (
            host.sleeps.until("ghost"),
            host.sleep_probing.len()
        ))
        .unwrap(),
        (None, 0)
    );
    // A probe already running for the key: a second tick starts nothing.
    let n = h
        .test_call("busy", |host| {
            host.sleeps.put("claude", NOW - 3600);
            host.sleep_probing.insert("claude".into());
            host.wake_due(NOW);
            host.sleeps.until("claude")
        })
        .unwrap();
    assert_eq!(n, Some(NOW - 3600));
}

/// An action for a session the Host does not have yet (the UI was faster than the Host): refused quietly, no panic.
#[test]
fn sleep_actions_for_a_session_the_host_does_not_have_are_refused_quietly() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    h.post(|host| host.wake_now(404));
    h.post(|host| host.turn_failed(404, "You've hit your usage limit", None, NOW));
    assert!(
        h.test_read("barrier", |host| host.sleeps.is_empty())
            .unwrap()
    );
    assert!(sleep_effects(&h).is_empty());
}

// ---- card #509: startup, ticks and the mirror's facts run on the actor ----

/// The startup restores the saved sessions on the actor and reads their transcripts off it; the shell hears by `Done`. The wait is the
/// Host's own change channel, not a sleep.
#[test]
fn the_startup_restores_the_saved_sessions_and_loads_their_transcripts_on_the_actor() {
    use futures::StreamExt as _;
    moe_host::lifecycle::NO_TIMERS.store(true, Ordering::Relaxed);
    let mut saved = session(900, "startup-509");
    saved.t.push_user("before the restart".into(), vec![]);
    moe_host::store::save(&saved, None);
    moe_host::store::flush();

    let actor = actor_with(&[]);
    let h = actor.handle();
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    h.post(Host::startup);
    // The restore is on the actor: it is there, still loading, when the barrier returns.
    let (restored, loading) = h
        .test_read("restored", |host| {
            host.sessions
                .iter()
                .find(|s| s.key == "startup-509")
                .map_or_default(|s| (true, s.transcript_loading))
        })
        .unwrap();
    assert!(
        restored && loading,
        "the saved session is back and its transcript is being read"
    );
    let loaded = loop {
        let Some(moe_host::host::Change::Done) = futures::executor::block_on(changes.next()) else {
            continue;
        };
        let done = h.test_call("take", |host| host.take_done()).unwrap();
        if let Some(l) = done.loaded.into_iter().next() {
            break l;
        }
    };
    assert!(
        loaded
            .probe
            .is_some_and(|p| p.is::<moe_host::lifecycle::LaunchProbe>()),
        "the launch probe ran beside the read"
    );
    let n = h
        .test_call("apply", move |host| {
            host.apply_loaded(loaded.transcripts);
            host.sessions
                .iter()
                .find(|s| s.key == "startup-509")
                .map(|s| (s.transcript_loaded, s.t.items.len()))
        })
        .unwrap();
    assert_eq!(n, Some((true, 1)));
    assert!(
        !h.test_read("timers", |host| host.timers_started).unwrap(),
        "the tests' switch kept the timers off"
    );
}

/// The 1 s tick ends a wake that has been silent for 10 minutes, and says whether anything still works.
#[test]
fn the_session_tick_ends_a_silent_wake_and_reports_work_on_the_actor() {
    let actor = actor_with(&["a", "b"]);
    let h = actor.handle();
    let (before, after, quiet) = h
        .test_call("tick", |host| {
            host.sessions[0].t.awake = Some(1);
            host.sessions[0].last_activity =
                std::time::SystemTime::now() - Duration::from_secs(601);
            host.sessions[1].t.awake = Some(2);
            let before = host.tick_sessions();
            let after = host.sessions[0].t.awake;
            host.sessions[1].t.awake = None;
            (before, after, host.tick_sessions())
        })
        .unwrap();
    assert!(before, "the recent wake still works");
    assert_eq!(after, None, "the silent one ended");
    assert!(!quiet);
}

/// What the shell's mirror copies travels in the snapshot the actor publishes, so nothing asks the actor for it.
#[test]
fn the_mirror_facts_travel_in_the_snapshot() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    h.post(|host| {
        host.limit_mode = moe_core::sleep::LimitMode::Migrate;
        host.projects.push("/tmp/p-509".into());
    });
    h.test_read("barrier", |_| ()).unwrap();
    let snap = h.snapshot();
    assert_eq!(snap.limit_mode, moe_core::sleep::LimitMode::Migrate);
    assert!(snap.projects.iter().any(|p| p.ends_with("p-509")));
}

// ---- card #510: leases, the card move and the navigation run on the actor ----

/// The store is one per test binary and `expire_leases` is global: a test that expires leases "ten thousand seconds from now" also expires every
/// other `building` card with a lease, whatever test made it. The tests that lease a card and then read its epoch hold this for their whole body,
/// so the expiry of one never lands between the lease and the moves of another (card #537: the race test saw both owners fenced).
static LEASED_CARDS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn new_card_in(project: &str, title: &str) -> i64 {
    moe_host::store::with("test: add card", |db| {
        db.add_card(&moe_db::NewCard {
            project: project.into(),
            title: title.into(),
            ..Default::default()
        })
    })
    .expect("card added")
}

/// A lease that ran out goes back to the inbox with the epoch bumped, and its landing on the actor parks what the card owes for the shell
/// (the worker to fence, the target to free, the notice). The write is the awaited check-and-set on moe-io (#314), the landing is one message.
#[test]
fn an_expired_lease_goes_back_to_the_inbox_and_the_actor_parks_what_it_owes() {
    use futures::StreamExt as _;
    let _leased = LEASED_CARDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let id = new_card_in("/tmp/lease-510-expiry", "expiring");
    let epoch = moe_host::store::with("test: lease", |db| {
        db.lease(
            id,
            "w510",
            Some("moe/card-510"),
            Some("/tmp/wt-510"),
            Duration::from_secs(600),
        )
    })
    .unwrap();
    let mut worker = session(1, "w510");
    worker.role = "worker".into();
    worker.card_id = Some(id);
    let mut host = Host::new();
    host.sessions.push(worker);
    let actor = HostActor::start(host);
    let h = actor.handle();
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();
    // The card is in the actor's cache as the board snapshot would have it (building, held).
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    h.post(move |host| host.put_card_in_cache(&card));
    // The silent lease expires on moe-io: an awaited write, never a send.
    let expired = smol::block_on(moe_host::store::call("test: expire", |db| {
        db.expire_leases(moe_db::now() + 10_000)
    }))
    .unwrap();
    assert!(expired.contains(&id));
    let back = moe_host::store::with("test: reload", |db| db.card(id)).unwrap();
    assert_eq!(
        (back.lane.as_str(), back.session_key, back.lease_epoch),
        ("inbox", None, epoch + 1)
    );
    // It lands on the actor as one message; the tick's slot is free again afterwards.
    h.post(move |host| {
        assert!(host.lease_tick_begin(), "the pass claims the slot");
        host.lease_landed(expired);
    });
    let owed = loop {
        let Some(moe_host::host::Change::Done) = futures::executor::block_on(changes.next()) else {
            continue;
        };
        let owed = h
            .test_call("take", |host| host.take_done().leases_expired)
            .unwrap();
        if !owed.is_empty() {
            break owed;
        }
    };
    let e = owed
        .iter()
        .find(|e| e.card == id)
        .expect("the expired card is parked");
    assert_eq!(
        e.workers,
        vec![1],
        "the worker of the card is named so the shell fences it"
    );
    assert!(
        h.test_read("slot", |host| !host.lease_tick_inflight)
            .unwrap(),
        "the tick does not stay claimed"
    );
    assert!(
        e.notice
            .as_ref()
            .is_some_and(|(_, text, _)| text.contains("lost the lease"))
    );
}

/// The tick does not stack a second heartbeat job: the flag is decided inside one message.
#[test]
fn two_lease_passes_in_a_row_start_one_job() {
    let actor = actor_with(&[]);
    let h = actor.handle();
    let (first, second) = h
        .test_call("two", |host| {
            (host.lease_tick_begin(), host.lease_tick_begin())
        })
        .unwrap();
    assert_eq!((first, second), (true, false));
    h.test_call("end", Host::lease_tick_end).unwrap();
}

/// Two owners that hold the same epoch both try to take the card back to the inbox at once: the check-and-set on moe-io lets one win and
/// fences the other (the epoch moves on with the winner). `std::sync::Barrier` lines the two up; no sleeps.
#[test]
fn two_owners_of_one_epoch_race_and_only_one_wins() {
    let _leased = LEASED_CARDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let id = new_card_in("/tmp/lease-510-cas", "race");
    let epoch = moe_host::store::with("test: lease", |db| {
        db.lease(id, "owner", None, None, Duration::from_secs(600))
    })
    .unwrap();
    for round in 0..8 {
        let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
        let id = if round == 0 {
            id
        } else {
            let id = new_card_in("/tmp/lease-510-cas", "race again");
            moe_host::store::with("test: lease", |db| {
                db.lease(id, "owner", None, None, Duration::from_secs(600))
            })
            .unwrap();
            id
        };
        let epoch = moe_host::store::with("test: epoch", |db| db.card(id))
            .unwrap()
            .lease_epoch;
        let tries: Vec<_> = (0..2)
            .map(|n| {
                let gate = gate.clone();
                std::thread::Builder::new()
                    .name(format!("moe-cas-owner-{n}"))
                    .spawn(move || {
                        gate.wait();
                        smol::block_on(moe_host::store::call("test: fenced move", move |db| {
                            db.move_card(id, "inbox", Some(epoch), Some(&format!("owner {n}")))
                        }))
                    })
                    .unwrap()
            })
            .collect();
        let won = tries.into_iter().filter_map(|t| t.join().unwrap()).count();
        assert_eq!(
            won, 1,
            "round {round}: exactly one owner of epoch {epoch} wins"
        );
        let after = moe_host::store::with("test: after", |db| db.card(id)).unwrap();
        assert_eq!(
            after.lease_epoch,
            epoch + 1,
            "the winner's move bumped the epoch"
        );
    }
    let _ = epoch;
}
