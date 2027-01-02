//! A whole conversation goes to another computer (MOE-1610, ADR 0238, docs/state-machines/move.md): the steps of each side, and the lock
//! that keeps both from answering. The window leads, and takes the package and the proofs from one Host to the other.

mod arrive;
mod code;
mod engine;
mod lead;
mod leave;
mod package;
mod serve;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use moe_acp::AgentKind;
use moe_core::{Item, Transcript};
use moe_db::moves::{self, IN, Move, OUT};
use moe_proto::Command;
use serde::{Deserialize, Serialize};

use crate::actor::HostHandle;
use crate::host::Host;
use crate::session::Session;
use crate::store;

pub use arrive::{Bring, Look, Receipt, give_up_there, look, open, put, receive};
pub use engine::Folders;
pub use leave::{Ask, Going, Left, PIECE, ask, close, give_up, leave, pack_again, read, settled};
pub use package::Sealed;
pub(crate) use serve::is_move_command;

/// The setting that lets a move begin: it is on until somebody turns it off. One that began goes on, or back, without it.
pub const SETTING: &str = "move_conversations";

pub fn on() -> bool {
    is_on(store::setting(SETTING).as_deref())
}

pub fn is_on(put: Option<&str>) -> bool {
    put != Some("0")
}

pub fn set_on(on: bool) {
    store::set_setting("moving conversations", SETTING, if on { "1" } else { "0" });
}

/// What a conversation waits for before it may go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// A turn, or an agent that starts or stops.
    Turn,
    /// A message in line, or one that Moe is to send again.
    Message,
    /// A question or a permission with no answer.
    Question,
    /// A task, of the agent or of the project.
    Task,
    Terminal,
    Watch,
    /// An agent it started is at work.
    Helper,
    /// Its text is still being read.
    Loading,
}

/// Why the person is asked before the whole conversation goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Question {
    OtherAccount,
    /// One of the two computers does not say its account.
    UnknownAccount,
}

fn question(here: Option<&str>, there: Option<&str>) -> Option<Question> {
    match (here, there) {
        (Some(a), Some(b)) if a == b => None,
        (Some(_), Some(_)) => Some(Question::OtherAccount),
        _ => Some(Question::UnknownAccount),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("moving conversations is off")]
    Off,
    #[error("there is no such conversation, or no such move")]
    Unknown,
    #[error("the same move is at work: ask again when it ends")]
    Busy,
    #[error("the conversation is going, or went, already")]
    Already,
    #[error("only a conversation of the person's own goes to another computer")]
    Stays,
    #[error("it waits for {0:?}")]
    Waits(Vec<Wait>),
    #[error("{0}")]
    Git(String),
    #[error("the person has to say how it goes: {0:?}")]
    Account(Question),
    #[error("the package is not as it should be: {0}")]
    Package(String),
    #[error("only who began the move reads its package")]
    NotYours,
    #[error("another window leads the move")]
    Led,
    #[error("the package is for another computer")]
    NotForHere,
    #[error("the project is of another repository")]
    OtherRepository,
    #[error("there is no room on the disk: it takes {needs} bytes, and {free} are free")]
    NoRoom { needs: u64, free: u64 },
    #[error("the engine has a file of this conversation here already; it may still go with its summary")]
    EngineFileThere,
    #[error("that is not the proof of this move")]
    Proof,
    #[error("the move is {0}")]
    State(String),
    #[error("{0}")]
    Failed(String),
    /// Tests: Moe fell here. Nothing that follows runs, not even what puts things back.
    #[cfg(any(test, feature = "test-support"))]
    #[error("fell")]
    Fell,
}

impl Refused {
    /// Whether what was begun is to be taken back.
    fn undoes(&self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        if *self == Refused::Fell {
            return false;
        }
        true
    }
}

type Account = dyn Fn(AgentKind, Option<&Path>) -> Option<String> + Send + Sync;

/// Where a Host keeps and finds what a move touches. The tests give their own, so none looks at the person's.
#[derive(Clone)]
pub struct Place {
    pub data: PathBuf,
    pub engines: Folders,
    /// Whether the engine is on this computer.
    pub has: Arc<dyn Fn(AgentKind) -> bool + Send + Sync>,
    /// Who is signed in to it, when that is known.
    pub account: Arc<Account>,
    pub free: Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>,
    /// Tests: where Moe falls.
    #[cfg(any(test, feature = "test-support"))]
    pub falls: Option<&'static str>,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            data: crate::settings::data_dir(),
            engines: Folders::default(),
            has: Arc::new(|a| {
                let bin = match a {
                    AgentKind::Claude => "claude",
                    AgentKind::Codex => "codex",
                    AgentKind::Agy => "agy",
                };
                moe_acp::which(bin).is_some()
            }),
            // Only an address says who: "API key" is said by any of them.
            account: Arc::new(|a, dir| crate::accounts::agent_account_in(a, dir).map(|a| a.label.to_lowercase()).filter(|l| l.contains('@'))),
            free: Arc::new(crate::orchestra::autopilot::free_bytes),
            #[cfg(any(test, feature = "test-support"))]
            falls: None,
        }
    }
}

