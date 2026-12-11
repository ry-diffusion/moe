//! The Host's own thread and its mailbox (card #502, ADR 0055 stage (a), ADR 0061).
//!
//! `Host` no longer lives in the shell's entity: [`HostActor::start`] moves it onto a thread of its own, and the shell holds a
//! [`HostHandle`]. Every call of the shell's door is one message in the mailbox, run one at a time with `&mut Host`, so the
//! generation guards (ADR 0031/0033) and the lease check-and-set stay atomic without a lock.
//!
//! Two rules keep the UI from freezing (card #502, conditions of the orchestrator):
//! 1. **Nothing the render reads waits for the mailbox.** The actor publishes a [`Snapshot`] (the sessions, the selection) after every
//!    message that may change them; the shell reads the last one. [`blocking_calls`] counts the waits so a test can hold a render to zero.
//! 2. **A wait happens only in a handler, bounded.** [`HostHandle::call`] gives up on a message the actor has not started within
//!    [`QUEUE_BUDGET`] (the closure is then cancelled, it never runs) and warns when a call takes longer than 16 ms. Once the actor has
//!    started the message the caller waits for it: the actor never does slow I/O inside a message (git, network and cargo stay off-thread).
//!
//! The one `unsafe` block (see `erase`) lets a message borrow from the caller's stack, which keeps the door's signatures as they are
//! (`&str`, `&Card`, `&[..]`): the caller does not return before the message ran, was cancelled before it started, or was dropped
//! unrun, so the borrow never outlives its owner.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::host::Host;
use crate::session::Session;

/// How long a caller lets a message wait in the mailbox before it gives up on it.
pub const QUEUE_BUDGET: Duration = Duration::from_secs(5);
/// A call slower than this is logged (one frame at 60 Hz).
pub const SLOW_CALL: Duration = Duration::from_millis(16);

static BLOCKING_CALLS: AtomicU64 = AtomicU64::new(0);
static SLOW_CALLS: AtomicU64 = AtomicU64::new(0);
static MAX_WAIT_US: AtomicU64 = AtomicU64::new(0);
static MAX_QUEUE: AtomicU64 = AtomicU64::new(0);

/// How many calls have waited for the actor since the process started. A render must not change it.
pub fn blocking_calls() -> u64 {
    BLOCKING_CALLS.load(Ordering::Relaxed)
}

/// The mailbox's latency and depth since the last [`take_stats`], for the measurements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MailboxStats {
    pub calls: u64,
    pub slow: u64,
    pub max_wait_us: u64,
    pub max_queue: u64,
}

pub fn take_stats() -> MailboxStats {
    MailboxStats { calls: BLOCKING_CALLS.swap(0, Ordering::Relaxed), slow: SLOW_CALLS.swap(0, Ordering::Relaxed), max_wait_us: MAX_WAIT_US.swap(0, Ordering::Relaxed), max_queue: MAX_QUEUE.swap(0, Ordering::Relaxed) }
}

/// What the shell reads of the sessions without asking the actor: copies the actor published (the transcripts share their blocks).
#[derive(Default)]
pub struct Snapshot {
    pub sessions: Vec<Session>,
    pub current: Option<u64>,
}

impl moe_proto::SessionsRead for Snapshot {
    fn get(&self, id: u64) -> Option<&dyn moe_proto::SessionRead> {
        self.sessions.iter().find(|s| s.id == id).map(|s| s as &dyn moe_proto::SessionRead)
    }
    fn by_key(&self, key: &str) -> Option<&dyn moe_proto::SessionRead> {
        self.sessions.iter().find(|s| s.key == key).map(|s| s as &dyn moe_proto::SessionRead)
    }
    fn all(&self) -> Box<dyn Iterator<Item = &dyn moe_proto::SessionRead> + '_> {
        Box::new(self.sessions.iter().map(|s| s as &dyn moe_proto::SessionRead))
    }
}

impl Snapshot {
    fn of(h: &Host) -> Self {
        Self { sessions: h.sessions.iter().map(Session::read_copy).collect(), current: h.current }
    }
    pub fn session(&self, id: u64) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }
}

type Job = Box<dyn FnOnce(&mut Host) + Send + 'static>;

enum Msg {
    Run { job: Job, publish: bool },
    Stop,
}

enum State<R> {
    Pending,
    Running,
    Done(R),
    Panicked(Box<dyn Any + Send>),
    Cancelled,
    Dropped,
}

struct Slot<R> {
    state: Mutex<State<R>>,
    cv: Condvar,
}

/// Wakes the caller when the actor drops a message it never ran (the thread ended).
struct DropGuard<R>(Arc<Slot<R>>);

impl<R> Drop for DropGuard<R> {
    fn drop(&mut self) {
        let mut g = self.0.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if matches!(*g, State::Pending) {
            *g = State::Dropped;
            self.0.cv.notify_all();
        }
    }
}

/// The shell's end of the mailbox. Cheap to clone; every clone talks to the same actor.
#[derive(Clone)]
pub struct HostHandle {
    tx: Sender<Msg>,
    snapshot: Arc<RwLock<Arc<Snapshot>>>,
    queued: Arc<AtomicU64>,
}

