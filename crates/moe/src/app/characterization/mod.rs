//! Characterization tests for the core extraction (ADR 0049, phase 1.1, card #343): they lock what
//! `Moe` does today, so the expand → migrate → contract steps can prove they changed nothing.
//! Where today's behaviour looks wrong, the test says so (`KNOWN-WRONG`) instead of freezing it silently.
//!
//! One headless `Moe` entity (gpui test-support) over the test binary's in-memory database
//! (`store::DB` is `Db::memory()` under `cfg(test)`; plugins and the sessions socket are off).
//! `mcp.rs` is a child of `app::mcp` (it calls the private `handle_mcp`); `send.rs` and `board.rs` are here.

mod async_actions;
mod blocking_doors;
mod board;
mod card_move;
mod derive_cache;
mod files;
mod host_reads;
mod mirror;
mod mirror_612;
mod frame_cost;
mod perf_772;
mod motion_620;
mod motion_621;
mod motion_633;
mod wrap_592;
mod last_view_625;
mod nav;
mod render_waits;
mod open_long;
mod open_fold_677;
mod plan_679;
mod send;
mod sleep;
mod host_access;
mod session_writes;
mod sessions;
mod optimistic_536;
mod optimistic_552;
mod held_host_554;
mod composer_545;
mod composer_680;
mod attach_681;
mod composer_render_680;
mod sidebar_render_683;
mod ask_682;
mod ask_render_682;
mod held_host_545;
mod create_624;
mod queued_648;
mod steer_695;
mod tabs_647;
mod group_647;
mod density_642;
mod discord_647;
mod code_hides_chat_670;
mod panels_687;
mod panels_703;
mod inspector_702;
mod design_704;
mod board_701;
mod board_697;
mod settings_684;
mod settings_698;
mod settings_815;
mod chrome_708;
mod frame_691;
mod chat_734;
mod style_756;
mod machine_749;
mod screens_740;
mod machines_917;

use gpui::{Entity, TestAppContext, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::Level;

use super::Moe;
use moe_host::session::Session;

impl Moe {
    /// Test setup only: runs `f` on the Host's thread, where the state lives (card #502, ADR 0055).
    pub(crate) fn with_host<R: Send + 'static>(&mut self, f: impl FnOnce(&mut moe_host::host::Host) -> R + Send + 'static) -> R {
        // The test helper of the handle, not the door: a test never counts in the ratchet and does not hold `call` open (card #554).
        let r = self.host.test_call("test: with_host", f).unwrap_or_else(|| panic!("the host actor is unavailable (with_host)"));
        self.door_take_snapshot();
        r
    }

    /// Test setup only: tests put a session in a state a launch would not. The session is taken out of the Host's thread
    /// for the guard's life and put back (in the same place) when it drops. The shell proper has no `&mut Session`;
    /// it names the change with `Moe::edit` (card #462, and the ratchet in `session_writes.rs`).
    pub(crate) fn session_mut(&mut self, id: u64) -> Option<SessionGuard<'_>> {
        let taken = self.host.test_call_quiet("test: take session", move |h| {
            let i = h.sessions.iter().position(|s| s.id == id)?;
            let (agent, cwd, level) = (h.sessions[i].agent, h.sessions[i].cwd.clone(), h.sessions[i].level);
            let mut placeholder = Session::new(id, agent, cwd, level);
            placeholder.key.clone_from(&h.sessions[i].key);
            Some(std::mem::replace(&mut h.sessions[i], placeholder))
        })??;
        Some(SessionGuard { moe: self, s: Some(taken) })
    }
}

/// A session borrowed from the Host's thread for a test (see [`Moe::session_mut`]).
pub(crate) struct SessionGuard<'a> {
    moe: &'a mut Moe,
    s: Option<Session>,
}

impl std::ops::Deref for SessionGuard<'_> {
    type Target = Session;
    fn deref(&self) -> &Session {
        self.s.as_ref().expect("held")
    }
}

impl std::ops::DerefMut for SessionGuard<'_> {
    fn deref_mut(&mut self) -> &mut Session {
        self.s.as_mut().expect("held")
    }
}