impl Place {
    #[cfg_attr(not(any(test, feature = "test-support")), allow(clippy::unused_self, clippy::unnecessary_wraps))]
    fn step(&self, name: &str) -> Result<(), Refused> {
        #[cfg(any(test, feature = "test-support"))]
        if self.falls == Some(name) {
            return Err(Refused::Fell);
        }
        tracing::debug!(name, "a step of a move");
        Ok(())
    }

    fn dir(&self) -> PathBuf {
        self.data.join("moves")
    }

    /// The package a conversation leaves in.
    pub fn outbox(&self, id: &str) -> PathBuf {
        self.dir().join(format!("{id}.out"))
    }

    /// Where the package that arrives is put, by who brings it.
    pub fn inbox(&self, id: &str) -> PathBuf {
        self.dir().join(format!("{id}.in"))
    }

    fn scratch(&self, id: &str, what: &str) -> PathBuf {
        self.dir().join(format!("{id}.{what}"))
    }

    /// Deletes the files of a move, but for the ones named.
    fn clear(&self, id: &str, but: &[PathBuf]) -> bool {
        let mine = format!("{id}.");
        let all = std::fs::read_dir(self.dir()).into_iter().flatten().flatten();
        all.filter(|e| e.file_name().to_string_lossy().starts_with(&mine)).map(|e| e.path()).filter(|p| !but.contains(p)).all(|p| std::fs::remove_file(p).is_ok())
    }
}

/// What holds a conversation still.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// It is being made ready to go. It goes, or it is given up.
    Leaving,
    /// It goes on in another computer. Here it is only read.
    Moved,
    /// It arrived, and the computer it came from did not say yet that it stopped.
    Waiting,
}

impl Lock {
    /// For who asked something of it.
    pub fn why(self) -> &'static str {
        match self {
            Lock::Leaving => "the conversation is going to another computer: finish that, or give it up",
            Lock::Moved => "the conversation goes on in another computer",
            Lock::Waiting => "the conversation came from another computer, which did not hand it over yet",
        }
    }
}

/// The lock a side of a move puts on its conversation.
fn lock_of(m: &Move) -> Option<Lock> {
    match (m.side.as_str(), m.state.as_str()) {
        (OUT, moves::PACKING | moves::PACKED) => Some(Lock::Leaving),
        (OUT, moves::UNDONE) | (IN, moves::OPEN | moves::UNDONE) => None,
        (OUT, _) => Some(Lock::Moved),
        // A state this Moe does not know answers nobody.
        _ => Some(Lock::Waiting),
    }
}

/// The messages of a transcript that are the person's, or Moe's to the agent.
pub(crate) fn said(t: &Transcript) -> usize {
    t.items.iter().filter(|i| matches!(i, Item::User { .. })).count()
}

/// Locks the conversations as their moves say. One that arrived and left again is held by whichever holds it.
pub(crate) fn lock<'a>(sessions: impl Iterator<Item = &'a mut Session>, rows: &[Move]) {
    for s in sessions {
        let mine = || rows.iter().filter(|m| m.session_key == s.key);
        s.moving = mine().find_map(lock_of);
        s.arrived = mine().filter(|m| m.side == IN && m.state == moves::OPEN).find_map(|m| arrive::told(&m.body));
    }
}

/// The moves of a Host.
#[derive(Default)]
pub struct State {
    pub place: Place,
    /// The ones at work now: one step of a move at a time.
    busy: Arc<Mutex<HashSet<String>>>,
    leads: lead::Leads,
    /// The conversations that were asked to leave, until it is written down or refused. Each closes then.
    begins: Vec<smol::channel::Receiver<()>>,
}

impl State {
    fn is_busy(&self, id: &str) -> bool {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner).contains(id)
    }
}

/// A move at work, until this goes.
struct Busy(Arc<Mutex<HashSet<String>>>, String);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.1);
    }
}

/// What is deleted after an end is deleted by one at a time: a step, or the start of Moe.
static TIDY: Mutex<()> = Mutex::new(());

