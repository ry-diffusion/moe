//! Tracing and in-memory statistics of every database op (card #302, on top of ADR 0044).
//!
//! Every job the io threads (and a sync `store::with`/`read` on another thread) run goes through
//! [`run`]: a `db_op` span with what, thread, `queue_ms`, `run_ms` and rows/bytes when known; DEBUG
//! normally, WARN past [`SLOW_OP`]. The last [`WINDOW_OPS`] ops per thread are kept so the title bar
//! can show "Slow I/O" and a popover with the slowest labels, reading only this memory (no DB).
//!
//! Indicator rule (final): turns on when the p95 of queue+run over the last [`RECENT`] is above
//! [`P95_ON`], or a queued job has waited more than [`STUCK_QUEUE`]; turns off only after the p95 has
//! stayed under [`CLEAR_BELOW`] (and nothing is stuck) for [`QUIET`].

use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// An op (queue wait + run) past this logs at WARN instead of DEBUG.
pub const SLOW_OP: Duration = Duration::from_millis(500);
/// Ops kept per thread.
pub const WINDOW_OPS: usize = 200;
/// The span of time the p95 looks at.
pub const RECENT: Duration = Duration::from_secs(30);
/// p95 over this turns the indicator on.
pub const P95_ON: Duration = Duration::from_secs(2);
/// A job queued longer than this turns the indicator on.
pub const STUCK_QUEUE: Duration = Duration::from_secs(5);
/// p95 under this starts the quiet period that turns the indicator off.
pub const CLEAR_BELOW: Duration = Duration::from_secs(1);
/// How long latency must stay under [`CLEAR_BELOW`] before the indicator clears.
pub const QUIET: Duration = Duration::from_secs(30);

/// Threads whose ops are tracked, in `Stats::windows` order.
const THREADS: [&str; 3] = ["moe-io", "moe-io-read", "sync"];

#[derive(Clone, Debug)]
pub struct Op {
    pub what: String,
    pub queue_ms: u64,
    pub run_ms: u64,
    /// Milliseconds since `EPOCH` when it finished.
    pub at_ms: u64,
}

impl Op {
    fn total(&self) -> u64 {
        self.queue_ms + self.run_ms
    }
}

/// One slow label of the window: its worst total and how often it ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slow {
    pub what: String,
    pub max_ms: u64,
    pub count: usize,
}

/// The last ops of one thread.
#[derive(Default)]
pub struct Window {
    ops: VecDeque<Op>,
}

impl Window {
    pub fn push(&mut self, op: Op) {
        if self.ops.len() == WINDOW_OPS {
            self.ops.pop_front();
        }
        self.ops.push_back(op);
    }

    /// Totals of the ops that finished within `span` before `now_ms`, ascending.
    fn totals(&self, now_ms: u64, span: Duration) -> Vec<u64> {
        let from = now_ms.saturating_sub(span.as_millis() as u64);
        let mut v: Vec<u64> = self
            .ops
            .iter()
            .filter(|o| o.at_ms >= from)
            .map(Op::total)
            .collect();
        v.sort_unstable();
        v
    }

    pub fn p50(&self, now_ms: u64, span: Duration) -> u64 {
        percentile(&self.totals(now_ms, span), 50)
    }

    pub fn p95(&self, now_ms: u64, span: Duration) -> u64 {
        percentile(&self.totals(now_ms, span), 95)
    }

    /// The `n` slowest labels by worst total, with how many times each ran in the window.
    #[cfg(any(test, feature = "test-support"))]
    pub fn slowest(&self, n: usize) -> Vec<Slow> {
        top_labels(self.ops.iter(), n)
    }

    fn ops(&self) -> impl Iterator<Item = &Op> {
        self.ops.iter()
    }
}

/// Nearest-rank percentile of an ascending list (0 when empty).
pub fn percentile(sorted: &[u64], pct: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (pct * sorted.len()).div_ceil(100).clamp(1, sorted.len());
    sorted[rank - 1]
}

/// Groups ops by label: worst total and count, slowest first.
pub fn top_labels<'a>(ops: impl Iterator<Item = &'a Op>, n: usize) -> Vec<Slow> {
    let mut by: Vec<Slow> = Vec::new();
    for o in ops {
        match by.iter_mut().find(|s| s.what == o.what) {
            Some(s) => {
                s.max_ms = s.max_ms.max(o.total());
                s.count += 1;
            }
            None => by.push(Slow {
                what: o.what.clone(),
                max_ms: o.total(),
                count: 1,
            }),
        }
    }
    by.sort_by(|a, b| b.max_ms.cmp(&a.max_ms).then_with(|| a.what.cmp(&b.what)));
    by.truncate(n);
    by
}