impl Drop for SessionGuard<'_> {
    fn drop(&mut self) {
        if let Some(s) = self.s.take() {
            let id = s.id;
            self.moe.with_host(move |h| {
                if let Some(slot) = h.sessions.iter_mut().find(|x| x.id == id) {
                    *slot = s;
                }
            });
        }
    }
}

/// Lets the Host's thread serve everything queued for it (a client's command, a recorded change), then lets the shell run what that
/// produced (`Change::Hub`). Several rounds: the shell's answer to a command can queue work for the Host again, and an action the UI posted
/// (card #507) continues in a spawn once the Host answers and may post the next step of its chain. No sleeps.
pub(crate) fn settle(m: &Entity<Moe>, vcx: &mut VisualTestContext) {
    for _ in 0..6 {
        m.update(vcx, |m, _| m.host.test_read("test: settle", |_| ()));
        vcx.run_until_parked();
    }
}

/// Draws frames until the layout holds still: every selector in `sels` is drawn and its bounds are the same for 5 frames in a row
/// (card #715). A fixed number of frames measures a layout that a loaded machine has not settled yet (the dock one frame behind the box).
/// Bounded; panics naming what never settled. No sleeps: the clock is the test's own.
pub(crate) fn settle_layout(vcx: &mut VisualTestContext, sels: &[&'static str]) {
    let (mut last, mut still) = (None, 0);
    for _ in 0..400 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        let now: Vec<_> = sels.iter().map(|s| vcx.debug_bounds(s)).collect();
        still = if now.iter().all(Option::is_some) && last.as_ref() == Some(&now) { still + 1 } else { 0 };
        if still >= 5 {
            return;
        }
        last = Some(now);
    }
    panic!("the layout never settled: {sels:?}");
}

/// The quickest of up to 3 measures, stopping at the first one under `limit`: work really done on the thread shows in all of them, a
/// hiccup of a loaded machine does not (card #1124). `measure` times only its own work, with its setup outside the clock.
pub(crate) fn quickest(limit: std::time::Duration, mut measure: impl FnMut() -> std::time::Duration) -> std::time::Duration {
    let mut best = measure();
    for _ in 1..3 {
        if best < limit {
            break;
        }
        best = best.min(measure());
    }
    best
}

/// The answer of a task the shell started (card #540: a board command, a spawned coordinator): the Host and the shell run what was
/// queued, then the task is polled to its end. No sleeps.
pub(crate) fn finish<T: 'static>(m: &Entity<Moe>, vcx: &mut VisualTestContext, task: gpui::Task<T>) -> T {
    settle(m, vcx);
    vcx.foreground_executor().block_test(task)
}

/// Runs session write commands the way the composer does: all issued, then all answered (card #545).
pub(crate) fn ui_writes(m: &Entity<Moe>, vcx: &mut VisualTestContext, cmds: Vec<moe_proto::Command>) -> Vec<Result<moe_proto::Reply, moe_proto::ProtoError>> {
    let tasks: Vec<_> = cmds.into_iter().map(|c| m.update(vcx, |m, cx| m.write_command(&c, None, cx))).collect();
    settle(m, vcx);
    tasks.into_iter().map(|t| finish(m, vcx, t)).collect()
}

/// The Host's thread has served everything queued for it so far (nothing of the shell's runs).
pub(crate) fn served(m: &Entity<Moe>, vcx: &mut VisualTestContext) {
    m.update(vcx, |m, _| m.host.test_read("test: served", |_| ()));
}

/// The board view's cards of `project` once the host has answered: the first call asks, the actor serves, the next call folds
/// the answer in (a render does the same, repainted by `Change::Hub`).
pub(crate) fn board_cards(m: &Entity<Moe>, vcx: &mut VisualTestContext, project: &str) -> std::sync::Arc<Vec<moe_proto::CardView>> {
    m.update(vcx, |m, cx| m.board_cards_via_client(std::path::Path::new(project), cx));
    settle(m, vcx);
    m.update(vcx, |m, cx| m.board_cards_via_client(std::path::Path::new(project), cx))
}

