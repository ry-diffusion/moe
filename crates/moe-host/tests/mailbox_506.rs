//! Card #506: the mailbox's latency and queue depth, for the numbers of the final actor ADR. An idle actor answers a round trip in
//! well under a frame; a burst of posts is queued (its depth is counted) and drained in order, and a call behind the burst answers
//! after all of them. The figures are printed (`--nocapture`); the asserts are loose so a loaded machine does not make it flaky.

use std::time::{Duration, Instant};

use moe_host::actor::{HostActor, SLOW_CALL, take_stats};
use moe_host::host::Host;

#[test]
fn the_mailbox_answers_inside_a_frame_and_a_burst_drains_in_order() {
    let actor = HostActor::start(Host::new());
    let h = actor.handle();
    h.test_read("warm up", |_| ()).expect("the actor answers");
    take_stats();

    // Idle: 500 round trips through `call_async`, the way the shell awaits the actor.
    let mut lat: Vec<Duration> = (0..500)
        .map(|_| {
            let t = Instant::now();
            futures::executor::block_on(h.call_async("ping", |_| ())).expect("answer");
            t.elapsed()
        })
        .collect();
    lat.sort();
    let (p50, p99, max) = (lat[250], lat[494], lat[499]);
    let idle = take_stats();
    eprintln!("mailbox 506: idle round trip p50 {p50:?} p99 {p99:?} max {max:?}; stats {idle:?}");
    assert!(p50 < SLOW_CALL, "the median round trip took {p50:?}");

    // A burst: 2000 posts that each do a little work, then a call behind them.
    let (tx, rx) = std::sync::mpsc::channel();
    for i in 0..2000_u32 {
        let tx = tx.clone();
        h.post_named("burst", move |_| {
            std::hint::black_box((0..2000_u32).fold(i, u32::wrapping_add));
            tx.send(i).ok();
        });
    }
    let t = Instant::now();
    h.test_read("behind the burst", |_| ()).expect("the actor answers");
    let drain = t.elapsed();
    let order: Vec<u32> = rx.try_iter().collect();
    let burst = take_stats();
    eprintln!("mailbox 506: burst of 2000 drained in {drain:?}, max queue {}; stats {burst:?}", burst.max_queue);
    assert_eq!(order, (0..2000).collect::<Vec<_>>(), "the mailbox is FIFO");
    assert!(burst.max_queue >= 2, "the burst queued up");
}
