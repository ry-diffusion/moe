//! Characterization tests for the core extraction (ADR 0049, phase 1.1, card #343): they lock what
//! `Moe` does today, so the expand → migrate → contract steps can prove they changed nothing.
//! Where today's behaviour looks wrong, the test says so (`KNOWN-WRONG`) instead of freezing it silently.
//!
//! One headless `Moe` entity (gpui test-support) over the test binary's in-memory database
//! (`store::DB` is `Db::memory()` under `cfg(test)`; plugins and the sessions socket are off).
//! `mcp.rs` is a child of `app::mcp` (it calls the private `handle_mcp`); `send.rs` and `board.rs` are here.

mod board;
mod derive_cache;
mod files;
mod host_reads;
mod mirror;
mod frame_cost;
mod nav;
mod open_long;
mod send;
mod host_access;
mod session_writes;
mod sessions;

use gpui::{Entity, TestAppContext, VisualTestContext};
use moe_acp::AgentKind;
use moe_core::Level;

use super::Moe;
use moe_host::session::Session;

impl Moe {
    /// Test setup only: tests put a session in a state a launch would not. The shell proper has no `&mut Session`;
    /// it names the change with `Moe::edit` (card #462, and the ratchet in `session_writes.rs`).
    pub(crate) fn session_mut(&mut self, id: u64) -> Option<&mut Session> {
        self.host.sessions.iter_mut().find(|s| s.id == id)
    }
}

/// A headless `Moe` in a test window. Every test passes its own project paths: the in-memory
/// database is shared by the whole test binary.
pub(crate) fn moe(cx: &mut TestAppContext) -> (Entity<Moe>, &mut VisualTestContext) {
    // One test at a time: they share the in-memory database, and `pending_queues` is one setting (ADR 0038).
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    thread_local! {
        static HELD: std::cell::RefCell<Option<std::sync::MutexGuard<'static, ()>>> = const { std::cell::RefCell::new(None) };
    }
    // A guard this thread still holds (a retry, or a test that calls `moe()` twice) is released first: locking again
    // would wait on ourselves for ever, turning a failure into a hang.
    HELD.with(|h| drop(h.borrow_mut().take()));
    HELD.with(|h| *h.borrow_mut() = Some(ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner)));
    moe_host::orchestra::consequences::NO_MODEL_CALLS.store(true, std::sync::atomic::Ordering::Relaxed);
    // Moe's own io threads (moe-io, moe-io-read) wake foreground tasks: not deterministic, and meant to be.
    cx.executor().allow_parking();
    cx.update(gpui::component::init);
    // `save_pending` backs the database up into the data dir the first time; mark it done so a test never writes there.
    moe_host::store::with("test: no pending backup", |db| db.set_setting("pending_backup", "test"));
    let (view, vcx) = cx.add_window_view(Moe::new);
    // Sessions other tests saved into the shared database are not this test's.
    view.update(vcx, |m, _| {
        m.host.sessions.clear();
        m.host.current = None;
        m.nav = moe_ui::nav::Nav::default();
    });
    vcx.run_until_parked();
    (view, vcx)
}

/// Adds a session with `key` and `role` to the entity; returns its id.
pub(crate) fn add_session(moe: &Entity<Moe>, vcx: &mut VisualTestContext, key: &str, role: &str, cwd: &str) -> u64 {
    moe.update(vcx, |m, _| {
        let id = m.host.next_id;
        m.host.next_id += 1;
        let mut s = Session::new(id, AgentKind::Claude, cwd.into(), Level::default());
        s.key = key.into();
        s.role = role.into();
        m.host.sessions.push(s);
        id
    })
}

/// A card in the shared in-memory database; returns its id.
pub(crate) fn new_card(project: &str, title: &str) -> i64 {
    moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: project.into(), title: title.into(), ..Default::default() })).expect("card added")
}

/// Puts the database's current copy of the card in the entity's cards caches (as the board snapshot would).
pub(crate) fn adopt_card(moe: &Entity<Moe>, vcx: &mut VisualTestContext, id: i64) -> moe_db::Card {
    let card = moe_host::store::with("test: read card", |db| db.card(id)).expect("card read");
    moe.update(vcx, |m, _| {
        std::sync::Arc::make_mut(&mut m.host.cards_by_id).insert(id, card.clone());
        let sorted = std::sync::Arc::make_mut(&mut m.host.cards_sorted);
        sorted.retain(|c| c.id != id);
        sorted.push(card.clone());
    });
    card
}

/// The card as the database holds it now, after the writer thread drained its queue.
pub(crate) fn db_card(id: i64) -> moe_db::Card {
    moe_host::store::flush();
    moe_host::store::with("test: read card", |db| db.card(id)).expect("card read")
}

/// A sessions-MCP call by the tokenless session `from`, answered as its caller would see it (see `mcp.rs`).
pub(crate) fn mcp_call(moe: &Entity<Moe>, vcx: &mut VisualTestContext, tool: &str, args: serde_json::Value, from: &str) -> Result<String, String> {
    super::mcp::characterization::characterization_call(moe, vcx, &moe_mcp::Request { tool: tool.into(), args, from: Some(from.into()), token: None })
}