/// The indicator's memory: on/off and since when latency has been calm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hysteresis {
    pub on: bool,
    pub calm_since_ms: Option<u64>,
}

/// The pure decision. `p95_ms` is over the recent window, `oldest_wait_ms` the longest wait of a job
/// still queued. Hot turns it on at once; it goes off only after `QUIET` of p95 under `CLEAR_BELOW`.
pub fn decide(h: Hysteresis, now_ms: u64, p95_ms: u64, oldest_wait_ms: u64) -> Hysteresis {
    let hot = p95_ms > P95_ON.as_millis() as u64 || oldest_wait_ms > STUCK_QUEUE.as_millis() as u64;
    if hot {
        return Hysteresis {
            on: true,
            calm_since_ms: None,
        };
    }
    if !h.on {
        return Hysteresis::default();
    }
    let calm =
        p95_ms < CLEAR_BELOW.as_millis() as u64 && oldest_wait_ms < STUCK_QUEUE.as_millis() as u64;
    if !calm {
        return Hysteresis {
            on: true,
            calm_since_ms: None,
        };
    }
    let since = h.calm_since_ms.unwrap_or(now_ms);
    if now_ms.saturating_sub(since) >= QUIET.as_millis() as u64 {
        Hysteresis::default()
    } else {
        Hysteresis {
            on: true,
            calm_since_ms: Some(since),
        }
    }
}

#[derive(Default)]
struct Stats {
    windows: [Window; 3],
    /// When each job still in the io thread's / reader's queue was sent (index 0 / 1).
    pending: [VecDeque<Instant>; 2],
    hyst: Hysteresis,
}

static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);
static STATS: LazyLock<Mutex<Stats>> = LazyLock::new(Mutex::default);

fn stats() -> MutexGuard<'static, Stats> {
    STATS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn now_ms() -> u64 {
    EPOCH.elapsed().as_millis() as u64
}

fn index(thread: &str) -> usize {
    THREADS.iter().position(|t| *t == thread).unwrap_or(2)
}

/// A job went into the writer's (`reader` false) or reader's queue.
pub fn enqueued(reader: bool) {
    stats().pending[usize::from(reader)].push_back(Instant::now());
}

/// A queued job left the queue (started, or was coalesced away); returns when it was sent.
pub fn dequeued(reader: bool) -> Option<Instant> {
    stats().pending[usize::from(reader)].pop_front()
}

/// What a job reports about itself for its span.
#[derive(Default)]
pub struct Extra {
    pub rows: Option<u64>,
    pub bytes: Option<u64>,
}

/// Runs `f` inside a `db_op` span, records it in the rolling window and logs it (WARN when queue + run
/// pass `SLOW_OP`, else DEBUG). `queued` is when it was sent (for a sync call, when it started waiting
/// for the lock).
pub fn run<R>(
    thread: &'static str,
    what: &str,
    queued: Instant,
    f: impl FnOnce(&mut Extra) -> R,
) -> R {
    let started = Instant::now();
    let queue_ms = started.duration_since(queued).as_millis() as u64;
    let span = tracing::debug_span!(
        "db_op",
        what,
        thread,
        queue_ms,
        run_ms = tracing::field::Empty,
        rows = tracing::field::Empty,
        bytes = tracing::field::Empty
    );
    let guard = span.enter();
    let mut extra = Extra::default();
    let r = f(&mut extra);
    let run_ms = started.elapsed().as_millis() as u64;
    span.record("run_ms", run_ms);
    if let Some(n) = extra.rows {
        span.record("rows", n);
    }
    if let Some(n) = extra.bytes {
        span.record("bytes", n);
    }
    if queue_ms + run_ms > SLOW_OP.as_millis() as u64 {
        tracing::warn!(
            what,
            thread,
            queue_ms,
            run_ms,
            rows = extra.rows,
            bytes = extra.bytes,
            "slow database op"
        );
    } else {
        tracing::debug!(
            what,
            thread,
            queue_ms,
            run_ms,
            rows = extra.rows,
            bytes = extra.bytes,
            "database op"
        );
    }
    drop(guard);
    stats().windows[index(thread)].push(Op {
        what: what.to_string(),
        queue_ms,
        run_ms,
        at_ms: now_ms(),
    });
    r
}