const CLOSING: &str = "Moe is closing";

fn closing() -> Refused {
    Refused::Failed(CLOSING.into())
}

/// Takes move `id` for one step.
async fn take(h: &HostHandle, id: &str) -> Result<(Place, Busy), Refused> {
    if !package::is_hex(id, 32) {
        return Err(Refused::Unknown);
    }
    let id = id.to_string();
    let taken = h.call_async("move_take", move |host| {
        let busy = host.moving.busy.clone();
        let new = busy.lock().unwrap_or_else(PoisonError::into_inner).insert(id.clone());
        new.then(|| (host.moving.place.clone(), Busy(busy, id)))
    });
    taken.await.ok_or_else(closing)?.ok_or(Refused::Busy)
}

/// On the writer's thread, after every save that was asked for before.
async fn db<T: Send + 'static>(what: &'static str, f: impl FnOnce(&mut moe_db::Db) -> moe_db::Result<T> + Send + 'static) -> Result<T, Refused> {
    store::call(what, f).await.ok_or_else(|| Refused::Failed("the database did not take it".into()))
}

/// Files and git, off the threads that others wait for.
async fn work<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    smol::unblock(f).await
}

async fn row(id: &str, side: &'static str) -> Result<Option<Move>, Refused> {
    let id = id.to_string();
    db("a move", move |db| db.move_of(&id, side)).await
}

/// A step written down, or refused when the move is not where the step begins.
async fn step(from: &'static [&'static str], m: &Move) -> Result<(), Refused> {
    let m = m.clone();
    if db("a step of a move", move |db| db.move_step(from, &m)).await? { Ok(()) } else { Err(Refused::Busy) }
}

/// The lock of `key` as the database has it now.
async fn relock(h: &HostHandle, key: &str) -> Result<(), Refused> {
    let rows = db("moves", |db| db.moves()).await?;
    let key = key.to_string();
    h.call_async("move_lock", move |host| {
        lock(host.sessions.iter_mut().filter(|s| s.key == key).map(|s| &mut **s), &rows);
        if let Some(sid) = host.sessions.iter().find(|s| s.key == key && s.moving.is_none()).map(|s| s.id) {
            host.send_queued(sid);
        }
    })
    .await
    .ok_or_else(closing)
}

/// The id this Host is known by in a package. It is drawn once, and says nothing of the computer.
async fn host_id() -> Result<String, Refused> {
    const ID: &str = "move_host_id";
    db("the id of this host", |db| {
        if let Some(id) = db.setting(ID)? {
            return Ok(id);
        }
        let id = moe_mcp::new_token();
        db.set_setting(ID, &id)?;
        Ok(id)
    })
    .await
}

fn sha_of(proof: &str) -> String {
    moe_db::objects::sha256_hex(proof.as_bytes())
}

fn body<T: for<'a> Deserialize<'a>>(m: &Move) -> Result<T, Refused> {
    serde_json::from_str(&m.body).map_err(|_| Refused::Failed("what was kept of the move does not read".into()))
}

fn text(body: &impl Serialize) -> String {
    serde_json::to_string(body).unwrap_or_default()
}

/// A package nobody came for is not kept longer than this.
const FORGOTTEN: std::time::Duration = std::time::Duration::from_hours(7 * 24);

impl Host {
    /// Deletes what the moves that ended left on the disk, when Moe fell before it did. Off the actor.
    pub(crate) fn tidy_moves(&self) {
        let place = self.moving.place.clone();
        self.runtime
            .spawn(async move {
                let Ok(rows) = db("moves", |db| db.moves()).await else { return };
                let clean = work(move || {
                    let mut clean = vec![];
                    for m in rows.iter().filter(|m| m.leftovers) {
                        let done = if m.side == OUT { leave::tidy(&place, m) } else { arrive::tidy(&place, m, &rows) };
                        if done {
                            clean.push((m.id.clone(), m.side.clone()));
                        }
                    }
                    sweep(&place, &rows);
                    clean
                })
                .await;
                if !clean.is_empty() {
                    let _ = db("moves that are clean", move |db| clean.iter().try_for_each(|(id, side)| db.move_clean(id, side))).await;
                }
            })
            .detach();
    }
}

