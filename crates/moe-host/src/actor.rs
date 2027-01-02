//! The Host's own thread and its mailbox (card #502, ADR 0055 stage (a), ADR 0061).
//!
//! `Host` no longer lives in the shell's entity: [`HostActor::start`] moves it onto a thread of its own, and the shell holds a
//! [`HostHandle`]. Every call of the shell's door is one message in the mailbox, run one at a time with `&mut Host`, so the
//! generation guards (ADR 0031/0033) and the lease check-and-set stay atomic without a lock.
//!
//! Two rules keep the UI from freezing (card #502, conditions of the orchestrator):
//! 1. **Nothing the render reads waits for the mailbox.** The actor publishes a [`Snapshot`] (the sessions, the selection) after every
//!    message that may change them; the shell reads the last one. [`blocking_calls`] counts the waits so a test can hold a render to zero.
//! 2. **The shell never waits for the mailbox** (card #545). It posts ([`HostHandle::post_named`]), awaits a future ([`HostHandle::call_async`]) or reads the
//!    snapshot; the blocking `call`/`read` are gone from the handle, so a slow Host delays an answer and never drops the UI. What blocks is
//!    for tests only ([`HostHandle::test_call`], [`HostHandle::test_read`]): it gives up on a message the actor has not started within
//!    [`QUEUE_BUDGET`] (the closure is then cancelled, it never runs).
//!
//! There is no `unsafe` here (a test source check holds it): a message is owned and `'static`, never a borrow of the sender's stack.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::host::Host;
use crate::session::Session;

/// How long a caller lets a message wait in the mailbox before it gives up on it.
pub const QUEUE_BUDGET: Duration = Duration::from_secs(5);
/// The budget [`HostActor::start`] gives a new actor, in milliseconds. A test harness that runs many headless windows at once (and gates that
/// share the machine with other builds) raises it: a starved thread is not a stuck actor, and a call that gives up there makes the test panic
/// with "the host actor is unavailable". The product keeps [`QUEUE_BUDGET`].
pub static START_BUDGET_MS: AtomicU64 = AtomicU64::new(QUEUE_BUDGET.as_millis() as u64);
/// A call slower than this is logged (one frame at 60 Hz).
pub const SLOW_CALL: Duration = Duration::from_millis(16);

/// The most often posted messages publish a snapshot (card MOE-1253): one costs a copy of every session, and a working agent posts hundreds a second.
const PUBLISH_EVERY: Duration = Duration::from_millis(50);

static BLOCKING_CALLS: AtomicU64 = AtomicU64::new(0);
static SLOW_CALLS: AtomicU64 = AtomicU64::new(0);
static MAX_WAIT_US: AtomicU64 = AtomicU64::new(0);
static MAX_QUEUE: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// Waits made by THIS thread: [`blocking_calls`] reads it, so tests running in parallel never move each other's count.
    static THREAD_WAITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static IN_RENDER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// True on the actor's own thread: a call that waits from there would wait for itself, forever.
    static ON_ACTOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Tests turn this on: a wait inside a frame then panics at the call, naming the method, in whichever test drew the frame.
pub static PANIC_ON_RENDER_WAIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static RENDER_WAITS: AtomicU64 = AtomicU64::new(0);

/// Marks the current thread as drawing a frame until the guard drops: a call that waits for the mailbox meanwhile is counted
/// by [`render_waits`] and logged, because a render must read the published snapshot, never wait (card #502).
pub fn render_scope() -> RenderScope {
    RenderScope(IN_RENDER.with(|r| r.replace(true)))
}

pub struct RenderScope(bool);

impl Drop for RenderScope {
    fn drop(&mut self) {
        IN_RENDER.with(|r| r.set(self.0));
    }
}

static RENDER_WAIT_NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// The names of the calls that waited inside a frame, for the failure message of the test that holds [`render_waits`] to 0.
pub fn render_wait_names() -> Vec<&'static str> {
    let mut v = RENDER_WAIT_NAMES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    v.sort_unstable();
    v.dedup();
    v
}

/// Calls that waited for the actor while a frame was being drawn. Must stay 0.
pub fn render_waits() -> u64 {
    RENDER_WAITS.load(Ordering::Relaxed)
}