/// Re-evaluates the indicator from memory only; true while it shows. Call from the main thread.
pub fn slow_io() -> bool {
    let (now, mut s) = (now_ms(), stats());
    let p95 = s
        .windows
        .iter()
        .map(|w| w.p95(now, RECENT))
        .max()
        .unwrap_or(0);
    let wait = s
        .pending
        .iter()
        .filter_map(|q| q.front())
        .map(|t| t.elapsed().as_millis() as u64)
        .max()
        .unwrap_or(0);
    let was = s.hyst.on;
    s.hyst = decide(s.hyst, now, p95, wait);
    if s.hyst.on != was {
        let p50 = s
            .windows
            .iter()
            .map(|w| w.p50(now, RECENT))
            .max()
            .unwrap_or(0);
        tracing::warn!(
            on = s.hyst.on,
            p50_ms = p50,
            p95_ms = p95,
            oldest_wait_ms = wait,
            "slow I/O indicator changed"
        );
    }
    s.hyst.on
}

/// The slowest labels over every thread's window, for the popover.
pub fn slowest(n: usize) -> Vec<Slow> {
    let s = stats();
    top_labels(s.windows.iter().flat_map(Window::ops), n)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1000;

    #[test]
    fn hysteresis_on_above_threshold_off_only_after_the_quiet_period() {
        let mut h = Hysteresis::default();
        h = decide(h, 0, 1900, 0);
        assert!(!h.on, "under 2 s p95 stays off");
        h = decide(h, S, 2100, 0);
        assert!(h.on);
        // Between 1 s and 2 s: still on, and the quiet clock does not run.
        h = decide(h, 2 * S, 1500, 0);
        assert!(h.on && h.calm_since_ms.is_none());
        h = decide(h, 3 * S, 400, 0);
        assert!(h.on && h.calm_since_ms == Some(3 * S));
        h = decide(h, 32 * S, 400, 0);
        assert!(h.on, "29 s of calm is not enough");
        h = decide(h, 33 * S, 400, 0);
        assert!(!h.on, "30 s of calm clears it");
        // A relapse during the quiet period restarts it.
        let mut h = decide(Hysteresis::default(), 0, 3000, 0);
        h = decide(h, S, 100, 0);
        h = decide(h, 20 * S, 2500, 0);
        h = decide(h, 21 * S, 100, 0);
        h = decide(h, 50 * S, 100, 0);
        assert!(h.on);
    }

    #[test]
    fn a_job_queued_over_5s_turns_it_on_and_blocks_clearing() {
        let h = decide(Hysteresis::default(), 0, 10, 5001);
        assert!(h.on);
        let h = decide(h, 60 * S, 10, 5001);
        assert!(h.on && h.calm_since_ms.is_none());
    }

    fn op(what: &str, total: u64, at_ms: u64) -> Op {
        Op {
            what: what.into(),
            queue_ms: total / 2,
            run_ms: total - total / 2,
            at_ms,
        }
    }

    #[test]
    fn the_window_keeps_p95_and_the_top_labels() {
        let mut w = Window::default();
        for i in 1..=100 {
            w.push(op("fast", i, 1000));
        }
        w.push(op("slow", 5000, 1000));
        w.push(op("slow", 3000, 1000));
        assert_eq!(w.p95(1000, RECENT), 97);
        assert_eq!(w.p50(1000, RECENT), 51);
        let top = w.slowest(2);
        assert_eq!(
            top[0],
            Slow {
                what: "slow".into(),
                max_ms: 5000,
                count: 2
            }
        );
        assert_eq!(
            top[1],
            Slow {
                what: "fast".into(),
                max_ms: 100,
                count: 100
            }
        );
        // Old ops fall out of the p95 span.
        assert_eq!(w.p95(1000 + 40 * S, RECENT), 0);
    }

    #[test]
    fn the_window_is_bounded() {
        let mut w = Window::default();
        for i in 0..(WINDOW_OPS as u64 + 50) {
            w.push(op("x", i, 0));
        }
        assert_eq!(w.ops.len(), WINDOW_OPS);
        assert_eq!(w.ops.front().map(Op::total), Some(50));
    }
}