/// Deletes the old files of no move that goes on.
fn sweep(place: &Place, rows: &[Move]) {
    for e in std::fs::read_dir(place.dir()).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let goes_on = rows.iter().any(|m| name.starts_with(&m.id) && matches!(m.state.as_str(), moves::PACKING | moves::PACKED | moves::ARRIVING));
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d > FORGOTTEN));
        if old && !goes_on {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

impl Host {
    /// The lock on the conversation `cmd` would change or talk to.
    pub(crate) fn lock_of(&self, cmd: &Command) -> Option<Lock> {
        let of = |key: &String| self.resolve_session(key, None).ok().and_then(|id| self.session(id)).and_then(|s| s.moving);
        match cmd {
            Command::DeleteSessions { session_ids } => session_ids.iter().find_map(of),
            Command::Send { session_id, .. }
            | Command::Steer { session_id, .. }
            | Command::PromoteOrchestrator { session_id, .. }
            | Command::RewindSession { session_id, .. }
            | Command::RetryMessage { session_id, .. }
            | Command::ActOnQueued { session_id, .. }
            | Command::SetSessionModel { session_id, .. }
            | Command::SetPermMode { session_id, .. }
            | Command::SetContract { session_id, .. }
            | Command::ClearSession { session_id }
            | Command::SendSuggestion { session_id, .. }
            | Command::AnswerPlan { session_id, .. }
            | Command::WakeSession { session_id }
            | Command::MigrateSession { session_id, .. }
            | Command::ReviewChanges { session_id, .. }
            | Command::RunTask { session_id, .. } => of(session_id),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use moe_acp::AgentKind;
    use moe_core::Level;

    use super::*;

    fn host(lock: Option<Lock>) -> Host {
        let mut h = Host::new();
        let mut s = Session::new(1, AgentKind::Claude, "/nowhere".into(), Level::Off);
        s.key = "moving-1610".into();
        s.moving = lock;
        s.t.push_user("paint the door".into(), vec![]);
        h.sessions.push(s);
        h
    }

    #[test]
    fn each_state_of_a_move_holds_what_the_table_says() {
        let of = |side: &str, state: &str| lock_of(&Move { side: side.into(), state: state.into(), ..Move::default() });
        for (side, state, want) in [
            (OUT, moves::PACKING, Some(Lock::Leaving)),
            (OUT, moves::PACKED, Some(Lock::Leaving)),
            (OUT, moves::MOVED, Some(Lock::Moved)),
            (OUT, moves::SETTLED, Some(Lock::Moved)),
            (OUT, moves::UNDONE, None),
            (IN, moves::ARRIVING, Some(Lock::Waiting)),
            (IN, moves::WAITING, Some(Lock::Waiting)),
            (IN, moves::OPEN, None),
            (IN, moves::UNDONE, None),
            (OUT, "of a newer Moe", Some(Lock::Moved)),
            (IN, "of a newer Moe", Some(Lock::Waiting)),
        ] {
            assert_eq!(of(side, state), want, "{side} {state}");
        }
    }

    #[test]
    fn a_locked_conversation_is_not_talked_to_nor_changed() {
        for lock in [Lock::Leaving, Lock::Moved, Lock::Waiting] {
            let mut h = host(Some(lock));
            assert!(!h.connect_allowed(1), "{lock:?}");
            assert!(h.begin_reattach(1).is_none());
            h.send_system(1, "a note".into(), "note");
            let s = h.session(1).unwrap();
            assert_eq!((s.t.items.len(), s.queued.len(), s.running, s.connecting), (1, 1, false, false), "a note waits: {lock:?}");
            assert!(s.flush_blocked());
            assert!(!h.clear_session(1));
            assert!(h.rewind_session(1, 0).is_none());
            assert!(h.delete_sessions(vec![1]).ids.is_empty());
            h.migrate_session(1, AgentKind::Codex, None, None);
            let s = h.session(1).unwrap();
            assert_eq!((s.agent, s.t.items.len()), (AgentKind::Claude, 1));
            let out = crate::relay::Outbound { from: None, user: true, to: 1, msg: "hi".into(), images: vec![], files: vec![], priority: "next".into(), how: crate::mcp_rules::Delivery::Send, sender: String::new() };
            assert_eq!(h.deliver_planned(out, true).unwrap_err(), lock.why());
            let send = Command::Send { session_id: "moving-1610".into(), message: "m".into(), priority: None, images: vec![], files: vec![], uploads: vec![] };
            assert_eq!(h.lock_of(&send), Some(lock));
            assert_eq!(h.lock_of(&Command::DeleteSessions { session_ids: vec!["moving-1610".into()] }), Some(lock));
            assert_eq!(h.lock_of(&Command::GetSessionDigest { session_id: "moving-1610".into() }), None, "it is read");
        }
        let mut h = host(None);
        assert!(h.session(1).unwrap().can_send() && h.connect_allowed(1));
        assert_eq!(h.delete_sessions(vec![1]).ids.len(), 1);
    }
}