/// How many calls the CURRENT thread has made that waited for the actor. A render must not change it. Per thread, so a parallel
/// test's calls never show up here (the process-wide total is in [`take_stats`]).
pub fn blocking_calls() -> u64 {
    THREAD_WAITS.with(std::cell::Cell::get)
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

/// What the shell reads without asking the actor: copies the actor published after its last change. The transcripts share their
/// blocks (ADR 0060) and the card caches are `Arc`s, so a publish copies pointers and a few small maps, not the conversation.
pub struct Snapshot {
    pub sessions: Vec<Arc<Session>>,
    pub current: Option<u64>,
    /// The Hub's session and how much of it the person saw (ADR 0198).
    pub hub: Option<(u64, usize)>,
    /// The last `set_current` the actor ran (card #510): the shell shows its own pick until a snapshot carries this token.
    pub current_token: u64,
    pub cards_by_id: Arc<std::collections::HashMap<i64, moe_db::Card>>,
    pub cards_sorted: Arc<Vec<moe_db::Card>>,
    pub personas_by_card: Arc<std::collections::HashMap<i64, crate::orchestra::personas::PersonaView>>,
    pub card_flags: Arc<std::collections::HashMap<i64, (bool, bool)>>,
    pub integrating: Option<i64>,
    /// The cards of the running batch not settled yet (card #971); empty for a lone integrate.
    pub integrating_batch: Vec<i64>,
    pub keep_awake_hold: Option<usize>,
    pub sleeps: moe_core::sleep::Sleeps,
    pub profile_limits: std::collections::HashMap<(moe_acp::AgentKind, Option<String>), crate::limits::PlanLimits>,
    pub project_names: std::collections::BTreeMap<String, String>,
    pub sidebar_layout: moe_core::sidebar_layout::SidebarLayout,
    pub custom_icons: std::collections::BTreeMap<String, String>,
    pub project_icons: std::collections::HashMap<std::path::PathBuf, Option<std::path::PathBuf>>,
    pub worktrees: std::collections::HashMap<std::path::PathBuf, Vec<crate::projects::Worktree>>,
    /// The setting `thinking_display` (card #514): the window shows it, the next connect uses it.
    pub thinking_display: String,
    /// The model lists found for each engine (card #514); the picker reads them through [`Snapshot::models_for`].
    pub discovered_models: std::collections::HashMap<moe_acp::AgentKind, Vec<crate::session::ModelOpt>>,
    /// What the plugins show and what they add to every agent (card #514): the Host owns it, the views read panels and bands from it.
    pub plugin_shared: Arc<Mutex<moe_plugins::Shared>>,
    /// What the shell's mirror copies (card #509): the project folders, the permission rules, the agent accounts and two modes.
    pub projects: Vec<std::path::PathBuf>,
    pub perm_rules: Vec<moe_core::permrules::PermRule>,
    pub agent_profiles: Vec<crate::accounts::AgentProfile>,
    /// Every bot the "@" popup and Settings list: the built-in ones first (card #616).
    pub bots: Vec<crate::bots::Bot>,
    pub keep_awake_mode: crate::keep_awake::KeepAwakeMode,
    pub limit_mode: moe_core::sleep::LimitMode,
    /// The setting `auto_continue` (card #538): the settings window shows it.
    pub auto_continue: bool,
    /// The council decisions per project (card #538): the autopilot dialog lists them.
    pub council_cache: Arc<std::collections::HashMap<String, Vec<moe_db::CouncilDecision>>>,
}

impl moe_proto::SessionsRead for Snapshot {
    fn get(&self, id: u64) -> Option<&dyn moe_proto::SessionRead> {
        self.sessions.iter().find(|s| s.id == id).map(|s| &**s as &dyn moe_proto::SessionRead)
    }
    fn by_key(&self, key: &str) -> Option<&dyn moe_proto::SessionRead> {
        self.sessions.iter().find(|s| s.key == key).map(|s| &**s as &dyn moe_proto::SessionRead)
    }
    fn all(&self) -> Box<dyn Iterator<Item = &dyn moe_proto::SessionRead> + '_> {
        Box::new(self.sessions.iter().map(|s| &**s as &dyn moe_proto::SessionRead))
    }
}