/// Owns the thread. Dropping it stops the actor after the messages already queued (the Host drops there, on its own thread).
pub struct HostActor {
    handle: HostHandle,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl HostActor {
    /// Moves `host` onto its own thread. The first snapshot is published before this returns.
    pub fn start(host: Host) -> Self {
        let (tx, rx) = channel::<Msg>();
        let snapshot = Arc::new(RwLock::new(Arc::new(Snapshot::of(&host))));
        let queued = Arc::new(AtomicU64::new(0));
        let (snap, q) = (snapshot.clone(), queued.clone());
        let thread = std::thread::Builder::new()
            .name("moe-host-actor".into())
            .spawn(move || {
                let mut host = host;
                while let Ok(msg) = rx.recv() {
                    q.fetch_sub(1, Ordering::Relaxed);
                    match msg {
                        Msg::Stop => break,
                        Msg::Run { job, publish } => {
                            job(&mut host);
                            if publish {
                                let next = Arc::new(Snapshot::of(&host));
                                *snap.write().unwrap_or_else(std::sync::PoisonError::into_inner) = next;
                            }
                        }
                    }
                }
                tracing::debug!("host actor stopped");
            })
            .map_err(|e| tracing::error!(error = %e, "host actor thread did not start"))
            .ok();
        Self { handle: HostHandle { tx, snapshot, queued }, thread }
    }

    pub fn handle(&self) -> HostHandle {
        self.handle.clone()
    }
}

impl Drop for HostActor {
    fn drop(&mut self) {
        self.handle.tx.send(Msg::Stop).ok();
        if let Some(t) = self.thread.take() {
            t.join().ok();
        }
    }
}

/// Lets a message that borrows from the caller's stack travel to the actor.
///
/// SAFETY: `HostHandle::send_and_wait` is the only caller. It returns only once the slot says `Done`, `Panicked`, `Cancelled` or `Dropped`:
/// the message ran to its end, or it will never run (cancelled while pending, or dropped unrun). In the last two cases the box may still be dropped
/// later on the actor thread, which only drops the closure's captures (references and owned values); a capture whose `Drop` reads the borrowed data
/// would break this, and the door does not capture one.
#[allow(unsafe_code)]
fn erase<'a>(job: Box<dyn FnOnce(&mut Host) + Send + 'a>) -> Job {
    unsafe { std::mem::transmute::<Box<dyn FnOnce(&mut Host) + Send + 'a>, Job>(job) }
}

impl HostHandle {
    /// The sessions as the actor last published them. Never waits: this is what a render reads.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Runs `f` on the actor and waits for its answer (a handler, never a render). The sessions are republished afterwards.
    /// `None` when the message waited more than [`QUEUE_BUDGET`] before the actor took it (it never runs then) or the actor is gone.
    pub fn call<R: Send>(&self, name: &'static str, f: impl FnOnce(&mut Host) -> R + Send) -> Option<R> {
        self.send_and_wait(name, true, f)
    }

    /// Like [`Self::call`] for a message that does not change the sessions: nothing is republished.
    pub fn read<R: Send>(&self, name: &'static str, f: impl FnOnce(&Host) -> R + Send) -> Option<R> {
        self.send_and_wait(name, false, move |h| f(h))
    }

    /// Runs `f` on the actor without waiting. The sessions are republished after it.
    pub fn post(&self, f: impl FnOnce(&mut Host) + Send + 'static) {
        self.queued.fetch_add(1, Ordering::Relaxed);
        if self.tx.send(Msg::Run { job: Box::new(f), publish: true }).is_err() {
            self.queued.fetch_sub(1, Ordering::Relaxed);
        }
    }

    fn send_and_wait<R: Send>(&self, name: &'static str, publish: bool, f: impl FnOnce(&mut Host) -> R + Send) -> Option<R> {
        BLOCKING_CALLS.fetch_add(1, Ordering::Relaxed);
        let started = Instant::now();
        let slot = Arc::new(Slot { state: Mutex::new(State::Pending), cv: Condvar::new() });
        let guard = DropGuard(slot.clone());
        let s = slot.clone();
        let job = move |h: &mut Host| {
            let _guard = guard;
            {
                let mut g = s.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if !matches!(*g, State::Pending) {
                    return; // cancelled: the caller left
                }
                *g = State::Running;
            }
            let r = catch_unwind(AssertUnwindSafe(|| f(h)));
            let mut g = s.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            *g = match r {
                Ok(v) => State::Done(v),
                Err(p) => State::Panicked(p),
            };
            s.cv.notify_all();
        };
        let depth = self.queued.fetch_add(1, Ordering::Relaxed) + 1;
        MAX_QUEUE.fetch_max(depth, Ordering::Relaxed);
        if self.tx.send(Msg::Run { job: erase(Box::new(job)), publish }).is_err() {
            self.queued.fetch_sub(1, Ordering::Relaxed);
            tracing::error!(name, "host actor is gone; call dropped");
            return None;
        }
        let mut g = slot.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let out = loop {
            match std::mem::replace(&mut *g, State::Running) {
                State::Done(v) => break Some(v),
                State::Panicked(p) => {
                    drop(g);
                    resume_unwind(p)
                }
                State::Dropped => {
                    *g = State::Dropped;
                    tracing::error!(name, "host actor dropped the call");
                    break None;
                }
                State::Cancelled => unreachable!("only this thread cancels"),
                State::Pending => {
                    *g = State::Pending;
                    let left = QUEUE_BUDGET.saturating_sub(started.elapsed());
                    if left.is_zero() {
                        *g = State::Cancelled;
                        tracing::error!(name, waited_ms = started.elapsed().as_millis() as u64, "host call gave up in the mailbox; it will not run");
                        break None;
                    }
                    g = slot.cv.wait_timeout(g, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
                }
                State::Running => {
                    // The actor has it: wait for the end (it never does slow I/O in a message).
                    g = slot.cv.wait(g).unwrap_or_else(std::sync::PoisonError::into_inner);
                }
            }
        };
        drop(g);
        let took = started.elapsed();
        MAX_WAIT_US.fetch_max(u64::try_from(took.as_micros()).unwrap_or(u64::MAX), Ordering::Relaxed);
        if took > SLOW_CALL {
            SLOW_CALLS.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(name, took_ms = took.as_millis() as u64, "host call took longer than a frame");
        }
        out
    }
}