/// The session mirror pulled up to date: asks, lets the host answer, folds in (a few rounds, as the pages chain).
pub(crate) fn sync_mirror(m: &Entity<Moe>, vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        m.update(vcx, |m, cx| {
            m.sync_session_mirror(cx);
            if let Some(c) = m.session_client.as_mut() {
                c.1.want_all(); // the tests read every session through the mirror
            }
        });
        m.update(vcx, Moe::sync_session_mirror);
        settle(m, vcx);
    }
    m.update(vcx, Moe::sync_session_mirror);
}

/// [`sync_mirror`] for the sessions with these keys only: a shared test database holds the sessions of every earlier test, and the
/// views fetch a page of what they show, not of all of them.
pub(crate) fn sync_mirror_of(m: &Entity<Moe>, vcx: &mut VisualTestContext, keys: &[&str]) {
    for _ in 0..4 {
        m.update(vcx, |m, cx| {
            m.sync_session_mirror(cx);
            if let Some(c) = m.session_client.as_mut() {
                for k in keys {
                    c.1.want(k);
                }
            }
        });
        settle(m, vcx);
    }
    m.update(vcx, Moe::sync_session_mirror);
}

/// A headless `Moe` in a test window. Every test passes its own project paths: the in-memory
/// database is shared by the whole test binary.
pub(crate) fn moe(cx: &mut TestAppContext) -> (Entity<Moe>, &mut VisualTestContext) {
    moe_in(cx, false)
}

/// A headless `Moe` whose shell does not follow the sessions: for the tests that drive the hub with a client of their own and read what
/// it queued (a follower of the shell's would take those events, and keep the hub from being idle). The shell follows by default, as in
/// the app (card #639).
pub(crate) fn moe_without_follower(cx: &mut TestAppContext) -> (Entity<Moe>, &mut VisualTestContext) {
    let (view, vcx) = moe(cx);
    view.update(vcx, |m, _| {
        m.follow_sessions = false;
        // Dropping the client takes the shell off the hub's session subscribers and clears what the hub saw.
        m.session_client = None;
    });
    vcx.run_until_parked();
    (view, vcx)
}

/// The same, with the window wrapped in the component `Root` as the app does, so dialogs (Settings, card #684) have a layer to open in.
pub(crate) fn moe_rooted(cx: &mut TestAppContext) -> (Entity<Moe>, &mut VisualTestContext) {
    moe_in(cx, true)
}