impl Snapshot {
    fn of(h: &Host) -> Self {
        Self {
            sessions: h.sessions.iter().map(crate::kept::Kept::published).collect(),
            current: h.current,
            hub: h.hub_id().map(|id| (id, h.hub_seen)),
            current_token: h.current_token,
            cards_by_id: h.cards_by_id.clone(),
            cards_sorted: h.cards_sorted.clone(),
            personas_by_card: h.personas_by_card.clone(),
            card_flags: h.card_flags.clone(),
            integrating: h.integrating,
            integrating_batch: h.batch.as_ref().map_or_default(|b| b.pending.clone()),
            keep_awake_hold: h.keep_awake.is_some().then_some(h.keep_awake_count),
            sleeps: h.sleeps.clone(),
            profile_limits: h.profile_limits.clone(),
            project_names: h.project_names.clone(),
            sidebar_layout: h.sidebar_layout.clone(),
            custom_icons: h.custom_icons.clone(),
            project_icons: h.project_icons.clone(),
            worktrees: h.worktrees.clone(),
            thinking_display: h.thinking_display.clone(),
            discovered_models: h.discovered_models.clone(),
            plugin_shared: h.plugins.shared.clone(),
            projects: h.projects.clone(),
            perm_rules: h.perm_rules.clone(),
            agent_profiles: h.agent_profiles.clone(),
            bots: h.all_bots(),
            keep_awake_mode: h.keep_awake_mode,
            limit_mode: h.limit_mode,
            auto_continue: h.auto_continue,
            council_cache: h.council_cache.clone(),
        }
    }

    pub fn session(&self, id: u64) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id).map(|s| &**s)
    }

    /// The project's coordinator session (`Host::coordinator`).
    pub fn coordinator(&self, project: &std::path::Path) -> Option<u64> {
        self.sessions.iter().find(|s| s.role == "coordinator" && s.cwd == project && !s.archived).map(|s| s.id)
    }

    /// The project a session works for: its card's project (from the cards cache), else its folder. `Host::project_of` also asks the
    /// database for a card the cache lacks; a frame must not, so this one never does.
    pub fn project_of(&self, sid: u64) -> Option<std::path::PathBuf> {
        let s = self.session(sid)?;
        match s.card_id.and_then(|id| self.cards_by_id.get(&id)) {
            Some(c) => Some(std::path::PathBuf::from(&c.project)),
            None => Some(crate::projects::project_of_copy(&self.projects, &s.cwd).unwrap_or(&s.cwd).clone()),
        }
    }

    /// `Host::project_name`.
    pub fn project_name(&self, project: &std::path::Path) -> String {
        self.project_names.get(&project.display().to_string()).cloned().unwrap_or_else(|| project.file_name().map_or_else(|| project.display().to_string(), |n| n.to_string_lossy().into_owned()))
    }

    /// `Host::project_icon_file`.
    pub fn project_icon_file(&self, project: &std::path::Path) -> Option<std::path::PathBuf> {
        self.custom_icons.get(&project.display().to_string()).map(std::path::PathBuf::from).filter(|p| p.is_file()).or_else(|| self.project_icons.get(project).cloned().flatten())
    }

    /// `Host::sleep_until_of`, for session `sid`.
    pub fn sleep_until(&self, sid: u64) -> Option<i64> {
        self.session(sid).and_then(|s| self.sleeps.until(&moe_core::sleep::key(s.agent.code(), s.profile_id.as_deref())))
    }

    /// `Host::limits_for`.
    pub fn limits_for(&self, agent: moe_acp::AgentKind, profile_id: Option<&str>) -> Option<&crate::limits::PlanLimits> {
        crate::board::pick_limits(&self.profile_limits, agent, profile_id)
    }

    /// Best known model list for `agent`: the discovered ones first, then a live session's, the built-in list last (was the shell's `models_for`).
    pub fn models_for(&self, agent: moe_acp::AgentKind) -> Vec<crate::session::ModelOpt> {
        if let Some(m) = self.discovered_models.get(&agent)
            && !crate::session::is_placeholder_models(m)
        {
            return m.clone();
        }
        self.session_models(agent).unwrap_or_else(|| crate::session::default_models(agent))
    }

    /// The models of the first live session of `agent` that has a real list.
    pub fn session_models(
        &self,
        agent: moe_acp::AgentKind,
    ) -> Option<Vec<crate::session::ModelOpt>> {
        self.sessions
            .iter()
            .find(|s| s.agent == agent && !crate::session::is_placeholder_models(&s.models))
            .map(|s| s.models.to_vec())
    }
}

type Job = Box<dyn FnOnce(&mut Host) + Send + 'static>;

enum Msg {
    Run { job: Job, publish: bool, hook: bool },
    /// Registers the function the actor runs after every message (the in-process hub's service, card #502).
    Hook(Box<dyn FnMut(&mut Host) + Send>),
    /// Runs only the hook: somebody queued work for it outside the mailbox (a client sent a command).
    Wake,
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
    budget: Duration,
    tx: Sender<Msg>,
    publisher: Publisher,
    queued: Arc<AtomicU64>,
    ids: Arc<AtomicU64>,
}

type Notifier = Arc<dyn Fn() + Send + Sync>;

/// Where the actor puts the snapshot, counts the versions and tells the shell a new one is there (card #505).
#[derive(Clone)]
struct Publisher {
    snapshot: Arc<RwLock<Arc<Snapshot>>>,
    version: Arc<AtomicU64>,
    notifier: Arc<Mutex<Option<Notifier>>>,
}

impl Publisher {
    /// Stores a fresh snapshot of `h` and bumps the version.
    fn store(&self, h: &Host) {
        *self.snapshot.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::new(Snapshot::of(h));
        self.version.fetch_add(1, Ordering::Release);
    }

    /// Wakes the shell, if it asked to be woken: it re-reads the snapshot on its own thread.
    fn notify(&self) {
        let n = self.notifier.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        if let Some(n) = n {
            n();
        }
    }
}