fn moe_in(cx: &mut TestAppContext, rooted: bool) -> (Entity<Moe>, &mut VisualTestContext) {
    // One test at a time: they share the in-memory database, and `pending_queues` is one setting (ADR 0038).
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    static SCENARIOS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static HOLDER: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    thread_local! {
        static HELD: std::cell::RefCell<Option<std::sync::MutexGuard<'static, ()>>> = const { std::cell::RefCell::new(None) };
    }
    // A guard this thread still holds (a retry, or a test that calls `moe()` twice) is released first: locking again
    // would wait on ourselves for ever, turning a failure into a hang.
    HELD.with(|h| drop(h.borrow_mut().take()));
    // The tests queue here (each holds the lock for its whole run), so under load a test can wait minutes while the runner prints
    // "running for over 60 seconds": a queue, not a deadlock (card #628: 44 s alone, 183 s with one busy loop per core). The ceiling
    // is far above that; past it the holder is stuck, and the message names it instead of letting the gate be killed by its timeout.
    let me = std::thread::current().name().unwrap_or("?").to_string();
    let waited = std::time::Instant::now();
    let guard = loop {
        match ONE_AT_A_TIME.try_lock() {
            Ok(g) => break g,
            Err(std::sync::TryLockError::Poisoned(p)) => break p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                let holder = HOLDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                assert!(waited.elapsed() < std::time::Duration::from_mins(15), "test `{me}` waited 15 min for the one-at-a-time lock, held by `{holder}`: that test is stuck (card #628)");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    };
    *HOLDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = me;
    HELD.with(|h| *h.borrow_mut() = Some(guard));
    // Many headless windows share the machine (and the gates run beside other builds): a starved actor thread is slow, not stuck.
    moe_host::actor::START_BUDGET_MS.store(120_000, std::sync::atomic::Ordering::Relaxed);
    moe_host::actor::PANIC_ON_RENDER_WAIT.store(true, std::sync::atomic::Ordering::Relaxed);
    moe_host::orchestra::consequences::NO_MODEL_CALLS.store(true, std::sync::atomic::Ordering::Relaxed);
    moe_host::lifecycle::NO_TIMERS.store(true, std::sync::atomic::Ordering::Relaxed);
    // Moe's own io threads (moe-io, moe-io-read) wake foreground tasks: not deterministic, and meant to be.
    cx.executor().allow_parking();
    cx.update(gpui::component::init);
    cx.update(moe_ui::theme::set_caret_policy);
    // `save_pending` backs the database up into the data dir the first time; mark it done so a test never writes there.
    moe_host::store::with("test: no pending backup", |db| db.set_setting("pending_backup", "test"));
    // The screen another test left (card #625) is not where this one starts: a launch would open it.
    moe_host::store::set_setting("test: no last view", "last_view", "");
    // A row of its own for this scenario's queues (card #706): a Host left over from an earlier test keeps saving to the row it was made
    // with, so it cannot replace the queue this test reads back. `restart` makes its Host under the same name, so it still restores it.
    moe_host::store::begin_pending_scenario(&format!("s{}", SCENARIOS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    moe_host::store::flush();
    let (view, vcx) = launch(cx, rooted);
    // Sessions other tests saved into the shared database are not this test's.
    view.update(vcx, |m, _| {
        m.with_host(move |h| h.sessions.clear());
        m.with_host(move |h| h.current = None);
        m.nav = moe_ui::nav::Nav::default();
        m.restore_scroll = None;
        // The chat style another test picked (card #756) is in the shared settings file: every test starts in the default one.
        m.ui.set_style(moe_ui::chat_look::Style::default());
    });
    vcx.run_until_parked();
    (view, vcx)
}

/// Another run of Moe on the same database (card #625): what the first run saved is what this one starts from. The previous window must
/// not be used afterwards; nothing is cleared, so the launch restores what the last run left.
pub(crate) fn restart(cx: &mut TestAppContext) -> (Entity<Moe>, &mut VisualTestContext) {
    moe_host::store::flush();
    let (view, vcx) = launch(cx, false);
    vcx.run_until_parked();
    (view, vcx)
}

fn launch(cx: &mut TestAppContext, rooted: bool) -> (Entity<Moe>, &mut VisualTestContext) {
    let (view, vcx) = if rooted {
        let made = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot = made.clone();
        let (_root, vcx) = cx.add_window_view(move |window, cx| {
            let view = gpui::AppContext::new(cx, |cx| Moe::new(window, cx));
            *slot.borrow_mut() = Some(view.clone());
            gpui::component::Root::new(view, window, cx)
        });
        let view = made.borrow_mut().take().expect("the Moe entity was built");
        (view, vcx)
    } else {
        cx.add_window_view(Moe::new)
    };
    // The launch load of this `Moe` (sessions, pending queues, transcripts) lands on its own, from a background read: when it does,
    // `finish_launch` delivers and saves the queues of what it restored. Left to land mid-test, it saves another test's leftovers over
    // this one's queue (card #549). Wait for it here, on a channel the shell's own notify answers (no sleep): from here on the entity is
    // quiet until the test moves it.
    wait_for_launch(&view, vcx);
    (view, vcx)
}

/// Returns once the entity finished its launch (`finish_launch` ran). `finish_launch` ends in `cx.notify()`, which the observer answers.
fn wait_for_launch(view: &Entity<Moe>, vcx: &mut VisualTestContext) {
    let (tx, rx) = futures::channel::oneshot::channel::<()>();
    let tx = std::cell::RefCell::new(Some(tx));
    let sub = view.update(vcx, |m, cx| {
        if m.launched {
            tx.take().map(|t| t.send(()));
        }
        cx.observe_self(move |m, _| {
            if m.launched {
                tx.take().map(|t| t.send(()));
            }
        })
    });
    vcx.foreground_executor().block_test(rx).expect("the launch finished");
    drop(sub);
}

/// What `pending_queues` holds on disk once every message posted so far ran and the writer drained: the barrier is an empty call
/// that only returns after the posts before it, then the moe-io flush (card #505; no sleeps).
pub(crate) fn pending_on_disk(m: &Entity<Moe>, vcx: &mut VisualTestContext) -> moe_host::pending::Snapshot {
    assert!(m.update(vcx, |m, _| m.barrier()), "the host actor is gone");
    moe_host::store::flush();
    moe_host::store::load_pending()
}

/// Adds a session with `key` and `role` to the entity; returns its id.
pub(crate) fn add_session(moe: &Entity<Moe>, vcx: &mut VisualTestContext, key: &str, role: &str, cwd: &str) -> u64 {
    moe.update(vcx, |m, _| {
        let id = m.with_host(move |h| h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut s = Session::new(id, AgentKind::Claude, cwd.into(), Level::default());
        s.key = key.into();
        s.role = role.into();
        // The token a session has from the moment it exists (card #664): Moe mints one when a message first connects the session (a notice
        // to the coordinator, from a consequences pass that lands whenever it lands), and from then on a bare key proves nobody. Minting
        // it here, once, means the token never changes under a test, and `mcp::req` carries it like a real session's agent does.
        let k = key.to_string();
        moe_host::store::with("test: session token", move |db| db.ensure_session_token(&k, &moe_mcp::new_token())).expect("token minted");
        m.with_host(move |h| h.sessions.push(s));
        id
    })
}

/// Sets the projects the Host lists, and brings the mirror to them. A test must not write `m.mirror.projects` itself: the mirror is a copy of
/// the Host's snapshot, and any snapshot that lands later (an actor that published late under load) copies the Host's own list over it,
/// the shared database's, whatever an earlier test left there (card #700).
pub(crate) fn set_projects(m: &Entity<Moe>, vcx: &mut VisualTestContext, projects: &[std::path::PathBuf]) {
    let projects = projects.to_vec();
    m.update(vcx, |m, _| {
        m.with_host(move |h| h.projects = projects);
        m.sync_mirror();
    });
}

/// A card in the shared in-memory database; returns its id.
pub(crate) fn new_card(project: &str, title: &str) -> i64 {
    moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: project.into(), title: title.into(), ..Default::default() })).expect("card added")
}

/// Puts the database's current copy of the card in the entity's cards caches (as the board snapshot would).
pub(crate) fn adopt_card(moe: &Entity<Moe>, vcx: &mut VisualTestContext, id: i64) -> moe_db::Card {
    let card = moe_host::store::with("test: read card", |db| db.card(id)).expect("card read");
    moe.update(vcx, |m, _| {
        let card2 = card.clone();
        m.with_host(move |h| {
            std::sync::Arc::make_mut(&mut h.cards_by_id).insert(id, card2.clone());
            let sorted = std::sync::Arc::make_mut(&mut h.cards_sorted);
            sorted.retain(|c| c.id != id);
            sorted.push(card2);
        });
    });
    card
}

/// The card as the database holds it now, after the writer thread drained its queue.
pub(crate) fn db_card(id: i64) -> moe_db::Card {
    moe_host::store::flush();
    moe_host::store::with("test: read card", |db| db.card(id)).expect("card read")
}

/// A sessions-MCP call by the session `from`, answered as its caller would see it (see `mcp.rs`).
pub(crate) fn mcp_call(moe: &Entity<Moe>, vcx: &mut VisualTestContext, tool: &str, args: serde_json::Value, from: &str) -> Result<String, String> {
    super::mcp::characterization::characterization_call(moe, vcx, &super::mcp::characterization::req(tool, args, Some(from)))
}
mod clear_721;