/// Owns the thread. Dropping it stops the actor after the messages already queued (the Host drops there, on its own thread).
pub struct HostActor {
    handle: HostHandle,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl HostActor {
    /// Moves `host` onto its own thread. The first snapshot is published before this returns.
    pub fn start(host: Host) -> Self {
        Self::start_with_budget(host, Duration::from_millis(START_BUDGET_MS.load(Ordering::Relaxed)))
    }

    /// [`Self::start`] with another queue budget (the tests shorten it).
    pub fn start_with_budget(host: Host, budget: Duration) -> Self {
        let (tx, rx) = channel::<Msg>();
        let ids = host.next_id.clone();
        let publisher = Publisher { snapshot: Arc::new(RwLock::new(Arc::new(Snapshot::of(&host)))), version: Arc::new(AtomicU64::new(0)), notifier: Arc::default() };
        let queued = Arc::new(AtomicU64::new(0));
        let (snap, q) = (publisher.clone(), queued.clone());
        let me = HostHandle { budget, tx: tx.clone(), publisher: publisher.clone(), queued: queued.clone(), ids: ids.clone() };
        let thread = std::thread::Builder::new()
            .name("moe-host-actor".into())
            .spawn(move || {
                ON_ACTOR.with(|a| a.set(true));
                let mut host = host;
                host.mailbox = Some(me);
                let mut hook: Option<Box<dyn FnMut(&mut Host) + Send>> = None;
                // When posted changes were last published, and whether some wait for their turn.
                let (mut last, mut dirty) = (None::<Instant>, false);
                let left = |last: Option<Instant>| last.map_or(Duration::ZERO, |at| PUBLISH_EVERY.saturating_sub(at.elapsed()));
                loop {
                    let next = if dirty { rx.recv_timeout(left(last)) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
                    let msg = match next {
                        Ok(msg) => msg,
                        Err(RecvTimeoutError::Timeout) => {
                            host.hub_sync();
                            snap.store(&host);
                            snap.notify();
                            (last, dirty) = (Some(Instant::now()), false);
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    q.fetch_sub(1, Ordering::Relaxed);
                    match msg {
                        Msg::Stop => break,
                        Msg::Hook(f) => hook = Some(f),
                        Msg::Wake => {
                            if let Some(h) = hook.as_mut() {
                                h(&mut host);
                            }
                        }
                        Msg::Run { job, publish, hook: run_hook } => {
                            // Whoever waits for this one may read the snapshot next: what was posted before it is there.
                            if dirty && !publish {
                                host.hub_sync();
                            snap.store(&host);
                                snap.notify();
                                (last, dirty) = (Some(Instant::now()), false);
                            }
                            // A posted message nobody waits for: a panic in it must not end the actor.
                            if catch_unwind(AssertUnwindSafe(|| job(&mut host))).is_err() {
                                tracing::error!("a posted host message panicked; the actor goes on");
                            }
                            dirty |= publish;
                            if dirty && left(last).is_zero() {
                                host.hub_sync();
                            snap.store(&host);
                                snap.notify();
                                (last, dirty) = (Some(Instant::now()), false);
                            }
                            if run_hook && let Some(h) = hook.as_mut() {
                                h(&mut host);
                            }
                        }
                    }
                }
                if dirty {
                    host.hub_sync();
                            snap.store(&host);
                    snap.notify();
                }
                tracing::debug!("host actor stopped");
            })
            .map_err(|e| tracing::error!(error = %e, "host actor thread did not start"))
            .ok();
        Self { handle: HostHandle { budget, tx, publisher, queued, ids }, thread }
    }

    pub fn handle(&self) -> HostHandle {
        self.handle.clone()
    }
}

impl Drop for HostActor {
    fn drop(&mut self) {
        self.handle.queued.fetch_add(1, Ordering::Relaxed);
        self.handle.tx.send(Msg::Stop).ok();
        if let Some(t) = self.thread.take() {
            t.join().ok();
        }
    }
}

impl HostHandle {
    /// A session id no other session has, without waiting for the actor (card #538): the shell shows the new session at once and the
    /// Host inserts it with this id (`Host::insert_session_with`) in order with every other message.
    pub fn reserve_session_id(&self) -> u64 {
        self.ids.fetch_add(1, Ordering::Relaxed)
    }

    /// The sessions as the actor last published them. Never waits: this is what a render reads.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.publisher.snapshot.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// For tests that take a session out of the Host for a while: runs `f` without publishing the sessions and without the hub
    /// service, so followers never see the gap. Tests only.
    #[doc(hidden)]
    pub fn test_call_quiet<R: Send + 'static>(&self, name: &'static str, f: impl FnOnce(&mut Host) -> R + Send + 'static) -> Option<R> {
        self.send_and_wait(name, false, false, f)
    }

    /// Tests only: runs `f` on the actor and waits for its answer, the sessions republished after it. The shell has no such wait (card #545).
    #[doc(hidden)]
    pub fn test_call<R: Send + 'static>(&self, name: &'static str, f: impl FnOnce(&mut Host) -> R + Send + 'static) -> Option<R> {
        self.send_and_wait(name, true, true, f)
    }

    /// Tests only: [`Self::read`] for a test that waits for the mailbox to drain (the barrier of `settle` and `served`). Not for the shell.
    #[doc(hidden)]
    pub fn test_read<R: Send + 'static>(&self, name: &'static str, f: impl FnOnce(&Host) -> R + Send + 'static) -> Option<R> {
        self.send_and_wait(name, false, true, move |h| f(h))
    }

    /// Registers `f` to run on the actor after every message and every [`Self::wake`].
    pub fn set_hook(&self, f: impl FnMut(&mut Host) + Send + 'static) {
        self.queued.fetch_add(1, Ordering::Relaxed);
        self.tx.send(Msg::Hook(Box::new(f))).ok();
    }

    /// Asks the actor to run its hook now. Never waits.
    pub fn wake(&self) {
        self.queued.fetch_add(1, Ordering::Relaxed);
        if self.tx.send(Msg::Wake).is_err() {
            self.queued.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// [`Self::post`] with the name of the door method, for the log when the message panics.
    pub fn post_named(&self, name: &'static str, f: impl FnOnce(&mut Host) + Send + 'static) {
        self.post(move |h| {
            if catch_unwind(AssertUnwindSafe(|| f(h))).is_err() {
                tracing::error!(name, "a posted host message panicked");
            }
        });
    }

    /// Runs `f` on the actor without waiting. The sessions are republished after it.
    pub fn post(&self, f: impl FnOnce(&mut Host) + Send + 'static) {
        self.queued.fetch_add(1, Ordering::Relaxed);
        if self.tx.send(Msg::Run { job: Box::new(f), publish: true, hook: true }).is_err() {
            self.queued.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// How many snapshots the actor has published. A shell that missed a wake-up (or got them out of order) compares it with the
    /// version of the snapshot it holds and re-reads: the snapshot is the truth, the wake-up is only a hint (card #505).
    pub fn version(&self) -> u64 {
        self.publisher.version.load(Ordering::Acquire)
    }

    /// Registers what runs (on the actor's thread, so keep it tiny and never wait in it) after a posted message published a snapshot.
    pub fn set_notifier(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.publisher.notifier.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(f));
    }

    /// Like [`Self::call`] but with an owned message and no wait: the answer is a future the shell awaits inside a `cx.spawn`, the way a
    /// remote client awaits the typed `Response`. The snapshot is republished before the answer is sent. `None` when the actor is gone.
    pub fn call_async<R: Send + 'static, F: FnOnce(&mut Host) -> R + Send + 'static>(&self, name: &'static str, f: F) -> impl std::future::Future<Output = Option<R>> + Send + 'static + use<R, F> {
        let (tx, rx) = futures::channel::oneshot::channel();
        let publisher = self.publisher.clone();
        let sent = self.queued.fetch_add(1, Ordering::Relaxed) + 1;
        MAX_QUEUE.fetch_max(sent, Ordering::Relaxed);
        let job = move |h: &mut Host| {
            let r = f(h);
            publisher.store(h);
            tx.send(r).ok();
            publisher.notify();
        };
        if self.tx.send(Msg::Run { job: Box::new(job), publish: false, hook: true }).is_err() {
            self.queued.fetch_sub(1, Ordering::Relaxed);
            tracing::error!(name, "host actor is gone; async call dropped");
        }
        async move { rx.await.ok() }
    }

    fn send_and_wait<R: Send + 'static>(&self, name: &'static str, publish: bool, hook_after: bool, f: impl FnOnce(&mut Host) -> R + Send + 'static) -> Option<R> {
        if ON_ACTOR.with(std::cell::Cell::get) {
            tracing::error!(name, "a host call waited from the actor's own thread: it would wait for itself; refused");
            debug_assert!(false, "host call `{name}` made from the actor's own thread would deadlock");
            return None;
        }
        BLOCKING_CALLS.fetch_add(1, Ordering::Relaxed);
        THREAD_WAITS.with(|c| c.set(c.get() + 1));
        if IN_RENDER.with(std::cell::Cell::get) {
            RENDER_WAITS.fetch_add(1, Ordering::Relaxed);
            let mut names = RENDER_WAIT_NAMES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !names.contains(&name) {
                names.push(name);
            }
            tracing::error!(name, "a host call waited for the mailbox inside a render");
            assert!(!PANIC_ON_RENDER_WAIT.load(Ordering::Relaxed), "host call `{name}` waited for the mailbox inside a render: read the snapshot or a mirror");
        }
        let started = Instant::now();
        let slot = Arc::new(Slot { state: Mutex::new(State::Pending), cv: Condvar::new() });
        let guard = DropGuard(slot.clone());
        let s = slot.clone();
        let publisher = self.publisher.clone();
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
            // Published before the caller is woken: it reads the snapshot as soon as it has its answer.
            if publish {
                publisher.store(h);
            }
            let mut g = s.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            *g = match r {
                Ok(v) => State::Done(v),
                Err(p) => State::Panicked(p),
            };
            s.cv.notify_all();
        };
        let depth = self.queued.fetch_add(1, Ordering::Relaxed) + 1;
        MAX_QUEUE.fetch_max(depth, Ordering::Relaxed);
        if self.tx.send(Msg::Run { job: Box::new(job), publish: false, hook: hook_after }).is_err() {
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
                    let left = self.budget.saturating_sub(started.elapsed());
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

