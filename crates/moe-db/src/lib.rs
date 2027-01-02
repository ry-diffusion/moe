//! Moe's SQLite store, the single source of truth ("banco = verdade"): what the agents
//! say is only trusted once it is written here.
//!
//! - `sessions`: one row per chat/coordinator/worker session, transcript as JSON.
//! - `settings`: key → JSON value.
//! - `cards`: the kanban. A card is a demand; a worker holds it through a lease
//!   (`lease_epoch` + `lease_until`), renewed by heartbeats. A write that carries an old
//!   epoch is refused (fencing), so a zombie worker cannot move a card it lost.
//! - `card_events`: the decision log and history of every card.
//!
//! Every process (the app, the plugin host, the sessions MCP) opens its own connection;
//! WAL mode and a busy timeout let them share the file.
#![cfg_attr(test, allow(clippy::disallowed_methods))] // tests may spawn unnamed threads

pub mod codec;
mod devices;
pub mod objects;
mod storage;
pub use devices::{AuditRow, DeviceRow};
/// The app version, for the crates that reach moe-core only through this one.
pub use moe_core::version;
use moe_core::code::{CardRef, CodeRefusal};
pub use storage::Progress;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("card {0} not found")]
    NoCard(i64),
    #[error("card {card} lease is at epoch {current}, not {given}: this worker lost it")]
    Fenced { card: i64, given: i64, current: i64 },
    #[error("{lane} is not a kanban lane")]
    BadLane { lane: String },
    #[error("card {card} cannot depend on {depends_on}: {reason}")]
    BadDep { card: String, depends_on: String, reason: &'static str },
    #[error(transparent)]
    Code(#[from] CodeRefusal),
    #[error("there is no card {given}: that number is {is}, of another project")]
    WrongCode { given: String, is: String },
    /// A bundle rule refused the change (card #696, ADR 0095): the text says what to do instead.
    #[error("{0}")]
    Bundle(String),
    /// A draft does not run, or this is no draft (card MOE-1588).
    #[error("{0}")]
    Draft(String),
}

pub type Result<T, E = DbError> = std::result::Result<T, E>;

/// Kanban lanes, in board order. Moe's flow after Orchestrator.inc's board: a demand
/// waits in `inbox`, is worked in `building`, checked in `validating`, waits on a person
/// in `needs_you`, is `ready` to integrate, then `done`. `paused` is off the flow: a person or the orchestrator puts a card there, and nothing automatic takes it out.
pub const LANES: [&str; 7] = ["inbox", "building", "validating", "needs_you", "paused", "ready", "done"];

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Current user's home directory, falling back to `HOME` or `USERPROFILE`.
pub fn home_dir() -> PathBuf {
    dirs::home_dir()
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
        .unwrap_or_default()
}

pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Application Support/Moe")
    }
    #[cfg(windows)]
    {
        dirs::data_local_dir().unwrap_or_else(home_dir).join("Moe")
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        dirs::data_dir().unwrap_or_else(|| home_dir().join(".local/share")).join("moe")
    }
}

/// Test safety net: panics when `path` is inside the user's real data directory, so a test can
/// never open or write the live `moe.db` (a leak made once, in card #350: the in-memory switch is a
/// `cfg(test)` and does not cross crates). A no-op unless this crate runs its own tests or a
/// dependent turns on the `test-support` feature. Called by every `Db::open*`.
pub fn forbid_real_data_dir(path: &Path) {
    let forbidden = cfg!(any(test, feature = "test-support")) && path.starts_with(data_dir());
    assert!(!forbidden, "a test tried to use the real data dir ({}): use Db::memory or a temp dir", path.display());
}

pub fn cache_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Caches/Moe")
    }
    #[cfg(windows)]
    {
        data_dir().join("cache")
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        dirs::cache_dir().unwrap_or_else(|| home_dir().join(".cache")).join("moe")
    }
}

pub fn logs_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Logs/Moe")
    }
    #[cfg(windows)]
    {
        data_dir().join("logs")
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        dirs::state_dir().or_else(dirs::data_dir).unwrap_or_else(|| home_dir().join(".local/state")).join("moe/logs")
    }
}

pub fn default_path() -> PathBuf {
    data_dir().join("moe.db")
}

/// A worker persona as stored: `lessons` is a JSON array of strings, `areas` a JSON object of counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersonaRow {
    pub id: i64,
    pub project: String,
    pub name: String,
    pub character: String,
    pub created_at: i64,
    pub last_used: i64,
    pub card_id: Option<i64>,
    pub lessons: String,
    pub areas: String,
}

/// A saved session. `transcript` is the serialized transcript (JSON), kept opaque here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionRow {
    pub key: String,
    pub agent: String,
    pub cwd: String,
    pub title: String,
    pub level: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub branch: Option<String>,
    pub parent: Option<String>,
    pub archived: bool,
    pub perm_mode: String,
    pub last_activity: i64,
    /// chat | coordinator | worker
    pub role: String,
    pub card_id: Option<i64>,
    pub worktree: Option<String>,
    /// The agent's ACP session id, to reattach to a held agent after a restart.
    pub acp_id: Option<String>,
    /// Last agent output line applied to `transcript` (holder journal sequence).
    pub last_seq: i64,
    /// Optional agent account profile id (ADR 0018); `None` = default CLI directory.
    pub profile_id: Option<String>,
    /// What it may change, when another agent made it (MOE-1522): the Host's JSON.
    #[serde(default)]
    pub contract: Option<String>,
    pub transcript: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub id: i64,
    pub project: String,
    /// The code of the card's project (card #1123); `None` only for a row no database gave. Read it through [`Card::code`].
    #[serde(default)]
    pub project_code: Option<String>,
    pub title: String,
    pub spec: String,
    pub lane: String,
    pub urgent: bool,
    pub session_key: Option<String>,
    pub branch: Option<String>,
    pub worktree: Option<String>,
    pub lease_epoch: i64,
    pub lease_until: Option<i64>,
    pub heartbeat_at: Option<i64>,
    pub attempts: i64,
    pub heal_attempts: i64,
    /// Seconds the card's worker and reviewer agents spent in turns (turn start to turn end, idle time excluded).
    pub agent_secs: i64,
    pub budget_tokens: Option<i64>,
    pub spent_tokens: i64,
    /// Id in an outside tracker (e.g. `backboard:42`), unique.
    pub external_id: Option<String>,
    pub note: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    /// The bundle this card is a member of (card #696, ADR 0095); `None` for every card that never joined one.
    pub pack_id: Option<i64>,
    /// A bundle: a card whose members are the cards with `pack_id` = its id. One worker, one branch, one gate for all of them.
    pub bundle: bool,
    /// The model the card's worker runs on (card #745, ADR 0106); `None` follows the project's `worker_model`, then the default.
    pub model: Option<String>,
    /// The engine code (`claude`, `codex`, `agy`) the `model` is named for; `None` is the worker's own engine.
    pub agent: Option<String>,
    /// Place in the project's start queue (card #737, ADR 0107): lower starts first; `None` for a card that never queued (it sorts after
    /// every queued one, oldest first). Only meaningful in the inbox.
    pub queue_pos: Option<i64>,
    /// The worker session a preemption paused on this card: the next spawn resumes that very session instead of starting a new one.
    pub paused_session: Option<String>,
    /// The card's issue on GitHub (card MOE-1160, ADR 0146).
    #[serde(default)]
    pub issue: Option<i64>,
    /// The GitHub login of the person who does this card, in place of a worker: no worker starts on it.
    #[serde(default)]
    pub person: Option<String>,
    /// A person said the spec may be shown outside. Every other card's never is.
    #[serde(default)]
    pub public_spec: bool,
    /// Nothing of it starts before the person's yes (card MOE-1588).
    #[serde(default)]
    pub draft: bool,
    /// The person's answer to it while it was a draft, as the Host's JSON.
    #[serde(default)]
    pub answer: Option<String>,
    /// The issue it is a part of.
    #[serde(default)]
    pub part_of: Option<i64>,
    /// Its place among the parts, 1 first, once the person put them in order (card MOE-1611).
    #[serde(default)]
    pub part_pos: Option<i64>,
}

/// What [`Db::edit_card`] changes: only the fields that are given (card #1125). An empty `model` or `agent` clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardEdit {
    pub title: Option<String>,
    pub spec: Option<String>,
    pub urgent: Option<bool>,
    pub depends_on: Option<Vec<i64>>,
    pub model: Option<String>,
    pub agent: Option<String>,
}

/// How long a `building` card may have neither holder nor lease before the lease tick sends it back to the inbox
/// (seconds): room for a spawn whose lease write is still in flight.
pub const UNHELD_GRACE: i64 = 120;

/// SQL: the card's holder is a live (not archived) coordinator session. Such a card is the orchestrator's own work, not a worker's.
const LIVE_COORDINATOR_HOLDS: &str = "EXISTS (SELECT 1 FROM sessions s WHERE s.key = cards.session_key AND s.role = 'coordinator' AND s.archived = 0)";

/// The start queue of a project: its inbox cards in the order they start (card #737, ADR 0107). Queued cards go by `queue_pos`; a card that never
/// queued sorts after them, oldest first, which is the order Autopilot always had. An urgent card is not special here: the queue is the order.
pub fn queue_order(cards: &[Card]) -> Vec<i64> {
    let mut inbox: Vec<&Card> = cards.iter().filter(|c| c.lane == "inbox" && c.pack_id.is_none() && !c.draft).collect();
    inbox.sort_by_key(|c| (c.queue_pos.unwrap_or(i64::MAX), c.created_at, c.id));
    inbox.into_iter().map(|c| c.id).collect()
}

/// `order` with `id` moved to `place` (it joins if it was not there).
pub fn queue_placed(mut order: Vec<i64>, id: i64, place: QueuePlace) -> Vec<i64> {
    order.retain(|x| *x != id);
    match place {
        QueuePlace::End => order.push(id),
        QueuePlace::Next => order.insert(0, id),
    }
    order
}

/// `current` reordered so `ids` come first, in that order; ids that are not in `current` are skipped.
pub fn queue_reordered(current: &[i64], ids: &[i64]) -> Vec<i64> {
    let mut order: Vec<i64> = vec![];
    for id in ids.iter().chain(current.iter()) {
        if current.contains(id) && !order.contains(id) {
            order.push(*id);
        }
    }
    order
}

/// Where a card enters the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueuePlace {
    /// The end of the line.
    End,
    /// The top: the next free slot is its.
    Next,
}

/// A card sent back to the inbox, or paused, by the orchestrator or the user loses its worker's lease.
pub fn ends_lease_on_move(from: &str, to: &str) -> bool {
    matches!(to, "inbox" | "paused") && from != to
}

impl Card {
    /// How the card is written everywhere: `MOE-1099`.
    pub fn code(&self) -> String {
        moe_core::code::write(self.project_code.as_deref(), self.id)
    }

    /// The card as `Db::move_card` leaves it after a move without a lease epoch (a UI move): the same lane,
    /// note, timestamp and lease rules, computed in memory so the board shows the move before the write
    /// lands. `Err` for an unknown lane, as the database refuses it.
    pub fn moved(&self, lane: &str, note: Option<&str>, at: i64) -> Result<Card> {
        check_lane(lane)?;
        let mut c = self.clone();
        c.lane = lane.to_string();
        if let Some(n) = note {
            c.note = Some(n.to_string());
        }
        c.updated_at = at;
        if ends_lease_on_move(&self.lane, lane) {
            c.session_key = None;
            c.lease_until = None;
            c.lease_epoch += 1;
        } else if lane == "done" {
            c.lease_epoch += 1;
            c.lease_until = None;
        }
        Ok(c)
    }

    /// The card as [`Db::stop_worker_card`] leaves it: in `lane`, no holder, no lease, the epoch moved so the ended worker is fenced.
    pub fn stopped(&self, lane: &str, note: Option<&str>, at: i64) -> Result<Card> {
        let mut c = self.moved(lane, note, at)?;
        if !ends_lease_on_move(&self.lane, lane) {
            c.lease_epoch += 1;
        }
        c.session_key = None;
        c.lease_until = None;
        Ok(c)
    }

    /// The card as [`Db::pause_worker_card`] leaves it: back in the inbox with no holder or lease, the paused session remembered, first in line.
    pub fn paused(&self, session: &str, note: Option<&str>, at: i64, top: i64) -> Result<Card> {
        let mut c = self.stopped("inbox", note, at)?;
        c.paused_session = Some(session.to_string());
        c.queue_pos = Some(top);
        Ok(c)
    }

    /// Held by a worker (active lease) in `building` or `needs_you`: the WIP the limit and the
    /// board count. A worker blocked on the user keeps its session. `validating` and `ready`
    /// belong to Moe (gates, reviewer), so they free the slot while the lease row stays (fencing
    /// data untouched) and a bounce back to `building` still reaches the same worker: returning
    /// work is not new work, and no WIP check guards `board_move`. Existing validating leases
    /// need no upgrade: the count is derived from lane + lease on every read.
    pub fn in_wip(&self) -> bool {
        self.session_key.is_some() && matches!(self.lane.as_str(), "building" | "needs_you") && !self.orchestrator_holds()
    }

    /// The orchestrator does this card itself, with no worker: only [`Db::hold_for_coordinator`] leaves a holder with no lease clock in
    /// `building`. It is not a worker, so it takes no worker slot (card #1032).
    pub fn orchestrator_holds(&self) -> bool {
        self.lane == "building" && self.session_key.is_some() && self.lease_until.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NewCard {
    pub project: String,
    pub title: String,
    pub spec: String,
    pub lane: Option<String>,
    pub urgent: bool,
    pub external_id: Option<String>,
    pub note: Option<String>,
    pub budget_tokens: Option<i64>,
    pub model: Option<String>,
    pub agent: Option<String>,
}

/// A design frame a card implements (ADR 0028). `doc` is the .figcraft path.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CardFrame {
    pub card_id: i64,
    pub doc: String,
    pub frame: i64,
    pub name: String,
    pub page: String,
    /// Document revision seen when linked (`Outline::revision`).
    pub revision: u64,
    pub linked_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CardEvent {
    pub id: i64,
    pub card_id: i64,
    pub at: i64,
    /// decision | move | lease | gate | note
    pub kind: String,
    pub text: String,
    /// Who said it, in the words of [`comment::Comment::who`]. Empty: Moe's own line, or one from before it was kept.
    pub who: String,
    pub name: String,
}

const EVENT_COLS: &str = "id, card_id, at, kind, text, who, name";

fn event_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<CardEvent> {
    Ok(CardEvent { id: r.get(0)?, card_id: r.get(1)?, at: r.get(2)?, kind: r.get(3)?, text: r.get(4)?, who: r.get(5)?, name: r.get(6)? })
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS sessions(
  key TEXT PRIMARY KEY, agent TEXT NOT NULL, cwd TEXT NOT NULL, title TEXT NOT NULL DEFAULT '',
  level TEXT, model TEXT, effort TEXT, branch TEXT, parent TEXT,
  archived INTEGER NOT NULL DEFAULT 0, perm_mode TEXT NOT NULL DEFAULT 'default',
  last_activity INTEGER NOT NULL DEFAULT 0, ord INTEGER NOT NULL DEFAULT 0,
  role TEXT NOT NULL DEFAULT 'chat', card_id INTEGER, worktree TEXT, acp_id TEXT,
  last_seq INTEGER NOT NULL DEFAULT 0, profile_id TEXT, transcript TEXT NOT NULL DEFAULT '{}');
-- A session's items, in slices of CHUNK items (JSON arrays): a save rewrites only the slices that changed.
CREATE TABLE IF NOT EXISTS session_chunks(
  key TEXT NOT NULL, idx INTEGER NOT NULL, body TEXT NOT NULL, PRIMARY KEY(key, idx));
CREATE TABLE IF NOT EXISTS blobs(
  hash TEXT PRIMARY KEY, mime TEXT NOT NULL, bytes BLOB NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS settings(k TEXT PRIMARY KEY, v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS cards(
  id INTEGER PRIMARY KEY AUTOINCREMENT, project TEXT NOT NULL, title TEXT NOT NULL,
  spec TEXT NOT NULL DEFAULT '', lane TEXT NOT NULL DEFAULT 'inbox', urgent INTEGER NOT NULL DEFAULT 0,
  session_key TEXT, branch TEXT, worktree TEXT,
  lease_epoch INTEGER NOT NULL DEFAULT 0, lease_until INTEGER, heartbeat_at INTEGER,
  attempts INTEGER NOT NULL DEFAULT 0, heal_attempts INTEGER NOT NULL DEFAULT 0, budget_tokens INTEGER, spent_tokens INTEGER NOT NULL DEFAULT 0, agent_secs INTEGER NOT NULL DEFAULT 0,
  external_id TEXT UNIQUE, note TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
  pack_id INTEGER, bundle INTEGER NOT NULL DEFAULT 0, model TEXT, agent TEXT, queue_pos INTEGER, paused_session TEXT,
  issue INTEGER, person TEXT, public_spec INTEGER NOT NULL DEFAULT 0,
  draft INTEGER NOT NULL DEFAULT 0, answer TEXT, part_of INTEGER, part_pos INTEGER);
CREATE INDEX IF NOT EXISTS cards_project ON cards(project, lane);
CREATE TABLE IF NOT EXISTS card_events(
  id INTEGER PRIMARY KEY AUTOINCREMENT, card_id INTEGER NOT NULL, at INTEGER NOT NULL,
  kind TEXT NOT NULL, text TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS card_events_card ON card_events(card_id);
CREATE TABLE IF NOT EXISTS card_deps(
  card_id INTEGER NOT NULL,
  depends_on INTEGER NOT NULL,
  PRIMARY KEY (card_id, depends_on)
);
CREATE INDEX IF NOT EXISTS card_deps_dep ON card_deps(depends_on);
CREATE TABLE IF NOT EXISTS card_frames(
  card_id INTEGER NOT NULL, doc TEXT NOT NULL, frame INTEGER NOT NULL, name TEXT NOT NULL DEFAULT '',
  page TEXT NOT NULL DEFAULT '', revision INTEGER NOT NULL DEFAULT 0, linked_at INTEGER NOT NULL,
  PRIMARY KEY (card_id, doc, frame)
);
CREATE TABLE IF NOT EXISTS consequences(
  card_id INTEGER NOT NULL, kind TEXT NOT NULL, rev TEXT NOT NULL, report TEXT NOT NULL, at INTEGER NOT NULL,
  PRIMARY KEY (card_id, kind)
);
CREATE TABLE IF NOT EXISTS council_decisions(
  id INTEGER PRIMARY KEY AUTOINCREMENT, card_id INTEGER NOT NULL, project TEXT NOT NULL, at INTEGER NOT NULL,
  question TEXT NOT NULL, choice TEXT NOT NULL, record TEXT NOT NULL, overturned INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS council_project ON council_decisions(project, at);
CREATE TABLE IF NOT EXISTS bench_runs(
  id INTEGER PRIMARY KEY AUTOINCREMENT, suite_run TEXT NOT NULL, at INTEGER NOT NULL, task TEXT NOT NULL, agent TEXT NOT NULL,
  passed INTEGER NOT NULL, secs REAL NOT NULL, tokens INTEGER NOT NULL, cost REAL, turns INTEGER NOT NULL,
  moe_commit TEXT, note TEXT);
CREATE INDEX IF NOT EXISTS bench_task ON bench_runs(task, agent, at);
CREATE TABLE IF NOT EXISTS session_tokens (key TEXT PRIMARY KEY, token TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS personas(
  id INTEGER PRIMARY KEY AUTOINCREMENT, project TEXT NOT NULL, name TEXT NOT NULL, character TEXT NOT NULL,
  created_at INTEGER NOT NULL, last_used INTEGER NOT NULL DEFAULT 0, card_id INTEGER,
  lessons TEXT NOT NULL DEFAULT '[]', areas TEXT NOT NULL DEFAULT '{}', UNIQUE(project, name));
CREATE INDEX IF NOT EXISTS personas_card ON personas(card_id);
";

/// The `watchers` table (card #571, ADR 0070): one row per watcher, the body is the Host's JSON.
const WATCHERS_SCHEMA: &str = "CREATE TABLE IF NOT EXISTS watchers(
  id TEXT PRIMARY KEY, owner TEXT NOT NULL, project TEXT NOT NULL DEFAULT '', body TEXT NOT NULL, updated INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS watchers_owner ON watchers(owner);";

/// One step of the schema history. `MIGRATIONS[i]` takes a database from `user_version` i to i+1, so
/// a step's number is its position and cannot be claimed twice. To change the schema, append ONE
/// entry at the end; never edit, reorder or remove an existing entry (databases already past it
/// would not rerun it). If two branches both append, git conflicts on the tail: keep both entries,
/// in merge order. Every step must be safe to run on a database that already has its effect.
type Migration = fn(&Connection) -> Result<()>;

const MIGRATIONS: &[Migration] = &[
    // 0 -> 1: schema + `profile_id` + `heal_attempts` applied once (before it, every open re-ran them).
    |conn| {
        conn.execute_batch(SCHEMA)?;
        add_column(conn, "sessions", "profile_id", "TEXT")?;
        add_column(conn, "cards", "heal_attempts", "INTEGER NOT NULL DEFAULT 0")
    },
    // 1 -> 2: `cards.agent_secs` (card #273).
    |conn| add_column(conn, "cards", "agent_secs", "INTEGER NOT NULL DEFAULT 0"),
    // 2 -> 3: `spent_session_key` + `spent_session_tokens`, the per-session baseline of the card's token spend.
    |conn| {
        add_column(conn, "cards", "spent_session_key", "TEXT")?;
        add_column(conn, "cards", "spent_session_tokens", "INTEGER NOT NULL DEFAULT 0")?;
        // Once, on upgrade: before this, `spent_tokens` held the holder session's cumulative usage,
        // so that session's baseline is the current spend (else its next report is added twice).
        conn.execute("UPDATE cards SET spent_session_key = session_key, spent_session_tokens = spent_tokens WHERE session_key IS NOT NULL AND spent_session_key IS NULL", [])?;
        Ok(())
    },
    // 3 -> 4: `session_tokens`, the secret each session proves itself to the sessions MCP with (card #287).
    |conn| {
        conn.execute_batch("CREATE TABLE IF NOT EXISTS session_tokens (key TEXT PRIMARY KEY, token TEXT NOT NULL);")?;
        Ok(())
    },
    // 4 -> 5: compressed slices and images as files (card #300, ADR 0045). The format change itself is
    // lazy (new writes are compressed, old rows still read); this step only records that the background
    // migration is pending, inside the transaction that follows the backup.
    |conn| {
        conn.execute("INSERT OR IGNORE INTO settings(k, v) VALUES('zstd_migration', 'pending')", [])?;
        Ok(())
    },
    // 5 -> 6: `personas`, the per-project worker characters and what they learned (card #293, ADR 0046). Additive.
    |conn| {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS personas(
               id INTEGER PRIMARY KEY AUTOINCREMENT, project TEXT NOT NULL, name TEXT NOT NULL, character TEXT NOT NULL,
               created_at INTEGER NOT NULL, last_used INTEGER NOT NULL DEFAULT 0, card_id INTEGER,
               lessons TEXT NOT NULL DEFAULT '[]', areas TEXT NOT NULL DEFAULT '{}', UNIQUE(project, name));
             CREATE INDEX IF NOT EXISTS personas_card ON personas(card_id);",
        )?;
        Ok(())
    },
    // 6 -> 7: `devices` (paired remote devices, token hashes only) and the append-only `audit_log` (card #489, ADR 0049 section 7, ADR 0064). Additive.
    |conn| {
        conn.execute_batch(devices::SCHEMA)?;
        Ok(())
    },
    // 7 -> 8: `adr_reservations`, the ADR numbers handed out and not yet in the base branch (card #572). Additive.
    |conn| {
        conn.execute_batch(ADR_SCHEMA)?;
        Ok(())
    },
    // 8 -> 9: `watchers`, the persisted target+trigger+action records of the Host's watcher module (card #571, ADR 0070). Additive; the
    // old `github_check_watches` setting is imported by the Host once and left in place.
    |conn| {
        conn.execute_batch(WATCHERS_SCHEMA)?;
        Ok(())
    },
    // 9 -> 10: `cards.pack_id` and `cards.bundle` (card #696, ADR 0095). Additive: every existing card keeps pack_id NULL and bundle 0, so it
    // behaves as before; only the orchestrator's `board_bundle` makes a bundle.
    |conn| {
        add_column(conn, "cards", "pack_id", "INTEGER")?;
        add_column(conn, "cards", "bundle", "INTEGER NOT NULL DEFAULT 0")?;
        conn.execute_batch("CREATE INDEX IF NOT EXISTS cards_pack ON cards(pack_id);")?;
        Ok(())
    },
    // 10 -> 11: `cards.model` and `cards.agent` (card #745, ADR 0106). Additive: every existing card keeps NULL, so its worker follows the
    // project's pick as before.
    |conn| {
        add_column(conn, "cards", "model", "TEXT")?;
        add_column(conn, "cards", "agent", "TEXT")
    },
    // 11 -> 12: `cards.queue_pos` and `cards.paused_session` (card #737, ADR 0107). Additive: NULL for every existing card, which then sorts
    // after the queued ones by age, as Autopilot always picked.
    |conn| {
        add_column(conn, "cards", "queue_pos", "INTEGER")?;
        add_column(conn, "cards", "paused_session", "TEXT")
    },
    // 12 -> 13: `project_codes`, the letters of `MOE-1099` (card #1123). Additive: every project with a card gets one. The one with the
    // most cards chooses first, the oldest on a tie: a leftover entry of a few cards must not take the code of the project people work on.
    |conn| {
        conn.execute_batch(CODES_SCHEMA)?;
        let projects = conn.prepare("SELECT project FROM cards GROUP BY project ORDER BY COUNT(*) DESC, MIN(id)")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        projects.iter().try_for_each(|p| ensure_code(conn, p).map(|_| ()))
    },
    // 13 -> 14: `cards.issue`, `cards.person`, `cards.public_spec`, `github_boards` and `github_cards` (card MOE-1160, ADR 0146). Additive:
    // every existing card has no issue and no person, and its spec is private.
    github::create,
    // 14 -> 15: the few design matches among the log of every card (card MOE-1308): the board looks for them at each change, and read the
    // whole log to find them.
    design_index,
    // 15 -> 16: the Views the agents saved, by project (card MOE-1351): most are in conversations that are archived, which nobody reads whole
    // to find them.
    views_table,
    // 16 -> 17: the Views of the tests Moe ran (card MOE-1318): which ones they are, and the commit that was tested.
    |conn| {
        add_column(conn, "views", "ran", "INTEGER NOT NULL DEFAULT 0")?;
        add_column(conn, "views", "commit_id", "TEXT NOT NULL DEFAULT ''")
    },
    // 17 -> 18: `sessions.contract`, what an agent that another one made may change (card MOE-1522). Additive: the others have none.
    |conn| add_column(conn, "sessions", "contract", "TEXT"),
    // 18 -> 19: `cards.draft`, `cards.answer`, `cards.part_of` (card MOE-1588). Additive: no existing card is a draft nor a part.
    |conn| {
        add_column(conn, "cards", "draft", "INTEGER NOT NULL DEFAULT 0")?;
        add_column(conn, "cards", "answer", "TEXT")?;
        add_column(conn, "cards", "part_of", "INTEGER")
    },
    // 19 -> 20: `cards.part_pos` (card MOE-1611). Additive: the parts of every issue stay in the order of their numbers.
    |conn| add_column(conn, "cards", "part_pos", "INTEGER"),
    // 20 -> 21: `card_comments` and `card_members` (card MOE-1590). Additive: no issue has a comment or a mark, and the log stays as it was.
    |conn| {
        conn.execute_batch(comment::SCHEMA)?;
        Ok(())
    },
    // 21 -> 22: `review_rounds`, `card_reviews`, `review_tests` and what a comment of a review has more (card MOE-1591). Additive: no issue has
    // a round, a comment that exists is of none, and the notes stay as they were.
    |conn| {
        conn.execute_batch(review::SCHEMA)?;
        comment::REVIEW_COLS.iter().try_for_each(|(col, decl)| add_column(conn, "card_comments", col, decl))
    },
    // 22 -> 23: `moves`, the conversations that go to another computer or came from one (card MOE-1610). Additive: none of them does.
    |conn| {
        conn.execute_batch(moves::SCHEMA)?;
        Ok(())
    },
    // 23 -> 24: who said each line of a card's log. Of those from before, two kinds say it: the record of a read diff, which the orchestrator
    // alone writes, and the note a card goes to its validation with, which is of who works on it.
    |conn| {
        add_column(conn, "card_events", "who", "TEXT NOT NULL DEFAULT ''")?;
        add_column(conn, "card_events", "name", "TEXT NOT NULL DEFAULT ''")?;
        conn.execute("UPDATE card_events SET who = 'orchestrator' WHERE who = '' AND kind = 'decision' AND lower(text) LIKE ?1 || '%'", [moe_core::consequences::READ_MARK])?;
        conn.execute(
            "UPDATE card_events SET who = 'agent', name = COALESCE((SELECT name FROM personas WHERE personas.card_id = card_events.card_id LIMIT 1), '')
             WHERE who = '' AND kind = 'move' AND text LIKE 'building → validating: %'",
            [],
        )?;
        Ok(())
    },
];

fn views_table(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS views(id INTEGER PRIMARY KEY, project TEXT NOT NULL, session_key TEXT NOT NULL, title TEXT NOT NULL, author TEXT NOT NULL, at INTEGER NOT NULL, steps TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS views_project ON views(project, id);",
    )?;
    Ok(())
}

const VIEW_SELECT: &str = "SELECT id, session_key, title, author, at, steps, ran, commit_id FROM views";

fn view_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ViewRow> {
    Ok(ViewRow { id: r.get(0)?, session_key: r.get(1)?, title: r.get(2)?, author: r.get(3)?, at: r.get(4)?, steps: r.get(5)?, ran: r.get(6)?, commit: r.get(7)? })
}

/// A saved View: `steps` is the Host's JSON, with each picture by its hash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewRow {
    pub id: i64,
    pub session_key: String,
    pub title: String,
    pub author: String,
    pub at: i64,
    pub steps: String,
    /// Moe ran it: a later run of the same test takes its place.
    pub ran: bool,
    pub commit: String,
}

fn design_index(conn: &Connection) -> Result<()> {
    conn.execute_batch(&format!("CREATE INDEX IF NOT EXISTS card_events_design ON card_events(card_id) WHERE {};", kind_and_prefix("decision", DESIGN_MATCH)))?;
    Ok(())
}

/// What a "decision" that compares a card with its design starts with.
pub const DESIGN_MATCH: &str = "Design match:";

/// The query of [`Db::events_of_kind`] for `n` cards. The index of the design matches is named: left to choose, SQLite may take the one of
/// every event of the cards.
fn events_of_kind_sql(n: usize, kind: &str, prefix: &str) -> String {
    let by = if (kind, prefix) == ("decision", DESIGN_MATCH) { " INDEXED BY card_events_design" } else { "" };
    format!("SELECT {EVENT_COLS} FROM card_events{by} WHERE card_id IN ({}) AND {} ORDER BY id", placeholders(n), kind_and_prefix(kind, prefix))
}

/// A condition written out: SQLite takes a partial index only when the query has its very words, not parameters.
fn kind_and_prefix(kind: &str, prefix: &str) -> String {
    let text = |s: &str| format!("'{}'", s.replace('\'', "''"));
    format!("kind = {} AND substr(text, 1, {}) = {}", text(kind), prefix.chars().count(), text(prefix))
}

const CODES_SCHEMA: &str = "CREATE TABLE IF NOT EXISTS project_codes(project TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE);";

fn codes(conn: &Connection) -> Result<BTreeMap<String, String>> {
    Ok(conn.prepare("SELECT project, code FROM project_codes")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
}

/// The project's code, chosen from its folder's name the first time.
fn ensure_code(conn: &Connection, project: &str) -> Result<String> {
    let have = codes(conn)?;
    if let Some(c) = have.get(project) {
        return Ok(c.clone());
    }
    let name = project.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default();
    let code = moe_core::code::suggest(name, |c| have.values().any(|t| t == c));
    // Another connection (a plugin's) may have chosen since the read: UNIQUE refuses the clash, and the caller sees the error.
    conn.execute("INSERT INTO project_codes(project, code) VALUES(?1, ?2)", params![project, code])?;
    tracing::info!(project, code, "project code chosen");
    Ok(code)
}

/// The ADR numbers a project has handed out (card #572): one row per number, so two calls can never share one.
const ADR_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS adr_reservations(
  project TEXT NOT NULL, number INTEGER NOT NULL, card_id INTEGER, title TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL, PRIMARY KEY(project, number));
";

/// The `user_version` that introduced compressed rows and object files.
const ZSTD_VERSION: i64 = 5;

/// The `user_version` of a fully migrated database: the number of steps.
const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

/// Ids per `IN (...)` query: under SQLite's bound-variable limit on every build.
const IN_CHUNK: usize = 500;

/// Tokens to add for a session report: same session → growth since the last report; a new session
/// → everything it used so far (it started from 0 on this card). Never negative.
fn session_delta(prev_key: Option<&str>, prev_tokens: i64, key: &str, tokens: i64) -> i64 {
    let base = if prev_key == Some(key) { prev_tokens } else { 0 };
    (tokens - base).max(0)
}

fn placeholders(n: usize) -> String {
    vec!["?"; n].join(",")
}

/// Adds the column unless the table has it (no failing ALTER on every open).
fn add_column(conn: &Connection, table: &str, col: &str, decl: &str) -> Result<()> {
    let have = conn.prepare(&format!("PRAGMA table_info({table})"))?.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if !have.iter().any(|c| c == col) {
        conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {col} {decl}"), [])?;
    }
    Ok(())
}

/// Applies `steps[from..]` in order, stamping `user_version` after each (inside the caller's transaction).
fn run_steps(conn: &Connection, steps: &[Migration], from: i64) -> Result<()> {
    for (i, step) in steps.iter().enumerate().skip(from.max(0) as usize) {
        step(conn)?;
        conn.pragma_update(None, "user_version", i as i64 + 1)?;
        tracing::debug!(version = i + 1, "database migration step applied");
    }
    Ok(())
}

fn backup_before_gating(conn: &Connection, path: &Path) -> Option<PathBuf> {
    let dir = path.parent().unwrap_or(Path::new(".")).join("backups");
    let file = dir.join(format!("moe-pre-user-version-{}.db", now()));
    let r = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|()| conn.execute("VACUUM INTO ?1", [file.to_string_lossy()]).map(|_| ()).map_err(|e| e.to_string()));
    match r {
        Ok(()) => {
            tracing::info!(path = %file.display(), "database copied before the first schema-version gated open");
            Some(file)
        }
        Err(e) => {
            tracing::warn!(error = %e, "database backup before the schema gating failed; continuing (the migration only adds missing pieces)");
            None
        }
    }
}

/// How many `moe-pre-user-version-<ts>.db` copies stay in `backups/` (card #317).
const KEEP_BACKUPS: usize = 2;

/// The timestamp of a file named exactly `moe-pre-user-version-<digits>.db`.
fn backup_timestamp(name: &str) -> Option<i64> {
    let ts = name.strip_prefix("moe-pre-user-version-")?.strip_suffix(".db")?;
    if ts.is_empty() || !ts.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    ts.parse().ok()
}

/// Deletes the older `moe-pre-user-version-<ts>.db` copies next to `current`, keeping `keep` files:
/// `current` (never deleted, whatever its name sorts as) and the newest others by the timestamp in
/// the name. Other files, directories and symlinks are never touched. A failure is logged, never
/// returned. With `dry_run` it only logs what it would remove.
fn prune_backups(current: &Path, keep: usize, dry_run: bool) {
    let Some(dir) = current.parent() else { return };
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            tracing::warn!(error = %e, dir = %dir.display(), "backup prune: cannot list the backups dir");
            return;
        }
    };
    let mut others: Vec<(i64, PathBuf, u64)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path == current {
            continue;
        }
        let Some(ts) = path.file_name().and_then(|n| n.to_str()).and_then(backup_timestamp) else { continue };
        // symlink_metadata: a symlink reports as a symlink, so it is skipped, never followed.
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if meta.is_file() {
            others.push((ts, path, meta.len()));
        }
    }
    others.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let (mut freed, mut removed) = (0u64, 0usize);
    for (_, path, len) in others.into_iter().skip(keep.saturating_sub(1)) {
        if dry_run {
            tracing::info!(path = %path.display(), bytes = len, "backup prune (dry run): would remove");
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                tracing::info!(path = %path.display(), bytes = len, "old pre-migration backup removed");
                freed += len;
                removed += 1;
            }
            Err(e) => tracing::warn!(error = %e, path = %path.display(), "backup prune: could not remove; continuing"),
        }
    }
    if removed > 0 {
        tracing::info!(removed, bytes_freed = freed, "old pre-migration backups pruned");
    }
}

mod bundle;
pub mod comment;
pub mod moves;
pub mod review;
mod draft;
mod github;
pub use draft::draft_refusal;
pub use github::GithubRow;
pub use bundle::{MAX_MEMBERS, SPEC_MARK, compose_spec, member_move_refusal};

const CARD_COLS: &str = "id, project, title, spec, lane, urgent, session_key, branch, worktree, lease_epoch, lease_until, heartbeat_at, attempts, budget_tokens, spent_tokens, external_id, note, created_at, updated_at, heal_attempts, agent_secs, pack_id, bundle, model, agent, queue_pos, paused_session, (SELECT code FROM project_codes p WHERE p.project = cards.project), issue, person, public_spec, draft, answer, part_of, part_pos";

fn card_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Card> {
    Ok(Card {
        id: r.get(0)?,
        project: r.get(1)?,
        title: r.get(2)?,
        spec: r.get(3)?,
        lane: r.get(4)?,
        urgent: r.get(5)?,
        session_key: r.get(6)?,
        branch: r.get(7)?,
        worktree: r.get(8)?,
        lease_epoch: r.get(9)?,
        lease_until: r.get(10)?,
        heartbeat_at: r.get(11)?,
        attempts: r.get(12)?,
        budget_tokens: r.get(13)?,
        spent_tokens: r.get(14)?,
        external_id: r.get(15)?,
        note: r.get(16)?,
        created_at: r.get(17)?,
        updated_at: r.get(18)?,
        heal_attempts: r.get(19)?,
        agent_secs: r.get(20)?,
        pack_id: r.get(21)?,
        bundle: r.get(22)?,
        model: r.get(23)?,
        agent: r.get(24)?,
        queue_pos: r.get(25)?,
        paused_session: r.get(26)?,
        project_code: r.get(27)?,
        issue: r.get(28)?,
        person: r.get(29)?,
        public_spec: r.get(30)?,
        draft: r.get(31)?,
        answer: r.get(32)?,
        part_of: r.get(33)?,
        part_pos: r.get(34)?,
    })
}

fn check_lane(lane: &str) -> Result<()> {
    if LANES.contains(&lane) { Ok(()) } else { Err(DbError::BadLane { lane: lane.into() }) }
}

/// One decision of the FSD council (ADR 0029).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CouncilDecision {
    pub id: i64,
    pub card_id: i64,
    pub at: i64,
    pub question: String,
    pub choice: String,
    pub record: String,
    pub overturned: bool,
}

/// How long `Db::open` keeps trying while the database is busy.
const OPEN_PATIENCE: Duration = Duration::from_secs(30);

pub struct Db {
    conn: Connection,
    /// Image files (`<data dir>/objects`); None for an in-memory store, whose images stay in `blobs`.
    objects: Option<objects::Objects>,
    /// Where the next background blob batch resumes (rows that failed are skipped, not retried in a loop).
    blob_cursor: String,
}

/// Adds every run of exactly 64 lowercase hex digits in `text` to `out`. All the history goes through here at every launch, so it looks at one
/// byte in 64, which no such run gets past, and around it only when it is a digit.
fn scan_hashes(text: &str, out: &mut std::collections::HashSet<String>) {
    let b = text.as_bytes();
    let hex = |c: &u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
    let mut at = 63;
    while let Some(c) = b.get(at) {
        if hex(c) {
            let start = b[..at].iter().rposition(|c| !hex(c)).map_or(0, |i| i + 1);
            let end = b[at..].iter().position(|c| !hex(c)).map_or(b.len(), |i| at + i);
            if end - start == 64 {
                out.insert(text[start..end].to_string());
            }
            at = end;
        }
        at += 64;
    }
}

/// The object store next to the database file.
fn objects_beside(path: &Path) -> Option<objects::Objects> {
    Some(objects::Objects::new(path.parent()?.join("objects")))
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        forbid_real_data_dir(path);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // One busy wait is not always enough (card MOE-1178): on a loaded machine the last connection to close checkpoints the WAL
        // under an exclusive lock for longer than that, and SQLite refuses some lock upgrades at once, without calling the busy
        // handler. Opening is idempotent, so it starts over. `backup` outlives the tries: a pending migration copies the data once.
        let mut backup = None;
        let give_up = std::time::Instant::now() + OPEN_PATIENCE;
        let mut pause = Duration::from_millis(10);
        loop {
            match Self::try_open(path, &mut backup) {
                Err(DbError::Sqlite(e)) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) && std::time::Instant::now() < give_up => {
                    tracing::warn!(path = %path.display(), error = %e, ?pause, "database busy while opening; trying again");
                    std::thread::sleep(pause);
                    pause = (pause * 2).min(Duration::from_millis(500));
                }
                r => return r,
            }
        }
    }

    fn try_open(path: &Path, backup: &mut Option<PathBuf>) -> Result<Self> {
        let conn = Connection::open(path)?;
        // The write path keeps the busy wait: one writer at a time, the others queue up to 5 s.
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // WAL + synchronous=NORMAL: a commit is not fsynced, only the checkpoint is. An app crash loses
        // nothing; a power loss or OS crash may lose the last commits (a few seconds), never corrupts
        // the file. Acceptable here: sessions are re-saved at every turn end (ADR 0040).
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // The WAL file shrinks back to ~16 MB after a checkpoint that follows a big save.
        conn.pragma_update(None, "journal_size_limit", 16 * 1024 * 1024)?;
        Self::migrate(&conn, path, backup)?;
        tracing::debug!(path = %path.display(), "db open");
        let db = Db { conn, objects: objects_beside(path), blob_cursor: String::new() };
        db.migrate_frame_fingerprints()?;
        // Only now, with the migration committed and the open complete (card #317).
        if let Some(file) = backup {
            prune_backups(file, KEEP_BACKUPS, std::env::var_os("MOE_BACKUP_PRUNE_DRY_RUN").is_some());
        }
        Ok(db)
    }

    /// Opens a connection that cannot write. In WAL, readers do not wait for the writer, so the UI
    /// reads through this one and never queues behind a write's busy wait (ADR 0040). The file must
    /// already exist and be migrated (a `Db::open` came first).
    pub fn open_read_only(path: &Path) -> Result<Self> {
        use rusqlite::OpenFlags;
        forbid_real_data_dir(path);
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        Ok(Db { conn, objects: objects_beside(path), blob_cursor: String::new() })
    }

    pub fn open_read_only_default() -> Result<Self> {
        Self::open_read_only(&default_path())
    }

    /// Runs the pending `MIGRATIONS` once per database: `user_version` records it, so the
    /// next opens (one per plugin host, per writer thread) skip it. A database that already holds
    /// data is copied to `backups/` before its first gated open.
    /// Leaves in `backup` the copy this open wrote, if any; one already there (an earlier try) is kept.
    fn migrate(conn: &Connection, path: &Path, backup: &mut Option<PathBuf>) -> Result<()> {
        let version = |c: &Connection| c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0));
        if version(conn)? >= SCHEMA_VERSION {
            return Ok(());
        }
        let has_data = conn.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'sessions'", [], |r| r.get::<_, i64>(0))? > 0;
        if has_data && backup.is_none() {
            *backup = backup_before_gating(conn, path);
        }
        // Another process may open at the same moment: whoever gets the lock first migrates.
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let r = (|| -> Result<()> {
            if version(conn)? >= SCHEMA_VERSION {
                return Ok(());
            }
            let from = version(conn)?;
            run_steps(conn, MIGRATIONS, from)?;
            // The background zstd migration deletes rows only once this copy exists (card #300).
            if let (Some(file), true) = (backup.as_ref(), from < ZSTD_VERSION) {
                conn.execute("INSERT OR REPLACE INTO settings(k, v) VALUES('zstd_backup', ?1)", [file.display().to_string()])?;
            }
            tracing::info!(version = SCHEMA_VERSION, "database schema applied");
            Ok(())
        })();
        match r {
            Ok(()) => conn.execute_batch("COMMIT")?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(e);
            }
        }
        Ok(())
    }

    /// Once: links made before per-frame fingerprints hold the document hash in `revision`. Zero
    /// means "unknown", so the next design sync adopts a fingerprint as the baseline instead of
    /// reporting every such card as changed.
    fn migrate_frame_fingerprints(&self) -> Result<()> {
        const DONE: &str = "migrated:card_frames_fingerprint";
        if self.setting(DONE)?.is_none() {
            let n = self.conn.execute("UPDATE card_frames SET revision = 0", [])?;
            self.set_setting(DONE, "1")?;
            tracing::info!(links = n, "card frame revisions reset to adopt per-frame fingerprints");
        }
        Ok(())
    }

    pub fn open_default() -> Result<Self> {
        Self::open(&default_path())
    }

    /// An in-memory store, for tests.
    pub fn memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch(devices::SCHEMA)?;
        conn.execute_batch(ADR_SCHEMA)?;
        conn.execute_batch(WATCHERS_SCHEMA)?;
        conn.execute_batch(CODES_SCHEMA)?;
        github::create(&conn)?;
        design_index(&conn)?;
        MIGRATIONS[15..].iter().try_for_each(|step| step(&conn))?;
        Ok(Db { conn, objects: None, blob_cursor: String::new() })
    }

    // ---- settings -------------------------------------------------------------

    pub fn setting(&self, k: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT v FROM settings WHERE k = ?1", [k], |r| r.get(0)).optional()?)
    }

    /// Every setting whose value is at most `max_len` bytes (flags, picks, names; not blobs such as queues).
    pub fn settings_small(&self, max_len: i64) -> Result<Vec<(String, String)>> {
        let mut st = self.conn.prepare("SELECT k, v FROM settings WHERE length(v) <= ?1")?;
        let rows = st.query_map([max_len], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn set_setting(&self, k: &str, v: &str) -> Result<()> {
        self.conn.execute("INSERT INTO settings(k, v) VALUES(?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v", params![k, v])?;
        Ok(())
    }

    // ---- watchers (card #571, ADR 0070) ------------------------------------------

    /// Every watcher row as (id, body); the body is the Host's JSON of the record, opaque here.
    pub fn watchers_all(&self) -> Result<Vec<(String, String)>> {
        let mut st = self.conn.prepare("SELECT id, body FROM watchers ORDER BY updated, id")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// Inserts or replaces one watcher row.
    pub fn watcher_put(&self, id: &str, owner: &str, project: &str, body: &str, updated: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO watchers(id, owner, project, body, updated) VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET owner = excluded.owner, project = excluded.project, body = excluded.body, updated = excluded.updated",
            params![id, owner, project, body, updated],
        )?;
        Ok(())
    }

    /// Keeps a View of this project; its `id` is the database's.
    pub fn view_put(&self, project: &str, v: &ViewRow) -> Result<()> {
        if v.ran {
            self.conn.execute("DELETE FROM views WHERE project = ?1 AND title = ?2 AND ran = 1", params![project, v.title])?;
        }
        self.conn.execute(
            "INSERT INTO views(project, session_key, title, author, at, steps, ran, commit_id) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![project, v.session_key, v.title, v.author, v.at, v.steps, v.ran, v.commit],
        )?;
        Ok(())
    }

    /// The last `most` Views of a project, the newest first.
    pub fn views_of(&self, project: &str, most: usize) -> Result<Vec<ViewRow>> {
        let mut st = self.conn.prepare(&format!("{VIEW_SELECT} WHERE project = ?1 ORDER BY id DESC LIMIT ?2"))?;
        let rows = st.query_map(params![project, most as i64], view_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn view(&self, project: &str, id: i64) -> Result<Option<ViewRow>> {
        Ok(self.conn.query_row(&format!("{VIEW_SELECT} WHERE project = ?1 AND id = ?2"), params![project, id], view_row).optional()?)
    }

    /// Takes one away, and says whose session it was of. Its pictures go with the next [`Db::gc_blobs`], unless something else has them.
    pub fn view_delete(&self, project: &str, id: i64) -> Result<Option<String>> {
        let sql = "DELETE FROM views WHERE project = ?1 AND id = ?2 RETURNING session_key";
        Ok(self.conn.query_row(sql, params![project, id], |r| r.get(0)).optional()?)
    }

    pub fn watcher_delete(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM watchers WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Adds `delta` to an integer setting in one statement, so parallel writers never lose an update.
    pub fn add_to_setting(&self, k: &str, delta: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings(k, v) VALUES(?1, CAST(?2 AS TEXT)) ON CONFLICT(k) DO UPDATE SET v = CAST(CAST(v AS INTEGER) + ?2 AS TEXT)",
            params![k, delta],
        )?;
        Ok(())
    }

    // ---- sessions -------------------------------------------------------------

    /// Stores `s` with its items inline in `transcript`; any chunked items of the key are dropped.
    pub fn save_session(&self, s: &SessionRow) -> Result<()> {
        self.conn.execute("DELETE FROM session_chunks WHERE key = ?1", [&s.key])?;
        Self::insert_session(&self.conn, s)
    }

    fn insert_session(conn: &Connection, s: &SessionRow) -> Result<()> {
        let transcript = codec::compress(&s.transcript)?;
        conn.execute(
            "INSERT INTO sessions(key, agent, cwd, title, level, model, effort, branch, parent, archived, perm_mode, last_activity, role, card_id, worktree, acp_id, last_seq, profile_id, transcript, contract)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
             ON CONFLICT(key) DO UPDATE SET agent = excluded.agent, cwd = excluded.cwd, title = excluded.title, level = excluded.level,
               model = excluded.model, effort = excluded.effort, branch = excluded.branch, parent = excluded.parent, archived = excluded.archived,
               perm_mode = excluded.perm_mode, last_activity = excluded.last_activity, role = excluded.role, card_id = excluded.card_id,
               worktree = excluded.worktree, acp_id = excluded.acp_id, last_seq = excluded.last_seq, profile_id = excluded.profile_id, transcript = excluded.transcript,
               contract = excluded.contract",
            params![
                s.key, s.agent, s.cwd, s.title, s.level, s.model, s.effort, s.branch, s.parent, s.archived, s.perm_mode, s.last_activity, s.role, s.card_id,
                s.worktree, s.acp_id, s.last_seq, s.profile_id, transcript, s.contract
            ],
        )?;
        Ok(())
    }

    /// Updates the row-level columns of an existing session (title, archived, model, parent...) and
    /// nothing else: not the transcript, not `acp_id` or `last_seq` (they go with it), never the
    /// chunks. For a session whose transcript is not in memory yet. Returns whether the row exists.
    pub fn update_session_row(&self, s: &SessionRow) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE sessions SET agent = ?2, cwd = ?3, title = ?4, level = ?5, model = ?6, effort = ?7, branch = ?8, parent = ?9, archived = ?10,
               perm_mode = ?11, last_activity = ?12, role = ?13, card_id = ?14, worktree = ?15, profile_id = ?16, contract = ?17 WHERE key = ?1",
            params![s.key, s.agent, s.cwd, s.title, s.level, s.model, s.effort, s.branch, s.parent, s.archived, s.perm_mode, s.last_activity, s.role, s.card_id, s.worktree, s.profile_id, s.contract],
        )?;
        Ok(n > 0)
    }

    /// `update_session_row` for many sessions in ONE transaction (card #333: quitting wrote one
    /// transaction per session, 894 of them). A row is written only when a column differs
    /// (`IS NOT` is null-safe), so unchanged sessions cost a lookup and no write. All or nothing:
    /// a crash or error leaves every row as it was. Returns how many rows were actually changed.
    pub fn update_session_rows(&mut self, rows: &[SessionRow]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut changed = 0;
        {
            let mut st = tx.prepare_cached(
                "UPDATE sessions SET agent = ?2, cwd = ?3, title = ?4, level = ?5, model = ?6, effort = ?7, branch = ?8, parent = ?9, archived = ?10,
                   perm_mode = ?11, last_activity = ?12, role = ?13, card_id = ?14, worktree = ?15, profile_id = ?16, contract = ?17
                 WHERE key = ?1 AND (agent IS NOT ?2 OR cwd IS NOT ?3 OR title IS NOT ?4 OR level IS NOT ?5 OR model IS NOT ?6 OR effort IS NOT ?7
                   OR branch IS NOT ?8 OR parent IS NOT ?9 OR archived IS NOT ?10 OR perm_mode IS NOT ?11 OR last_activity IS NOT ?12 OR role IS NOT ?13
                   OR card_id IS NOT ?14 OR worktree IS NOT ?15 OR profile_id IS NOT ?16 OR contract IS NOT ?17)",
            )?;
            for s in rows {
                changed += st.execute(params![
                    s.key, s.agent, s.cwd, s.title, s.level, s.model, s.effort, s.branch, s.parent, s.archived, s.perm_mode, s.last_activity, s.role, s.card_id,
                    s.worktree, s.profile_id, s.contract
                ])?;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    /// Saves the session row and its image blobs (`hash, mime, bytes`) in one transaction, so
    /// a crash never leaves a transcript pointing at a blob that was not written.
    pub fn save_session_with_blobs(&mut self, s: &SessionRow, blobs: &[(&str, &str, &[u8])]) -> Result<()> {
        self.save_session_chunked(s, blobs, &[], None)
    }

    /// Like `save_session_with_blobs`, but the items live in `session_chunks`: writes the
    /// `changed` slices `(idx, json)` and drops the slices past `total` (the new slice count).
    /// `total: None` means the items are inline in `s.transcript`: every slice is dropped.
    pub fn save_session_chunked(&mut self, s: &SessionRow, blobs: &[(&str, &str, &[u8])], changed: &[(usize, &str)], total: Option<usize>) -> Result<()> {
        // Images go to files first: a crash before the commit leaves an unreferenced file the GC removes.
        // A file that cannot be written stays in `blobs`, so the transcript never points at nothing.
        let in_rows = self.put_objects(blobs);
        let compressed = changed.iter().map(|(i, body)| Ok((*i, codec::compress(body)?))).collect::<std::io::Result<Vec<_>>>()?;
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare_cached("INSERT OR IGNORE INTO blobs(hash, mime, bytes, created_at) VALUES(?1, ?2, ?3, ?4)")?;
            for (h, m, b) in &in_rows {
                st.execute(params![h, m, b, now()])?;
            }
            let mut up = tx.prepare_cached("INSERT INTO session_chunks(key, idx, body) VALUES(?1, ?2, ?3) ON CONFLICT(key, idx) DO UPDATE SET body = excluded.body")?;
            for (i, body) in &compressed {
                up.execute(params![s.key, *i as i64, body])?;
            }
        }
        tx.execute("DELETE FROM session_chunks WHERE key = ?1 AND idx >= ?2", params![s.key, total.unwrap_or(0) as i64])?;
        Self::insert_session(&tx, s)?;
        tx.commit()?;
        Ok(())
    }

    /// A consistent copy of the whole database in a new file (`VACUUM INTO`); fails if `path` exists.
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        self.conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
        Ok(())
    }

    /// Every session's item slices, in order, by session key.
    pub fn all_chunks(&self) -> Result<std::collections::HashMap<String, Vec<String>>> {
        let mut out: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
        let mut st = self.conn.prepare("SELECT key, body FROM session_chunks ORDER BY key, idx")?;
        for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, codec::column_text(r, 1)?)))? {
            let (k, b) = row?;
            out.entry(k).or_default().push(b);
        }
        Ok(out)
    }

    /// For each of `keys` that exists: the row's part of the transcript and its item slices in order.
    pub fn transcript_parts(&self, keys: &[String]) -> Result<Vec<(String, String, Vec<String>)>> {
        let mut row = self.conn.prepare("SELECT transcript FROM sessions WHERE key = ?1")?;
        let mut slices = self.conn.prepare("SELECT body FROM session_chunks WHERE key = ?1 ORDER BY idx")?;
        let mut out = vec![];
        for k in keys {
            let Some(t) = row.query_row([k], |r| codec::column_text(r, 0)).optional()? else { continue };
            let bodies = slices.query_map([k], |r| codec::column_text(r, 0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            out.push((k.clone(), t, bodies));
        }
        Ok(out)
    }

    /// Test support: rewrites the row's transcript (`row`) and the given slices of `key` as plain TEXT,
    /// the way builds before the zstd change stored them (ADR 0045), so a read can be tested against both formats.
    #[doc(hidden)]
    pub fn rewrite_as_legacy_text(&self, key: &str, row: bool, slices: &[i64]) -> Result<()> {
        if row {
            let text: String = self.conn.query_row("SELECT transcript FROM sessions WHERE key = ?1", [key], |r| codec::column_text(r, 0))?;
            self.conn.execute("UPDATE sessions SET transcript = ?2 WHERE key = ?1", params![key, text])?;
        }
        for idx in slices {
            let text: String = self.conn.query_row("SELECT body FROM session_chunks WHERE key = ?1 AND idx = ?2", params![key, idx], |r| codec::column_text(r, 0))?;
            self.conn.execute("UPDATE session_chunks SET body = ?3 WHERE key = ?1 AND idx = ?2", params![key, idx, text])?;
        }
        Ok(())
    }

    /// Writes each image to its file; returns the ones that must go to `blobs` instead (no object
    /// store, or the file write failed).
    fn put_objects<'a>(&self, blobs: &[(&'a str, &'a str, &'a [u8])]) -> Vec<(&'a str, &'a str, &'a [u8])> {
        let Some(objs) = &self.objects else { return blobs.to_vec() };
        blobs
            .iter()
            .filter(|(h, m, b)| match objs.put(h, m, b) {
                Ok(()) => false,
                Err(e) => {
                    tracing::warn!(hash = h, error = %e, "image file write failed; keeping the image in the database");
                    true
                }
            })
            .copied()
            .collect()
    }

    pub fn put_blob(&self, hash: &str, mime: &str, bytes: &[u8]) -> Result<()> {
        for (h, m, b) in self.put_objects(&[(hash, mime, bytes)]) {
            self.conn.execute("INSERT OR IGNORE INTO blobs(hash, mime, bytes, created_at) VALUES(?1, ?2, ?3, ?4)", params![h, m, b, now()])?;
        }
        Ok(())
    }

    pub fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.get_blobs(&[hash.to_string()])?.remove(hash))
    }

    /// The start of a picture, at most `most` bytes of its file; one kept as a row comes whole.
    pub fn blob_head(&self, hash: &str, most: u64) -> Result<Option<Vec<u8>>> {
        match self.objects.as_ref().and_then(|o| o.head(hash, most)) {
            Some(head) => Ok(Some(head)),
            None => self.get_blob(hash),
        }
    }

    /// The bytes of each of `hashes` that exists, in one pass: the object file first, the legacy
    /// `blobs` row for what has no file.
    pub fn get_blobs(&self, hashes: &[String]) -> Result<std::collections::HashMap<String, Vec<u8>>> {
        let mut out = std::collections::HashMap::new();
        let mut rest: Vec<&String> = vec![];
        for h in hashes {
            match self.objects.as_ref().and_then(|o| o.get(h)) {
                Some(b) => {
                    out.insert(h.clone(), b);
                }
                None => rest.push(h),
            }
        }
        for chunk in rest.chunks(IN_CHUNK) {
            let mut st = self.conn.prepare(&format!("SELECT hash, bytes FROM blobs WHERE hash IN ({})", placeholders(chunk.len())))?;
            for row in st.query_map(rusqlite::params_from_iter(chunk), |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))? {
                let (h, b) = row?;
                out.insert(h, b);
            }
        }
        Ok(out)
    }

    /// Every 64-hex hash any session's row or slices mention. Fails on an unreadable value: a GC
    /// must never delete on a partial view.
    fn referenced_hashes(&self) -> Result<std::collections::HashSet<String>> {
        let mut seen = std::collections::HashSet::new();
        for sql in ["SELECT transcript FROM sessions", "SELECT body FROM session_chunks", "SELECT steps FROM views"] {
            let mut st = self.conn.prepare(sql)?;
            let mut rows = st.query([])?;
            while let Some(r) = rows.next()? {
                scan_hashes(&codec::column_text(r, 0)?, &mut seen);
            }
        }
        Ok(seen)
    }

    /// Deletes images (rows and files) no session's transcript mentions; returns how many.
    pub fn gc_blobs(&self) -> Result<usize> {
        let referenced = self.referenced_hashes()?;
        let mut removed = 0;
        let hashes = self.conn.prepare("SELECT hash FROM blobs")?.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        for h in hashes.iter().filter(|h| !referenced.contains(*h)) {
            removed += self.conn.execute("DELETE FROM blobs WHERE hash = ?1", [h])?;
        }
        if let Some(objs) = &self.objects {
            for (h, path) in objs.list() {
                if !referenced.contains(&h) && std::fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
            }
            objs.sweep_tmp();
        }
        Ok(removed)
    }

    /// The session's MCP token, minted from `fresh` the first time (a later call returns the stored one).
    pub fn ensure_session_token(&self, key: &str, fresh: &str) -> Result<String> {
        self.conn.execute("INSERT OR IGNORE INTO session_tokens(key, token) VALUES(?1, ?2)", params![key, fresh])?;
        Ok(self.conn.query_row("SELECT token FROM session_tokens WHERE key = ?1", [key], |r| r.get(0))?)
    }

    /// Gives every key in `keys` a token (minted with `mint`) unless it has one; returns how many were new.
    pub fn ensure_session_tokens(&self, keys: &[&str], mut mint: impl FnMut() -> String) -> Result<usize> {
        let mut added = 0;
        for k in keys {
            added += self.conn.execute("INSERT OR IGNORE INTO session_tokens(key, token) VALUES(?1, ?2)", params![k, mint()])?;
        }
        Ok(added)
    }

    /// Every `(session key, token)`.
    pub fn session_tokens(&self) -> Result<Vec<(String, String)>> {
        let mut st = self.conn.prepare("SELECT key, token FROM session_tokens")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Personas of a project (every project when `None`), oldest first.
    pub fn personas(&self, project: Option<&str>) -> Result<Vec<PersonaRow>> {
        let mut st = self.conn.prepare("SELECT id, project, name, character, created_at, last_used, card_id, lessons, areas FROM personas WHERE ?1 IS NULL OR project = ?1 ORDER BY id")?;
        let rows = st.query_map([project], |r| {
            Ok(PersonaRow { id: r.get(0)?, project: r.get(1)?, name: r.get(2)?, character: r.get(3)?, created_at: r.get(4)?, last_used: r.get(5)?, card_id: r.get(6)?, lessons: r.get(7)?, areas: r.get(8)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds the seeds a project does not have yet (by name); safe to call on every spawn.
    pub fn seed_personas(&self, project: &str, seeds: &[(&str, &str)]) -> Result<()> {
        for (name, character) in seeds {
            self.conn.execute("INSERT OR IGNORE INTO personas(project, name, character, created_at) VALUES(?1, ?2, ?3, ?4)", params![project, name, character, now()])?;
        }
        Ok(())
    }

    /// The persona goes by another name from here on, with all it learned. False when the project has somebody of that name.
    pub fn rename_persona(&self, id: i64, name: &str) -> Result<bool> {
        let n = self.conn.execute("UPDATE OR IGNORE personas SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(n == 1)
    }

    /// Gives the persona to the card (one card at a time: false when another card holds it).
    pub fn claim_persona(&self, id: i64, card: i64) -> Result<bool> {
        let n = self.conn.execute("UPDATE personas SET card_id = ?2, last_used = ?3 WHERE id = ?1 AND (card_id IS NULL OR card_id = ?2)", params![id, card, now()])?;
        Ok(n == 1)
    }

    /// Hands out the next ADR number of `project`: above `floor` (the highest number git shows on the base and on
    /// every open card branch) and above every number already reserved. One immediate transaction, so two calls
    /// at the same moment get two numbers (card #572).
    pub fn reserve_adr_number(&mut self, project: &str, card: Option<i64>, title: &str, floor: u32) -> Result<u32> {
        let tx = self.conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let top: i64 = tx.query_row("SELECT COALESCE(MAX(number), 0) FROM adr_reservations WHERE project = ?1", [project], |r| r.get(0))?;
        let n = top.max(i64::from(floor)) + 1;
        tx.execute("INSERT INTO adr_reservations(project, number, card_id, title, created_at) VALUES(?1, ?2, ?3, ?4, ?5)", params![project, n, card, title, now()])?;
        tx.commit()?;
        Ok(n as u32)
    }

    /// Frees a reserved ADR number (the card that held it was dropped); false when it was not reserved.
    /// Only the highest numbers are really reused: a lower one stays a gap, since numbers go above the maximum.
    pub fn release_adr_number(&self, project: &str, number: u32) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM adr_reservations WHERE project = ?1 AND number = ?2", params![project, number])? > 0)
    }

    /// The reserved ADR numbers of a project: (number, card, title), lowest first.
    pub fn adr_reservations(&self, project: &str) -> Result<Vec<(u32, Option<i64>, String)>> {
        let mut st = self.conn.prepare("SELECT number, card_id, title FROM adr_reservations WHERE project = ?1 ORDER BY number")?;
        let rows = st.query_map([project], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The card no longer holds a persona (done, back to inbox or ready).
    pub fn release_persona(&self, card: i64) -> Result<()> {
        self.conn.execute("UPDATE personas SET card_id = NULL WHERE card_id = ?1", [card])?;
        Ok(())
    }

    pub fn save_persona_experience(&self, id: i64, lessons: &str, areas: &str) -> Result<()> {
        self.conn.execute("UPDATE personas SET lessons = ?2, areas = ?3 WHERE id = ?1", params![id, lessons, areas])?;
        Ok(())
    }

    pub fn delete_session(&self, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM session_tokens WHERE key = ?1", [key])?;
        self.conn.execute("DELETE FROM session_chunks WHERE key = ?1", [key])?;
        self.conn.execute("DELETE FROM views WHERE session_key = ?1", [key])?;
        self.conn.execute("DELETE FROM sessions WHERE key = ?1", [key])?;
        Ok(())
    }

    /// Sessions in the user's order (`ord`), then newest first.
    pub fn sessions(&self) -> Result<Vec<SessionRow>> {
        self.sessions_with("transcript")
    }

    /// Like `sessions`, but every `transcript` is empty: the rows are cheap to read and the
    /// transcripts come later, per session, from `transcript_parts` (card #285).
    pub fn session_rows(&self) -> Result<Vec<SessionRow>> {
        self.sessions_with("''")
    }

    fn sessions_with(&self, transcript_column: &str) -> Result<Vec<SessionRow>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT key, agent, cwd, title, level, model, effort, branch, parent, archived, perm_mode, last_activity, role, card_id, worktree, acp_id, last_seq, profile_id, {transcript_column}, contract
             FROM sessions ORDER BY ord ASC, last_activity DESC"
        ))?;
        let rows = st.query_map([], |r| {
            Ok(SessionRow {
                key: r.get(0)?,
                agent: r.get(1)?,
                cwd: r.get(2)?,
                title: r.get(3)?,
                level: r.get(4)?,
                model: r.get(5)?,
                effort: r.get(6)?,
                branch: r.get(7)?,
                parent: r.get(8)?,
                archived: r.get(9)?,
                perm_mode: r.get(10)?,
                last_activity: r.get(11)?,
                role: r.get(12)?,
                card_id: r.get(13)?,
                worktree: r.get(14)?,
                acp_id: r.get(15)?,
                last_seq: r.get(16)?,
                profile_id: r.get(17)?,
                transcript: codec::column_text(r, 18)?,
                contract: r.get(19)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves the sidebar order: `keys` first to last.
    pub fn set_order(&mut self, keys: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (n, k) in keys.iter().enumerate() {
            tx.execute("UPDATE sessions SET ord = ?1 WHERE key = ?2", params![n as i64, k])?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---- kanban ---------------------------------------------------------------

    /// Every project's code, by folder.
    pub fn project_codes(&self) -> Result<BTreeMap<String, String>> {
        codes(&self.conn)
    }

    /// The project's code, chosen now if it has none.
    pub fn ensure_project_code(&self, project: &str) -> Result<String> {
        ensure_code(&self.conn, project)
    }

    /// Changes a project's code. The numbers of its cards stay; a code written with the old letters no longer names them.
    pub fn set_project_code(&self, project: &str, code: &str) -> Result<String> {
        let code = moe_core::code::normalize(code)?;
        if codes(&self.conn)?.iter().any(|(p, c)| *c == code && p != project) {
            return Err(CodeRefusal::Taken(code).into());
        }
        self.conn.execute("INSERT INTO project_codes(project, code) VALUES(?1, ?2) ON CONFLICT(project) DO UPDATE SET code = ?2", params![project, code])?;
        Ok(code)
    }

    /// How card `id` is written (`MOE-1099`); `#1099` when there is no such card.
    pub fn card_code(&self, id: i64) -> String {
        bundle::code(&self.conn, id)
    }

    /// The card a reference names. Letters that are not its project's are refused: the number alone would be another project's card.
    pub fn resolve_card(&self, r: &CardRef) -> Result<i64> {
        let c = self.card(r.id)?;
        match &r.code {
            Some(given) if c.project_code.as_ref() != Some(given) => Err(DbError::WrongCode { given: moe_core::code::write(Some(given), r.id), is: c.code() }),
            _ => Ok(c.id),
        }
    }

    pub fn add_card(&self, c: &NewCard) -> Result<i64> {
        let lane = c.lane.as_deref().unwrap_or("inbox");
        check_lane(lane)?;
        ensure_code(&self.conn, &c.project)?;
        let t = now();
        self.conn.execute(
            "INSERT INTO cards(project, title, spec, lane, urgent, external_id, note, budget_tokens, model, agent, created_at, updated_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?10, ?11, ?9, ?9)",
            params![c.project, c.title, c.spec, lane, c.urgent, c.external_id, c.note, c.budget_tokens, t, c.model, c.agent],
        )?;
        let id = self.conn.last_insert_rowid();
        self.log(id, "move", &format!("created in {lane}"))?;
        tracing::info!(id, project = %c.project, title = %c.title, lane, urgent = c.urgent, "card added");
        Ok(id)
    }

    /// Creates the card, or updates title/spec/urgent/note of the one with the same
    /// `external_id` (outside trackers sync through this). Returns the card id.
    pub fn upsert_external(&self, c: &NewCard) -> Result<i64> {
        let Some(ext) = &c.external_id else { return self.add_card(c) };
        let found: Option<i64> = self.conn.query_row("SELECT id FROM cards WHERE external_id = ?1", [ext], |r| r.get(0)).optional()?;
        match found {
            Some(id) => {
                self.conn.execute(
                    "UPDATE cards SET title = ?2, spec = ?3, urgent = ?4, note = COALESCE(?5, note), updated_at = ?6 WHERE id = ?1",
                    params![id, c.title, c.spec, c.urgent, c.note, now()],
                )?;
                Ok(id)
            }
            None => self.add_card(c),
        }
    }

    pub fn card(&self, id: i64) -> Result<Card> {
        self.conn.query_row(&format!("SELECT {CARD_COLS} FROM cards WHERE id = ?1"), [id], card_row).optional()?.ok_or(DbError::NoCard(id))
    }

    /// Cards of a project (all projects when `None`), urgent first, then oldest first.
    pub fn cards(&self, project: Option<&str>) -> Result<Vec<Card>> {
        let mut st = self.conn.prepare(&format!("SELECT {CARD_COLS} FROM cards WHERE ?1 IS NULL OR project = ?1 ORDER BY urgent DESC, created_at ASC, id ASC"))?;
        let rows = st.query_map([project], card_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Sets the card's worker model and engine (card #745); `None` clears. Returns the card as saved.
    pub fn set_card_model(&self, id: i64, model: Option<&str>, agent: Option<&str>) -> Result<Card> {
        self.card(id)?;
        self.conn.execute("UPDATE cards SET model = ?2, agent = ?3, updated_at = ?4 WHERE id = ?1", params![id, model, agent, now()])?;
        self.card(id)
    }

    /// Changes what `edit` gives, and says so in the card's log (card #1125). A bundle keeps its members' list under its new text, and the
    /// bundle of an edited member is composed again. When the spec or the title changed and a brief was stored, the next start reads the new text.
    pub fn edit_card(&mut self, id: i64, edit: &CardEdit) -> Result<Card> {
        let before = self.card(id)?;
        // First, because it is the one part that can be refused.
        if let Some(deps) = &edit.depends_on {
            self.set_card_deps(id, deps)?;
        }
        let tx = self.conn.transaction()?;
        let title = edit.title.as_ref().unwrap_or(&before.title);
        let spec = edit.spec.as_ref().unwrap_or(&before.spec);
        let urgent = edit.urgent.unwrap_or(before.urgent);
        let model = edit.model.as_ref().map_or(before.model.as_ref(), |m| Some(m).filter(|m| !m.is_empty()));
        let agent = edit.agent.as_ref().map_or(before.agent.as_ref(), |a| Some(a).filter(|a| !a.is_empty()));
        tx.execute("UPDATE cards SET title = ?2, spec = ?3, urgent = ?4, model = ?5, agent = ?6, updated_at = ?7 WHERE id = ?1", params![id, title, spec, urgent, model, agent, now()])?;
        let text_changed = edit.title.is_some() || edit.spec.is_some();
        if text_changed {
            if let Some(pack) = before.pack_id.or(before.bundle.then_some(id)) {
                bundle::refresh_spec(&tx, pack)?;
            }
            // Only over a stored brief: without one, a start already takes the title and the spec.
            tx.execute("INSERT INTO card_events(card_id, at, kind, text) SELECT ?1, ?2, 'brief', ?3 WHERE EXISTS (SELECT 1 FROM card_events WHERE card_id = ?1 AND kind = 'brief')", params![id, now(), format!("{title}\n\n{spec}")])?;
        }
        let what = [("title", edit.title.is_some()), ("spec", edit.spec.is_some()), ("urgent", edit.urgent.is_some()), ("depends_on", edit.depends_on.is_some()), ("model", edit.model.is_some() || edit.agent.is_some())];
        let what: Vec<&str> = what.into_iter().filter(|(_, on)| *on).map(|(w, _)| w).collect();
        tx.execute("INSERT INTO card_events(card_id, at, kind, text) VALUES(?1, ?2, 'note', ?3)", params![id, now(), format!("edited by the user: {}", what.join(", "))])?;
        tx.commit()?;
        tracing::info!(id, ?what, "card edited");
        self.card(id)
    }

    /// Moves a card. A worker passes its lease epoch: an old epoch is refused.
    pub fn move_card(&self, id: i64, lane: &str, epoch: Option<i64>, note: Option<&str>) -> Result<Card> {
        check_lane(lane)?;
        let card = self.card(id)?;
        if let Some(e) = epoch
            && e != card.lease_epoch
        {
            return Err(DbError::Fenced { card: id, given: e, current: card.lease_epoch });
        }
        bundle::refuse_member_move(&self.conn, &card)?;
        draft::refuse(&card, lane)?;
        self.conn.execute("UPDATE cards SET lane = ?2, note = COALESCE(?3, note), updated_at = ?4 WHERE id = ?1", params![id, lane, note, now()])?;
        if ends_lease_on_move(&card.lane, lane) {
            // Like an expired lease: no holder, and the epoch moves so the old worker is fenced off.
            self.conn.execute("UPDATE cards SET session_key = NULL, lease_until = NULL, lease_epoch = lease_epoch + 1 WHERE id = ?1", [id])?;
        } else if lane == "done" {
            // Integrated: the worker's lease ends, so a late move with its epoch is fenced.
            self.conn.execute("UPDATE cards SET lease_epoch = lease_epoch + 1, lease_until = NULL WHERE id = ?1", [id])?;
        }
        self.log(id, "move", &match note {
            Some(n) => format!("{} → {lane}: {n}", card.lane),
            None => format!("{} → {lane}", card.lane),
        })?;
        tracing::info!(id, from = %card.lane, to = lane, "card moved");
        self.card(id)
    }

    /// The orchestrator ended the card's worker (`stop_session` with end, card #615): in one transaction the lease drops and the card
    /// moves to `lane`, so no reader sees it between the two, and the `stopped` event is recorded last. Autopilot starts no card whose
    /// newest event of kind `move`, `lease` or `stopped` is `stopped` (see [`Db::stopped_cards`]): only a later move or lease clears it.
    pub fn stop_worker_card(&self, id: i64, lane: &str, note: Option<&str>, reason: &str) -> Result<Card> {
        check_lane(lane)?;
        let tx = self.conn.unchecked_transaction()?;
        let card = self.card(id)?;
        self.conn.execute(
            "UPDATE cards SET lane = ?2, note = COALESCE(?3, note), session_key = NULL, lease_until = NULL, lease_epoch = lease_epoch + 1, updated_at = ?4 WHERE id = ?1",
            params![id, lane, note, now()],
        )?;
        self.log(id, "move", &match note {
            Some(n) => format!("{} → {lane}: {n}", card.lane),
            None => format!("{} → {lane}", card.lane),
        })?;
        self.log(id, "stopped", &format!("worker ended by the orchestrator: {reason}"))?;
        tx.commit()?;
        tracing::info!(id, from = %card.lane, to = lane, "card's worker stopped");
        self.card(id)
    }

    /// A preemption (card #737): the worker's session stays, the card goes back to the inbox at the top of the queue with `session_key` remembered
    /// in `paused_session`, one transaction. The event kind is `paused`, not `stopped`: Autopilot may start the card again (it is first in line).
    pub fn pause_worker_card(&self, id: i64, session_key: &str, note: &str) -> Result<Card> {
        let tx = self.conn.unchecked_transaction()?;
        let card = self.card(id)?;
        let top: i64 = self.conn.query_row("SELECT COALESCE(MIN(queue_pos), 0) - 1 FROM cards WHERE project = ?1 AND lane = 'inbox'", [&card.project], |r| r.get(0))?;
        self.conn.execute(
            "UPDATE cards SET lane = 'inbox', note = ?2, session_key = NULL, lease_until = NULL, lease_epoch = lease_epoch + 1, paused_session = ?3, queue_pos = ?4, updated_at = ?5 WHERE id = ?1",
            params![id, note, session_key, top, now()],
        )?;
        self.log(id, "move", &format!("{} → inbox: {note}", card.lane))?;
        self.log(id, "paused", note)?;
        tx.commit()?;
        tracing::info!(id, "card's worker paused by a preemption");
        self.card(id)
    }

    /// The card's queue place: renumbers its project's inbox queue with `id` at the `place`. Returns the queue, in order.
    pub fn queue_place(&self, id: i64, place: QueuePlace) -> Result<Vec<i64>> {
        let card = self.card(id)?;
        let order = queue_placed(queue_order(&self.cards(Some(&card.project))?), id, place);
        self.queue_write(&order)?;
        Ok(order)
    }

    /// Reorders a project's queue: `ids` first, in that order (cards not in the inbox are skipped), then the rest as they were.
    pub fn queue_reorder(&self, project: &str, ids: &[i64]) -> Result<Vec<i64>> {
        let order = queue_reordered(&queue_order(&self.cards(Some(project))?), ids);
        self.queue_write(&order)?;
        Ok(order)
    }

    fn queue_write(&self, order: &[i64]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (i, id) in order.iter().enumerate() {
            self.conn.execute("UPDATE cards SET queue_pos = ?2 WHERE id = ?1", params![id, i as i64])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Of `ids`, the cards whose newest `move`, `lease` or `stopped` event is `stopped`: their worker was ended by the orchestrator and
    /// nothing new was done to them since (a later move or spawn writes a newer event). One query.
    pub fn stopped_cards(&self, ids: &[i64]) -> Result<std::collections::HashSet<i64>> {
        let mut out = std::collections::HashSet::new();
        for chunk in ids.chunks(IN_CHUNK) {
            let mut st = self.conn.prepare(&format!(
                "SELECT e.card_id FROM card_events e WHERE e.card_id IN ({}) AND e.kind = 'stopped'
                   AND e.id > COALESCE((SELECT MAX(m.id) FROM card_events m WHERE m.card_id = e.card_id AND m.kind IN ('move', 'lease')), 0)",
                placeholders(chunk.len())
            ))?;
            for r in st.query_map(rusqlite::params_from_iter(chunk), |r| r.get(0))? {
                out.insert(r?);
            }
        }
        Ok(out)
    }

    /// Gives the card to a worker session for `ttl`; bumps the epoch (fencing token).
    pub fn lease(&self, id: i64, session_key: &str, branch: Option<&str>, worktree: Option<&str>, ttl: Duration) -> Result<i64> {
        let t = now();
        draft::refuse(&self.card(id)?, "building")?;
        self.conn.execute(
            "UPDATE cards SET session_key = ?2, branch = COALESCE(?3, branch), worktree = COALESCE(?4, worktree), lease_epoch = lease_epoch + 1,
               lease_until = ?5, heartbeat_at = ?6, attempts = attempts + 1, queue_pos = NULL, paused_session = NULL, lane = CASE WHEN lane = 'inbox' THEN 'building' ELSE lane END, updated_at = ?6
             WHERE id = ?1",
            params![id, session_key, branch, worktree, t + ttl.as_secs() as i64, t],
        )?;
        let card = self.card(id)?;
        self.log(id, "lease", &format!("leased to {session_key} (epoch {}, attempt {})", card.lease_epoch, card.attempts))?;
        Ok(card.lease_epoch)
    }

    /// Renews a lease; false when the epoch is stale (the worker lost the card).
    pub fn heartbeat(&self, id: i64, epoch: i64, ttl: Duration) -> Result<bool> {
        let t = now();
        let n = self.conn.execute(
            "UPDATE cards SET heartbeat_at = ?3, lease_until = ?4 WHERE id = ?1 AND lease_epoch = ?2 AND session_key IS NOT NULL",
            params![id, epoch, t, t + ttl.as_secs() as i64],
        )?;
        Ok(n == 1)
    }

    /// Ends a lease (worker done or gone): the card keeps its lane.
    pub fn release(&self, id: i64) -> Result<()> {
        self.conn.execute("UPDATE cards SET session_key = NULL, lease_until = NULL, updated_at = ?2 WHERE id = ?1", params![id, now()])?;
        Ok(())
    }

    /// Cards whose lease ran out: back to `inbox` without a holder, epoch bumped so the
    /// old worker is fenced off. Returns their ids.
    ///
    /// A `building` card with no holder and no lease at all (moved there by hand, e.g. out of `needs_you` after the
    /// consequences gate held it) has no worker to renew anything and would sit there for ever: after
    /// [`UNHELD_GRACE`] it takes the same road back to the inbox, where Autopilot spawns its worker (card #486).
    ///
    /// A card the coordinator holds (see [`Self::hold_for_coordinator`]) does not expire while that session lives, with or
    /// without a lease clock; once the session is archived or gone it takes the same road back to the inbox (card #567).
    ///
    /// A card a person does (`person`, ADR 0146) has no lease to run out.
    pub fn expire_leases(&self, at: i64) -> Result<Vec<i64>> {
        let ids: Vec<i64> = {
            let mut st = self.conn.prepare(&format!(
                "SELECT id FROM cards WHERE lane = 'building' AND person IS NULL AND
                   (((lease_until IS NOT NULL AND lease_until < ?1) OR (lease_until IS NULL AND session_key IS NULL AND updated_at < ?1 - ?2))
                    AND NOT {LIVE_COORDINATOR_HOLDS}
                    OR (lease_until IS NULL AND session_key IS NOT NULL AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.key = cards.session_key AND s.archived = 0)))"
            ))?;
            st.query_map(params![at, UNHELD_GRACE], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        for id in &ids {
            self.conn.execute(
                "UPDATE cards SET lane = 'inbox', session_key = NULL, lease_until = NULL, lease_epoch = lease_epoch + 1, updated_at = ?2 WHERE id = ?1",
                params![id, at],
            )?;
            self.log(*id, "lease", "lease expired: back to inbox")?;
            tracing::warn!(id, "card lease expired");
        }
        Ok(ids)
    }

    /// The orchestrator moved a card to `building` and no worker holds it: the coordinator of the card's project keeps it
    /// (its session key is the holder, with no lease clock), so the tick does not send it back to the inbox while that
    /// session lives. A worker that is spawned for it later takes the lease as usual ([`Self::lease`]). The holder's key, or
    /// `None` when the card is not in `building`, already has a holder, or the project has no live coordinator (card #567).
    pub fn hold_for_coordinator(&self, id: i64) -> Result<Option<String>> {
        let card = self.card(id)?;
        if card.lane != "building" || card.session_key.is_some() {
            return Ok(None);
        }
        let key: Option<String> = self
            .conn
            .query_row("SELECT key FROM sessions WHERE role = 'coordinator' AND archived = 0 AND cwd = ?1 ORDER BY last_activity DESC LIMIT 1", [&card.project], |r| r.get(0))
            .optional()?;
        let Some(key) = key else { return Ok(None) };
        self.conn.execute("UPDATE cards SET session_key = ?2, lease_until = NULL, heartbeat_at = ?3 WHERE id = ?1", params![id, key, now()])?;
        self.log(id, "lease", &format!("held by the orchestrator ({key}): no worker, so no lease timeout while that session lives"))?;
        Ok(Some(key))
    }

    /// Cards in `needs_you` (which never expire) whose holder session is archived or gone:
    /// the lease ends so they stop holding a WIP slot; the card keeps its lane. Returns their ids.
    pub fn release_orphaned_leases(&self) -> Result<Vec<i64>> {
        let ids: Vec<i64> = {
            let mut st = self.conn.prepare(
                "SELECT id FROM cards WHERE lane = 'needs_you' AND session_key IS NOT NULL
                   AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.key = cards.session_key AND s.archived = 0)",
            )?;
            st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        for id in &ids {
            self.release(*id)?;
            self.log(*id, "lease", "its worker was archived or removed: lease released")?;
            tracing::info!(id, "orphaned lease released");
        }
        Ok(ids)
    }

    pub fn add_spent(&self, id: i64, tokens: i64) -> Result<()> {
        self.conn.execute("UPDATE cards SET spent_tokens = spent_tokens + ?2 WHERE id = ?1", params![id, tokens])?;
        Ok(())
    }

    /// Adds what a worker session spent since its last report. `tokens` is that session's cumulative
    /// usage: the baseline (session key + last seen total) lives in the row, so a new session taking
    /// the card starts from 0 instead of dragging `spent_tokens` down, and a restart keeps it.
    /// Deltas are clamped at 0. Returns the card's new `spent_tokens`.
    pub fn add_spent_session(&self, id: i64, session_key: &str, tokens: i64) -> Result<i64> {
        let (key, last): (Option<String>, i64) = self.conn.query_row("SELECT spent_session_key, spent_session_tokens FROM cards WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let delta = session_delta(key.as_deref(), last, session_key, tokens);
        self.conn.execute(
            "UPDATE cards SET spent_tokens = spent_tokens + ?2, spent_session_key = ?3, spent_session_tokens = ?4 WHERE id = ?1",
            params![id, delta, session_key, tokens.max(0)],
        )?;
        Ok(self.conn.query_row("SELECT spent_tokens FROM cards WHERE id = ?1", [id], |r| r.get(0))?)
    }

    /// Adds the seconds of one worker or reviewer turn to the card's active agent time.
    pub fn add_agent_secs(&self, id: i64, secs: i64) -> Result<()> {
        self.conn.execute("UPDATE cards SET agent_secs = agent_secs + ?2 WHERE id = ?1", params![id, secs.max(0)])?;
        Ok(())
    }

    /// Increments consecutive auto-heal attempts after a failed gate check and returns the updated count.
    pub fn bump_heal_attempts(&self, id: i64) -> Result<i64> {
        let n = self.conn.execute("UPDATE cards SET heal_attempts = heal_attempts + 1, updated_at = ?2 WHERE id = ?1", params![id, now()])?;
        if n == 0 {
            return Err(DbError::NoCard(id));
        }
        Ok(self.card(id)?.heal_attempts)
    }

    /// Resets consecutive auto-heal attempts back to zero (after gates pass or human intervention).
    pub fn reset_heal_attempts(&self, id: i64) -> Result<()> {
        let n = self.conn.execute("UPDATE cards SET heal_attempts = 0, updated_at = ?2 WHERE id = ?1", params![id, now()])?;
        if n == 0 {
            return Err(DbError::NoCard(id));
        }
        Ok(())
    }

    /// The cached consequences report of a card (`kind`: spec | diff) and the revision it was made for.
    pub fn consequences(&self, card_id: i64, kind: &str) -> Result<Option<(String, String)>> {
        Ok(self.conn.query_row("SELECT rev, report FROM consequences WHERE card_id = ?1 AND kind = ?2", params![card_id, kind], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }

    /// The revision of every stored report of `ids`, in one query per chunk: `(card, kind) -> rev`.
    /// The report text is not read; callers that only compare revisions skip the long rows.
    pub fn consequence_revs(&self, ids: &[i64]) -> Result<std::collections::HashMap<(i64, String), String>> {
        let mut out = std::collections::HashMap::new();
        for chunk in ids.chunks(IN_CHUNK) {
            let mut st = self.conn.prepare(&format!("SELECT card_id, kind, rev FROM consequences WHERE card_id IN ({})", placeholders(chunk.len())))?;
            let rows = st.query_map(rusqlite::params_from_iter(chunk), |r| Ok(((r.get::<_, i64>(0)?, r.get::<_, String>(1)?), r.get::<_, String>(2)?)))?;
            for r in rows {
                let (k, v) = r?;
                out.insert(k, v);
            }
        }
        Ok(out)
    }

    pub fn set_consequences(&self, card_id: i64, kind: &str, rev: &str, report: &str) -> Result<()> {
        self.conn.execute("INSERT OR REPLACE INTO consequences(card_id, kind, rev, report, at) VALUES(?1, ?2, ?3, ?4, ?5)", params![card_id, kind, rev, report, now()])?;
        Ok(())
    }

    pub fn add_council_decision(&self, card_id: i64, project: &str, question: &str, choice: &str, record: &str) -> Result<i64> {
        self.conn.execute("INSERT INTO council_decisions(card_id, project, at, question, choice, record) VALUES(?1, ?2, ?3, ?4, ?5, ?6)", params![card_id, project, now(), question, choice, record])?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Newest first.
    pub fn council_decisions(&self, project: &str) -> Result<Vec<CouncilDecision>> {
        let mut st = self.conn.prepare("SELECT id, card_id, at, question, choice, record, overturned FROM council_decisions WHERE project = ?1 ORDER BY id DESC LIMIT 200")?;
        let rows = st.query_map([project], |r| Ok(CouncilDecision { id: r.get(0)?, card_id: r.get(1)?, at: r.get(2)?, question: r.get(3)?, choice: r.get(4)?, record: r.get(5)?, overturned: r.get(6)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Projects that have council decisions.
    pub fn council_projects(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT DISTINCT project FROM council_decisions")?;
        let rows = st.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn council_decision(&self, id: i64) -> Result<Option<(CouncilDecision, String)>> {
        Ok(self.conn.query_row("SELECT id, card_id, at, question, choice, record, overturned, project FROM council_decisions WHERE id = ?1", [id], |r| Ok((CouncilDecision { id: r.get(0)?, card_id: r.get(1)?, at: r.get(2)?, question: r.get(3)?, choice: r.get(4)?, record: r.get(5)?, overturned: r.get(6)? }, r.get(7)?))).optional()?)
    }

    /// True when the decision existed and was not overturned yet.
    pub fn overturn_council_decision(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute("UPDATE council_decisions SET overturned = 1 WHERE id = ?1 AND overturned = 0", [id])? > 0)
    }

    /// Appends to the card's history; `kind` "decision" is the decision log.
    pub fn log(&self, card_id: i64, kind: &str, text: &str) -> Result<()> {
        self.log_by(card_id, kind, text, "", "")
    }

    /// [`Db::log`], of something somebody said.
    pub fn log_by(&self, card_id: i64, kind: &str, text: &str, who: &str, name: &str) -> Result<()> {
        self.conn.execute("INSERT INTO card_events(card_id, at, kind, text, who, name) VALUES(?1, ?2, ?3, ?4, ?5, ?6)", params![card_id, now(), kind, text, who, name])?;
        Ok(())
    }

    /// Who made the last move of a card, once it was written. What Moe moves by itself has nobody.
    pub fn moved_by(&self, card_id: i64, who: &str, name: &str) -> Result<()> {
        self.conn.execute("UPDATE card_events SET who = ?2, name = ?3 WHERE id = (SELECT MAX(id) FROM card_events WHERE card_id = ?1 AND kind = 'move')", params![card_id, who, name])?;
        Ok(())
    }

    pub fn delete_events(&self, card_id: i64, kind: &str, text: &str) -> Result<()> {
        self.conn.execute("DELETE FROM card_events WHERE card_id = ?1 AND kind = ?2 AND text = ?3", params![card_id, kind, text])?;
        Ok(())
    }

    pub fn events(&self, card_id: i64) -> Result<Vec<CardEvent>> {
        let mut st = self.conn.prepare(&format!("SELECT {EVENT_COLS} FROM card_events WHERE card_id = ?1 ORDER BY id"))?;
        let rows = st.query_map([card_id], event_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The last moves and decisions of all the cards of a project, the last one first: what its diary is made of.
    pub fn diary(&self, project: &str, most: usize) -> Result<Vec<CardEvent>> {
        let mut st = self.conn.prepare(
            "SELECT e.id, e.card_id, e.at, e.kind, e.text, e.who, e.name FROM card_events e JOIN cards c ON c.id = e.card_id
             WHERE c.project = ?1 AND e.kind IN ('move', 'decision') ORDER BY e.id DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![project, i64::try_from(most).unwrap_or(i64::MAX)], event_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The project's cards that count as WIP ([`Card::in_wip`]).
    pub fn wip(&self, project: &str) -> Result<i64> {
        // Same predicate as `Card::in_wip`, counted in SQL instead of loading every card.
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM cards WHERE project = ?1 AND session_key IS NOT NULL AND (lane = 'needs_you' OR (lane = 'building' AND lease_until IS NOT NULL))",
            [project],
            |r| r.get(0),
        )?)
    }

    /// The history of many cards in one query: same rows and order as [`Db::events`] per card.
    /// Cards without events are absent from the map.
    pub fn events_for(&self, ids: &[i64]) -> Result<std::collections::HashMap<i64, Vec<CardEvent>>> {
        let mut out: std::collections::HashMap<i64, Vec<CardEvent>> = std::collections::HashMap::new();
        for chunk in ids.chunks(IN_CHUNK) {
            let mut st = self.conn.prepare(&format!("SELECT {EVENT_COLS} FROM card_events WHERE card_id IN ({}) ORDER BY id", placeholders(chunk.len())))?;
            let rows = st.query_map(rusqlite::params_from_iter(chunk), event_row)?;
            for e in rows {
                let e = e?;
                out.entry(e.card_id).or_default().push(e);
            }
        }
        Ok(out)
    }

    /// Like [`Db::events_for`] but only events of `kind`, and, with `text_prefix`, only those whose text
    /// starts with it (matched in SQL, so other rows' long text is never read).
    pub fn events_of_kind(&self, ids: &[i64], kind: &str, text_prefix: Option<&str>) -> Result<std::collections::HashMap<i64, Vec<CardEvent>>> {
        let mut out: std::collections::HashMap<i64, Vec<CardEvent>> = std::collections::HashMap::new();
        for chunk in ids.chunks(IN_CHUNK) {
            let mut st = self.conn.prepare(&events_of_kind_sql(chunk.len(), kind, text_prefix.unwrap_or("")))?;
            let rows = st.query_map(rusqlite::params_from_iter(chunk), event_row)?;
            for e in rows {
                let e = e?;
                out.entry(e.card_id).or_default().push(e);
            }
        }
        Ok(out)
    }

    /// Linked frames of many cards in one query: same rows and order as [`Db::card_frames`] per card.
    pub fn card_frames_for(&self, ids: &[i64]) -> Result<std::collections::HashMap<i64, Vec<CardFrame>>> {
        let mut out: std::collections::HashMap<i64, Vec<CardFrame>> = std::collections::HashMap::new();
        for chunk in ids.chunks(IN_CHUNK) {
            let mut st = self.conn.prepare(&format!(
                "SELECT card_id, doc, frame, name, page, revision, linked_at FROM card_frames WHERE card_id IN ({}) ORDER BY linked_at, frame",
                placeholders(chunk.len())
            ))?;
            let rows = st.query_map(rusqlite::params_from_iter(chunk), |r| {
                Ok(CardFrame { card_id: r.get(0)?, doc: r.get(1)?, frame: r.get(2)?, name: r.get(3)?, page: r.get(4)?, revision: r.get::<_, i64>(5)? as u64, linked_at: r.get(6)? })
            })?;
            for f in rows {
                let f = f?;
                out.entry(f.card_id).or_default().push(f);
            }
        }
        Ok(out)
    }

    /// Open blockers of many cards in one query: same rows and order as [`Db::open_blockers`] per card.
    pub fn open_blockers_for(&self, ids: &[i64]) -> Result<std::collections::HashMap<i64, Vec<(i64, String)>>> {
        let mut out: std::collections::HashMap<i64, Vec<(i64, String)>> = std::collections::HashMap::new();
        for chunk in ids.chunks(IN_CHUNK) {
            let mut st = self.conn.prepare(&format!(
                "SELECT d.card_id, c.id, c.lane FROM card_deps d JOIN cards c ON c.id = d.depends_on
                 WHERE d.card_id IN ({}) AND c.lane != 'done' ORDER BY d.card_id, c.id ASC",
                placeholders(chunk.len())
            ))?;
            let rows = st.query_map(rusqlite::params_from_iter(chunk), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))?;
            for r in rows {
                let (card, dep, lane) = r?;
                out.entry(card).or_default().push((dep, lane));
            }
        }
        Ok(out)
    }

    // ---- design links (ADR 0028) ----------------------------------------------

    /// Links (or re-links, refreshing name/page/revision) a frame to a card.
    pub fn link_frame(&self, f: &CardFrame) -> Result<()> {
        self.card(f.card_id)?;
        // SQLite integers are i64: the revision hash is stored bit-for-bit.
        self.conn.execute(
            "INSERT INTO card_frames(card_id, doc, frame, name, page, revision, linked_at) VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(card_id, doc, frame) DO UPDATE SET name = ?4, page = ?5, revision = ?6, linked_at = ?7",
            rusqlite::params![f.card_id, f.doc, f.frame, f.name, f.page, f.revision as i64, now()],
        )?;
        Ok(())
    }

    /// Returns whether a link was removed.
    pub fn unlink_frame(&self, card_id: i64, doc: &str, frame: i64) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM card_frames WHERE card_id = ?1 AND doc = ?2 AND frame = ?3", rusqlite::params![card_id, doc, frame])? > 0)
    }

    pub fn card_frames(&self, card_id: i64) -> Result<Vec<CardFrame>> {
        let mut st = self.conn.prepare("SELECT card_id, doc, frame, name, page, revision, linked_at FROM card_frames WHERE card_id = ?1 ORDER BY linked_at, frame")?;
        let rows = st.query_map([card_id], |r| {
            Ok(CardFrame { card_id: r.get(0)?, doc: r.get(1)?, frame: r.get(2)?, name: r.get(3)?, page: r.get(4)?, revision: r.get::<_, i64>(5)? as u64, linked_at: r.get(6)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---- card dependencies (ADR 0019) ----------------------------------------

    /// Direct dependencies of `card_id`, sorted ascending.
    pub fn card_deps(&self, card_id: i64) -> Result<Vec<i64>> {
        let mut st = self.conn.prepare("SELECT depends_on FROM card_deps WHERE card_id = ?1 ORDER BY depends_on ASC")?;
        let rows = st.query_map([card_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Cards that directly depend on `card_id`, sorted ascending.
    pub fn card_dependents(&self, card_id: i64) -> Result<Vec<i64>> {
        let mut st = self.conn.prepare("SELECT card_id FROM card_deps WHERE depends_on = ?1 ORDER BY card_id ASC")?;
        let rows = st.query_map([card_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Dependencies of `card_id` whose lane is not `"done"`: `(dep_id, lane)`.
    pub fn open_blockers(&self, card_id: i64) -> Result<Vec<(i64, String)>> {
        let mut st = self.conn.prepare(
            "SELECT c.id, c.lane FROM card_deps d JOIN cards c ON c.id = d.depends_on
             WHERE d.card_id = ?1 AND c.lane != 'done' ORDER BY c.id ASC",
        )?;
        let rows = st.query_map([card_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replaces the dependencies of `card_id`, rejecting self-dependencies and cycles.
    pub fn set_card_deps(&mut self, card_id: i64, deps: &[i64]) -> Result<()> {
        let mut unique: Vec<i64> = deps.to_vec();
        unique.sort_unstable();
        unique.dedup();
        for &dep in &unique {
            if dep == card_id {
                return Err(DbError::BadDep { card: self.card_code(card_id), depends_on: self.card_code(dep), reason: "a card cannot depend on itself" });
            }
            if self.card(dep).is_err() {
                return Err(DbError::NoCard(dep));
            }
            // BFS from `dep` through existing edges to ensure `card_id` is not reachable.
            let mut visited = std::collections::HashSet::new();
            let mut queue = std::collections::VecDeque::from([dep]);
            while let Some(cur) = queue.pop_front() {
                if !visited.insert(cur) {
                    continue;
                }
                for next in self.card_deps(cur)? {
                    if next == card_id {
                        return Err(DbError::BadDep { card: self.card_code(card_id), depends_on: self.card_code(dep), reason: "would create a dependency cycle" });
                    }
                    queue.push_back(next);
                }
            }
        }
        bundle::check_deps_target(&self.conn, card_id, &unique)?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM card_deps WHERE card_id = ?1", [card_id])?;
        for &dep in &unique {
            tx.execute("INSERT INTO card_deps(card_id, depends_on) VALUES(?1, ?2)", params![card_id, dep])?;
        }
        // A bundle waits on what its members wait on outside it: the new edge may close a cycle through a bundle (an error rolls it back).
        bundle::refresh_all_deps(&tx)?;
        tx.commit()?;
        Ok(())
    }
}

/// One benchmark run of one task by one agent setup.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BenchRun {
    pub suite_run: String,
    pub at: i64,
    pub task: String,
    pub agent: String,
    pub passed: bool,
    pub secs: f64,
    pub tokens: i64,
    pub cost: Option<f64>,
    pub turns: i64,
    pub moe_commit: Option<String>,
    pub note: Option<String>,
}

impl Db {
    pub fn add_bench_run(&self, r: &BenchRun) -> Result<()> {
        self.conn.execute(
            "INSERT INTO bench_runs(suite_run, at, task, agent, passed, secs, tokens, cost, turns, moe_commit, note) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![r.suite_run, r.at, r.task, r.agent, r.passed, r.secs, r.tokens, r.cost, r.turns, r.moe_commit, r.note],
        )?;
        Ok(())
    }

    /// Runs of `task` by `agent` from earlier suite runs, newest first.
    pub fn previous_bench(&self, task: &str, agent: &str, not_suite: &str, limit: usize) -> Result<Vec<BenchRun>> {
        let mut st = self.conn.prepare(
            "SELECT suite_run, at, task, agent, passed, secs, tokens, cost, turns, moe_commit, note FROM bench_runs
             WHERE task = ?1 AND agent = ?2 AND suite_run != ?3 ORDER BY at DESC, id DESC LIMIT ?4",
        )?;
        let rows = st.query_map(params![task, agent, not_suite, limit as i64], |r| {
            Ok(BenchRun {
                suite_run: r.get(0)?,
                at: r.get(1)?,
                task: r.get(2)?,
                agent: r.get(3)?,
                passed: r.get(4)?,
                secs: r.get(5)?,
                tokens: r.get(6)?,
                cost: r.get(7)?,
                turns: r.get(8)?,
                moe_commit: r.get(9)?,
                note: r.get(10)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[should_panic(expected = "real data dir")]
    fn open_refuses_the_real_data_dir_in_tests() {
        let _ = Db::open(&data_dir().join("guard-test.db"));
    }

    #[test]
    #[should_panic(expected = "real data dir")]
    fn open_read_only_refuses_the_real_data_dir_in_tests() {
        let _ = Db::open_read_only(&default_path());
    }

    use super::*;

    fn card(db: &Db, title: &str, urgent: bool) -> i64 {
        db.add_card(&NewCard { project: "p".into(), title: title.into(), urgent, ..Default::default() }).unwrap()
    }

    /// Card #615: ending a worker drops the lease and moves the card in one step, and only a later move or lease clears the stopped mark.
    #[test]
    fn stopping_a_worker_drops_the_lease_and_moves_the_card_in_one_step() {
        let db = Db::memory().unwrap();
        let id = card(&db, "a", false);
        db.lease(id, "w1", None, None, Duration::from_secs(60)).unwrap();
        let before = db.card(id).unwrap();
        let after = db.stop_worker_card(id, "needs_you", Some("parked"), "slot").unwrap();
        assert_eq!((after.lane.as_str(), after.session_key.clone(), after.lease_until, after.lease_epoch), ("needs_you", None, None, before.lease_epoch + 1));
        assert_eq!(after.note.as_deref(), Some("parked"));
        assert_eq!(before.stopped("needs_you", Some("parked"), after.updated_at).unwrap().lease_epoch, after.lease_epoch, "the cache copy matches the database");
        let kinds: Vec<String> = db.events(id).unwrap().into_iter().map(|e| e.kind).collect();
        assert_eq!(kinds[kinds.len() - 2..], ["move", "stopped"]);
        assert_eq!(db.stopped_cards(&[id]).unwrap(), [id].into());
        // A later move clears it; so does a new lease.
        db.move_card(id, "inbox", None, None).unwrap();
        assert!(db.stopped_cards(&[id]).unwrap().is_empty());
        db.stop_worker_card(id, "inbox", None, "again").unwrap();
        assert_eq!(db.stopped_cards(&[id]).unwrap(), [id].into());
        db.lease(id, "w2", None, None, Duration::from_secs(60)).unwrap();
        assert!(db.stopped_cards(&[id]).unwrap().is_empty());
    }

    #[test]
    fn stopping_a_worker_with_an_unknown_lane_changes_nothing() {
        let db = Db::memory().unwrap();
        let id = card(&db, "a", false);
        db.lease(id, "w1", None, None, Duration::from_secs(60)).unwrap();
        assert!(db.stop_worker_card(id, "nowhere", None, "x").is_err());
        let c = db.card(id).unwrap();
        assert_eq!((c.lane.as_str(), c.session_key.as_deref()), ("building", Some("w1")));
        assert!(db.stopped_cards(&[id]).unwrap().is_empty());
    }

    #[test]
    fn consequences_are_cached_per_card_and_kind_and_replaced_on_a_new_rev() {
        let db = Db::memory().unwrap();
        assert_eq!(db.consequences(1, "spec").unwrap(), None);
        db.set_consequences(1, "spec", "r1", "{}").unwrap();
        db.set_consequences(1, "diff", "d1", "{\"a\":1}").unwrap();
        db.set_consequences(1, "spec", "r2", "{\"b\":2}").unwrap();
        assert_eq!(db.consequences(1, "spec").unwrap(), Some(("r2".into(), "{\"b\":2}".into())));
        assert_eq!(db.consequences(1, "diff").unwrap().unwrap().0, "d1");
        assert_eq!(db.consequences(2, "spec").unwrap(), None);
    }

    #[test]
    fn frames_link_relink_unlink_and_list_per_card() {
        let db = Db::memory().unwrap();
        let (a, b) = (card(&db, "a", false), card(&db, "b", false));
        let f = |card_id, frame, rev| CardFrame { card_id, doc: "/d/x.figcraft".into(), frame, name: format!("F{frame}"), page: "P".into(), revision: rev, linked_at: 0 };
        db.link_frame(&f(a, 4, u64::MAX)).unwrap();
        db.link_frame(&f(a, 5, 1)).unwrap();
        db.link_frame(&f(b, 4, 2)).unwrap();
        // Re-linking refreshes instead of duplicating; a u64 hash survives the i64 column.
        db.link_frame(&f(a, 4, 9)).unwrap();
        let got = db.card_frames(a).unwrap();
        // The list is ordered by `linked_at` (a relink refreshes it, in seconds), so compare by frame to not depend on the clock.
        let mut pairs = got.iter().map(|x| (x.frame, x.revision)).collect::<Vec<_>>();
        pairs.sort_unstable();
        assert_eq!(pairs, [(4, 9), (5, 1)]);
        db.link_frame(&f(a, 6, u64::MAX)).unwrap();
        assert_eq!(db.card_frames(a).unwrap()[2].revision, u64::MAX);
        assert!(db.unlink_frame(a, "/d/x.figcraft", 4).unwrap() && !db.unlink_frame(a, "/d/x.figcraft", 4).unwrap());
        assert_eq!(db.card_frames(a).unwrap().len(), 2);
        assert_eq!(db.card_frames(b).unwrap().len(), 1);
        assert!(db.link_frame(&f(999, 1, 0)).is_err());
    }

    #[test]
    fn old_document_hash_revisions_reset_once() {
        let db = Db::memory().unwrap();
        let a = card(&db, "a", false);
        let f = |frame, revision| CardFrame { card_id: a, doc: "/d.figcraft".into(), frame, name: "F".into(), page: "P".into(), revision, linked_at: 0 };
        db.link_frame(&f(1, 1_796_219_420_705_383_498)).unwrap();
        db.migrate_frame_fingerprints().unwrap();
        assert_eq!(db.card_frames(a).unwrap()[0].revision, 0);
        // A fingerprint stored afterwards survives a later open.
        db.link_frame(&f(1, 42)).unwrap();
        db.migrate_frame_fingerprints().unwrap();
        assert_eq!(db.card_frames(a).unwrap()[0].revision, 42);
    }

    #[test]
    fn sessions_round_trip_and_order() {
        let mut db = Db::memory().unwrap();
        for k in ["a", "b"] {
            db.save_session(&SessionRow { key: k.into(), agent: "claude".into(), cwd: "/x".into(), perm_mode: "default".into(), role: "chat".into(), transcript: "{}".into(), ..Default::default() }).unwrap();
        }
        db.set_order(&["b".into(), "a".into()]).unwrap();
        let keys: Vec<String> = db.sessions().unwrap().into_iter().map(|s| s.key).collect();
        assert_eq!(keys, ["b", "a"]);
        db.delete_session("b").unwrap();
        assert_eq!(db.sessions().unwrap().len(), 1);
    }

    /// `Card::moved` (the UI's in-memory move) must leave exactly what `Db::move_card` leaves (epoch None).
    #[test]
    fn moved_card_matches_the_database_move() {
        for (from, to, note) in [("building", "inbox", Some("back")), ("building", "validating", None), ("ready", "done", Some("merged")), ("inbox", "inbox", None)] {
            let db = Db::memory().unwrap();
            let id = card(&db, "x", false);
            db.lease(id, "w1", Some("moe/x"), None, Duration::from_secs(60)).unwrap();
            if from != "building" {
                db.move_card(id, from, None, None).unwrap();
            }
            let before = db.card(id).unwrap();
            let mut got = before.moved(to, note, 0).unwrap();
            let mut want = db.move_card(id, to, None, note).unwrap();
            got.updated_at = 0;
            want.updated_at = 0;
            assert_eq!(got, want, "{from} -> {to}");
        }
        let c = Db::memory().unwrap();
        let id = card(&c, "z", false);
        assert!(matches!(c.card(id).unwrap().moved("nope", None, 0), Err(DbError::BadLane { .. })));
    }

    #[test]
    fn urgent_cards_first_and_bad_lane_refused() {
        let db = Db::memory().unwrap();
        card(&db, "slow", false);
        let hot = card(&db, "prod down", true);
        assert_eq!(db.cards(Some("p")).unwrap()[0].id, hot);
        assert!(matches!(db.move_card(hot, "nope", None, None), Err(DbError::BadLane { .. })));
    }

    #[test]
    fn lease_fences_old_epoch_and_expires() {
        let db = Db::memory().unwrap();
        let id = card(&db, "x", false);
        let e1 = db.lease(id, "w1", Some("moe/x"), None, Duration::from_secs(60)).unwrap();
        assert_eq!(db.card(id).unwrap().lane, "building");
        assert_eq!(db.wip("p").unwrap(), 1);
        assert!(db.heartbeat(id, e1, Duration::from_secs(60)).unwrap());
        // The lease runs out: the card goes back and the old epoch can no longer write.
        assert_eq!(db.expire_leases(now() + 3600).unwrap(), vec![id]);
        assert_eq!(db.card(id).unwrap().lane, "inbox");
        assert!(!db.heartbeat(id, e1, Duration::from_secs(60)).unwrap());
        assert!(matches!(db.move_card(id, "ready", Some(e1), None), Err(DbError::Fenced { .. })));
        // Validating belongs to Moe (gates, then the reviewer); a quiet worker there keeps the card.
        let v = card(&db, "v", false);
        let ev = db.lease(v, "w3", None, None, Duration::from_secs(60)).unwrap();
        db.move_card(v, "validating", Some(ev), None).unwrap();
        assert_eq!(db.expire_leases(now() + 3600).unwrap(), Vec::<i64>::new());
        assert_eq!(db.card(v).unwrap().lane, "validating");
        let e2 = db.lease(id, "w2", None, None, Duration::from_secs(60)).unwrap();
        assert!(e2 > e1);
        assert_eq!(db.move_card(id, "validating", Some(e2), Some("tests pass")).unwrap().lane, "validating");
        assert!(db.events(id).unwrap().iter().any(|e| e.kind == "lease"));
    }

    /// Card #486: gate → `needs_you` → moved by hand to building leaves no holder and no lease; the tick sends it back
    /// to the inbox (once, after the grace) and the next spawn leases it, so exactly one worker holds it.
    #[test]
    fn building_without_holder_or_lease_goes_back_to_the_inbox_and_respawns_once() {
        let db = Db::memory().unwrap();
        let id = card(&db, "x", false);
        db.move_card(id, "needs_you", None, Some("consequences")).unwrap();
        db.move_card(id, "building", None, Some("orchestrator decided")).unwrap();
        // Within the grace a spawn may still be landing its lease: untouched.
        assert_eq!(db.expire_leases(now()).unwrap(), Vec::<i64>::new());
        assert_eq!(db.expire_leases(now() + UNHELD_GRACE + 60).unwrap(), vec![id]);
        let c = db.card(id).unwrap();
        assert_eq!((c.lane.as_str(), c.session_key), ("inbox", None));
        // The respawn takes the lease; a later tick leaves a held card alone.
        db.lease(id, "w1", None, None, Duration::from_secs(3600)).unwrap();
        assert_eq!(db.expire_leases(now() + UNHELD_GRACE + 60).unwrap(), Vec::<i64>::new());
        assert_eq!(db.card(id).unwrap().session_key.as_deref(), Some("w1"));
    }

    /// Card #486, the other order: the council decides first (card back to the inbox, one worker leased); a later hand
    /// move to building finds the lease held, so the tick creates nothing and the card keeps its single holder.
    #[test]
    fn council_first_then_manual_building_keeps_the_single_worker() {
        let db = Db::memory().unwrap();
        let id = card(&db, "x", false);
        db.move_card(id, "needs_you", None, Some("consequences")).unwrap();
        db.move_card(id, "inbox", None, Some("Decided by council")).unwrap();
        db.lease(id, "w1", None, None, Duration::from_secs(3600)).unwrap();
        db.move_card(id, "building", None, Some("orchestrator")).unwrap();
        assert_eq!(db.expire_leases(now() + UNHELD_GRACE + 60).unwrap(), Vec::<i64>::new());
        assert_eq!(db.card(id).unwrap().session_key.as_deref(), Some("w1"));
    }

    #[test]
    fn validating_releases_its_wip_slot_and_a_bounce_gets_the_worker_back() {
        let db = Db::memory().unwrap();
        let ttl = Duration::from_secs(60);
        let id = card(&db, "x", false);
        let e = db.lease(id, "w1", Some("moe/x"), None, ttl).unwrap();
        assert_eq!(db.wip("p").unwrap(), 1);
        db.move_card(id, "validating", Some(e), None).unwrap();
        // A lease taken before this change and already in validating: derived, no upgrade needed.
        assert_eq!(db.wip("p").unwrap(), 0, "validating does not hold a slot");
        let c = db.card(id).unwrap();
        assert!(!c.in_wip() && c.session_key.as_deref() == Some("w1") && c.lease_epoch == e, "lease row untouched");
        // Fill every slot, then bounce: it goes through and the worker is the same.
        for n in 0..3 {
            let o = card(&db, &format!("o{n}"), false);
            db.lease(o, &format!("s{n}"), None, None, ttl).unwrap();
        }
        assert_eq!(db.wip("p").unwrap(), 3);
        let b = db.move_card(id, "building", Some(e), Some("review: fix X")).unwrap();
        assert!(b.in_wip() && b.session_key.as_deref() == Some("w1") && b.lease_epoch == e);
        assert_eq!(db.wip("p").unwrap(), 4, "returning work may exceed the limit");
        // ready frees the slot too.
        db.move_card(id, "validating", Some(e), None).unwrap();
        db.move_card(id, "ready", None, None).unwrap();
        assert_eq!(db.wip("p").unwrap(), 3);
    }

    #[test]
    fn moving_back_to_inbox_ends_the_lease() {
        assert!(ends_lease_on_move("building", "inbox") && ends_lease_on_move("needs_you", "inbox"));
        assert!(ends_lease_on_move("building", "paused") && ends_lease_on_move("inbox", "paused") && !ends_lease_on_move("paused", "paused"));
        assert!(!ends_lease_on_move("inbox", "inbox") && !ends_lease_on_move("building", "validating"));
        let db = Db::memory().unwrap();
        let id = card(&db, "x", false);
        let e1 = db.lease(id, "w1", None, None, Duration::from_secs(60)).unwrap();
        let c = db.move_card(id, "inbox", None, Some("replan")).unwrap();
        assert!(c.session_key.is_none() && c.lease_until.is_none() && c.lease_epoch > e1);
        assert_eq!(db.wip("p").unwrap(), 0);
        assert!(matches!(db.move_card(id, "validating", Some(e1), None), Err(DbError::Fenced { .. })));
        assert!(!db.heartbeat(id, e1, Duration::from_secs(60)).unwrap());
    }

    #[test]
    fn done_ends_the_lease() {
        let db = Db::memory().unwrap();
        let id = card(&db, "x", false);
        let e = db.lease(id, "w1", None, None, Duration::from_secs(60)).unwrap();
        db.move_card(id, "done", None, Some("merged")).unwrap();
        assert!(!db.heartbeat(id, e, Duration::from_secs(60)).unwrap());
        assert!(matches!(db.move_card(id, "validating", Some(e), None), Err(DbError::Fenced { .. })));
        assert_eq!(db.card(id).unwrap().lane, "done");
    }

    #[test]
    fn a_paused_card_frees_its_worker_and_no_tick_takes_it_out() {
        let db = Db::memory().unwrap();
        let id = card(&db, "later", false);
        let epoch = db.lease(id, "w1", Some("moe/card-1"), None, Duration::from_secs(60)).unwrap();
        let c = db.move_card(id, "paused", None, Some("not now")).unwrap();
        assert_eq!((c.lane.as_str(), c.session_key.clone(), c.lease_until, c.branch.as_deref()), ("paused", None, None, Some("moe/card-1")), "the branch stays");
        assert!(db.move_card(id, "building", Some(epoch), None).is_err(), "the old worker is fenced");
        assert_eq!(db.wip("p").unwrap(), 0);
        assert_eq!(db.expire_leases(now() + 1_000_000).unwrap(), Vec::<i64>::new());
        assert_eq!(db.card(id).unwrap().lane, "paused");
    }

    #[test]
    fn wip_counts_leased_cards_waiting_on_the_user() {
        let db = Db::memory().unwrap();
        let ttl = Duration::from_secs(60);
        let blocked = card(&db, "blocked", false);
        db.lease(blocked, "w1", None, None, ttl).unwrap();
        db.move_card(blocked, "needs_you", None, Some("disk full")).unwrap();
        assert_eq!(db.wip("p").unwrap(), 1, "needs_you with a lease counts");
        let shipped = card(&db, "shipped", false);
        db.lease(shipped, "w2", None, None, ttl).unwrap();
        db.move_card(shipped, "done", None, None).unwrap();
        assert_eq!(db.wip("p").unwrap(), 1, "done does not count");
        let asked = card(&db, "asked", false);
        db.move_card(asked, "needs_you", None, None).unwrap();
        assert_eq!(db.wip("p").unwrap(), 1, "needs_you without a lease does not count");
        db.release(blocked).unwrap();
        assert_eq!(db.wip("p").unwrap(), 0);
    }

    #[test]
    fn council_decisions_are_listed_and_overturned_once() {
        let db = Db::memory().unwrap();
        let id = db.add_council_decision(7, "p", "q?", "A) wait", "record").unwrap();
        assert_eq!(db.council_decisions("p").unwrap().len(), 1);
        assert_eq!(db.council_decisions("other").unwrap(), vec![]);
        assert!(db.overturn_council_decision(id).unwrap());
        assert!(!db.overturn_council_decision(id).unwrap(), "only once");
        assert!(db.council_decisions("p").unwrap()[0].overturned);
        db.log(7, "decision", "ack").unwrap();
        db.delete_events(7, "decision", "ack").unwrap();
        assert_eq!(db.events(7).unwrap(), vec![]);
    }

    #[test]
    fn archived_or_removed_workers_free_their_needs_you_cards() {
        let db = Db::memory().unwrap();
        let ttl = Duration::from_secs(60);
        let worker = |k: &str, archived: bool| SessionRow { key: k.into(), agent: "claude".into(), cwd: "/x".into(), perm_mode: "default".into(), role: "worker".into(), transcript: "{}".into(), archived, ..Default::default() };
        let held = |title: &str, key: &str, lane: &str| {
            let id = card(&db, title, false);
            db.lease(id, key, None, None, ttl).unwrap();
            db.move_card(id, lane, None, None).unwrap();
            id
        };
        db.save_session(&worker("live", false)).unwrap();
        db.save_session(&worker("arch", false)).unwrap();
        let waiting = held("waiting", "live", "needs_you");
        let archived = held("archived", "arch", "needs_you");
        let removed = held("removed", "gone", "needs_you");
        let building = held("building", "gone", "building");
        assert_eq!(db.release_orphaned_leases().unwrap(), vec![removed]);
        db.save_session(&worker("arch", true)).unwrap();
        assert_eq!(db.release_orphaned_leases().unwrap(), vec![archived]);
        assert_eq!(db.card(archived).unwrap().lane, "needs_you", "the card keeps its lane");
        assert!(db.card(waiting).unwrap().session_key.is_some(), "a live worker keeps its card");
        assert!(db.card(building).unwrap().session_key.is_some(), "building leases expire on their own");
        assert_eq!(db.wip("p").unwrap(), 2);
    }

    #[test]
    fn bench_runs_compare_with_earlier_suites_only() {
        let db = Db::memory().unwrap();
        let run = |suite: &str, at: i64, passed: bool| BenchRun { suite_run: suite.into(), at, task: "t".into(), agent: "claude".into(), passed, secs: 1.0, ..Default::default() };
        db.add_bench_run(&run("a", 1, false)).unwrap();
        db.add_bench_run(&run("b", 2, true)).unwrap();
        let prev = db.previous_bench("t", "claude", "b", 5).unwrap();
        assert_eq!(prev.len(), 1);
        assert!(!prev[0].passed);
    }

    #[test]
    fn external_upsert_updates_in_place() {
        let db = Db::memory().unwrap();
        let mut c = NewCard { project: "p".into(), title: "a".into(), external_id: Some("backboard:1".into()), ..Default::default() };
        let id = db.upsert_external(&c).unwrap();
        c.title = "b".into();
        assert_eq!(db.upsert_external(&c).unwrap(), id);
        assert_eq!(db.card(id).unwrap().title, "b");
    }

    #[test]
    fn platform_dirs_are_non_empty_and_distinct() {
        let home = home_dir();
        let data = data_dir();
        let cache = cache_dir();
        let logs = logs_dir();
        assert!(!home.as_os_str().is_empty());
        assert!(!data.as_os_str().is_empty());
        assert_ne!(data, cache);
        assert_ne!(data, logs);
        assert_ne!(cache, logs);
        assert!(default_path().starts_with(&data));
    }

    #[test]
    fn batched_queries_match_the_per_card_ones() {
        let mut db = Db::memory().unwrap();
        let a = card(&db, "a", false);
        let b = card(&db, "b", true);
        let c = card(&db, "c", false);
        let lone = card(&db, "lone", false);
        db.set_card_deps(b, &[a]).unwrap();
        db.set_card_deps(c, &[a, b]).unwrap();
        db.move_card(b, "done", None, None).unwrap();
        db.log(a, "note", "n1").unwrap();
        db.log(c, "decision", "d1").unwrap();
        db.log(a, "gate", "g1").unwrap();
        for (card_id, frame) in [(a, 2), (a, 1), (c, 9)] {
            db.link_frame(&CardFrame { card_id, doc: "d".into(), frame, name: format!("f{frame}"), page: "p".into(), revision: u64::MAX, linked_at: 0 }).unwrap();
        }
        let ids = [a, b, c, lone, 9999];
        let (ev, fr, bl) = (db.events_for(&ids).unwrap(), db.card_frames_for(&ids).unwrap(), db.open_blockers_for(&ids).unwrap());
        for id in ids {
            assert_eq!(ev.get(&id).cloned().unwrap_or_default(), db.events(id).unwrap(), "events of {id}");
            assert_eq!(fr.get(&id).cloned().unwrap_or_default(), db.card_frames(id).unwrap(), "frames of {id}");
            assert_eq!(bl.get(&id).cloned().unwrap_or_default(), db.open_blockers(id).unwrap(), "blockers of {id}");
        }
        assert_eq!(bl[&c], vec![(a, "inbox".to_string())]);
        assert!(db.events_for(&[]).unwrap().is_empty());
        // Larger than one chunk.
        let many: Vec<i64> = (1..=(IN_CHUNK as i64 * 2 + 3)).collect();
        assert_eq!(db.events_for(&many).unwrap().len(), ev.len(), "only existing cards have events, across chunks");
    }

    #[test]
    fn wip_count_matches_in_wip_over_every_lane_and_lease() {
        let db = Db::memory().unwrap();
        let other = db.add_card(&NewCard { project: "q".into(), title: "o".into(), ..Default::default() }).unwrap();
        db.lease(other, "s-other", None, None, Duration::from_secs(60)).unwrap();
        for lane in LANES {
            for leased in [false, true] {
                let id = card(&db, lane, false);
                db.move_card(id, lane, None, None).unwrap();
                if leased {
                    db.lease(id, "s", None, None, Duration::from_secs(60)).unwrap();
                    db.conn.execute("UPDATE cards SET lane = ?2 WHERE id = ?1", params![id, lane]).unwrap();
                }
            }
        }
        let expect = db.cards(Some("p")).unwrap().iter().filter(|c| c.in_wip()).count() as i64;
        assert!(expect > 0);
        assert_eq!(db.wip("p").unwrap(), expect);
        assert_eq!(db.wip("q").unwrap(), 1);
        assert_eq!(db.wip("none").unwrap(), 0);
    }

    #[test]
    fn card_dependencies_block_until_done_and_reject_cycles() {
        let mut db = Db::memory().unwrap();
        let a = db.add_card(&NewCard { project: "p".into(), title: "a".into(), ..Default::default() }).unwrap();
        let b = db.add_card(&NewCard { project: "p".into(), title: "b".into(), ..Default::default() }).unwrap();
        let c = db.add_card(&NewCard { project: "p".into(), title: "c".into(), ..Default::default() }).unwrap();
        assert!(db.set_card_deps(a, &[a]).is_err(), "self-dependency rejected");
        db.set_card_deps(b, &[a]).unwrap();
        db.set_card_deps(c, &[b]).unwrap();
        assert!(db.set_card_deps(a, &[c]).is_err(), "cycle a->c->b->a rejected");
        assert_eq!(db.card_deps(b).unwrap(), vec![a]);
        assert_eq!(db.card_dependents(a).unwrap(), vec![b]);
        assert_eq!(db.open_blockers(b).unwrap(), vec![(a, "inbox".into())]);
        db.move_card(a, "done", None, None).unwrap();
        assert!(db.open_blockers(b).unwrap().is_empty(), "done dependency unblocks");
    }

    #[test]
    fn agent_secs_accumulate_per_card_and_ignore_negatives() {
        let db = Db::memory().unwrap();
        let a = card(&db, "inbox", false);
        let b = card(&db, "inbox", false);
        assert_eq!(db.card(a).unwrap().agent_secs, 0);
        db.add_agent_secs(a, 90).unwrap();
        db.add_agent_secs(a, 30).unwrap();
        db.add_agent_secs(a, -5).unwrap();
        assert_eq!(db.card(a).unwrap().agent_secs, 120);
        assert_eq!(db.card(b).unwrap().agent_secs, 0);
    }

    #[test]
    fn pruning_keeps_the_current_backup_and_the_newest_other_and_touches_nothing_else() {
        let dir = temp_dir("prune");
        let mk = |n: &str| std::fs::write(dir.join(n), n.as_bytes()).unwrap();
        for ts in [100, 200, 300, 400, 500] {
            mk(&format!("moe-pre-user-version-{ts}.db"));
        }
        for other in ["moe-pre-chunks-900.db", "moe-pre-user-version-abc.db", "moe-pre-user-version-1.db.bak", "notes.txt"] {
            mk(other);
        }
        // The current run's file is not the newest by name (clock skew).
        let current = dir.join("moe-pre-user-version-300.db");
        prune_backups(&current, 2, true);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 9, "dry run removes nothing");
        prune_backups(&current, 2, false);
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(
            left,
            ["moe-pre-chunks-900.db", "moe-pre-user-version-1.db.bak", "moe-pre-user-version-300.db", "moe-pre-user-version-500.db", "moe-pre-user-version-abc.db", "notes.txt"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn pruning_never_follows_or_removes_symlinks() {
        let dir = temp_dir("prune-link");
        let target = dir.join("precious.txt");
        std::fs::write(&target, b"x").unwrap();
        for ts in [1, 2, 3] {
            std::fs::write(dir.join(format!("moe-pre-user-version-{ts}.db")), b"b").unwrap();
        }
        std::os::unix::fs::symlink(&target, dir.join("moe-pre-user-version-0.db")).unwrap();
        prune_backups(&dir.join("moe-pre-user-version-3.db"), 2, false);
        assert!(dir.join("moe-pre-user-version-0.db").symlink_metadata().is_ok());
        assert!(target.exists());
        assert!(dir.join("moe-pre-user-version-2.db").exists() && !dir.join("moe-pre-user-version-1.db").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_version_1_database_gets_agent_secs_with_a_backup() {
        let dir = temp_dir("agentsecs");
        let path = dir.join("moe.db");
        let id = {
            let old = Db::open(&path).unwrap();
            let id = old.add_card(&NewCard { project: "p".into(), title: "kept".into(), ..Default::default() }).unwrap();
            old.conn.execute_batch("ALTER TABLE cards DROP COLUMN agent_secs; PRAGMA user_version = 1").unwrap();
            id
        };
        let db = Db::open(&path).unwrap();
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(db.card(id).unwrap().agent_secs, 0);
        db.add_agent_secs(id, 7).unwrap();
        assert_eq!(db.card(id).unwrap().agent_secs, 7);
        assert_eq!(std::fs::read_dir(dir.join("backups")).unwrap().count(), 1);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn heal_attempts_bump_and_reset() {
        let db = Db::memory().unwrap();
        let id = card(&db, "heal", false);
        assert_eq!(db.card(id).unwrap().heal_attempts, 0);
        assert_eq!(db.bump_heal_attempts(id).unwrap(), 1);
        assert_eq!(db.bump_heal_attempts(id).unwrap(), 2);
        assert_eq!(db.card(id).unwrap().heal_attempts, 2);
        db.reset_heal_attempts(id).unwrap();
        assert_eq!(db.card(id).unwrap().heal_attempts, 0);
        assert!(matches!(db.bump_heal_attempts(999_999), Err(DbError::NoCard(999_999))));
    }

    #[test]
    fn open_migrates_legacy_cards_table_missing_heal_attempts() {
        let dir = moe_tmp::TempPath::new("moe-db-legacy", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moe.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE cards(
                  id INTEGER PRIMARY KEY AUTOINCREMENT, project TEXT NOT NULL, title TEXT NOT NULL,
                  spec TEXT NOT NULL DEFAULT '', lane TEXT NOT NULL DEFAULT 'inbox', urgent INTEGER NOT NULL DEFAULT 0,
                  session_key TEXT, branch TEXT, worktree TEXT,
                  lease_epoch INTEGER NOT NULL DEFAULT 0, lease_until INTEGER, heartbeat_at INTEGER,
                  attempts INTEGER NOT NULL DEFAULT 0, budget_tokens INTEGER, spent_tokens INTEGER NOT NULL DEFAULT 0,
                  external_id TEXT UNIQUE, note TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
                INSERT INTO cards(project, title, created_at, updated_at) VALUES('p', 'legacy', 1, 1);",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let cards = db.cards(Some("p")).unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].heal_attempts, 0);
        assert_eq!(db.bump_heal_attempts(cards[0].id).unwrap(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_session_taking_the_card_does_not_lower_spent_tokens() {
        let dir = temp_dir("spent-session");
        let path = dir.join("moe.db");
        let db = Db::open(&path).unwrap();
        let id = db.add_card(&NewCard { project: "p".into(), title: "t".into(), ..Default::default() }).unwrap();
        assert_eq!(db.add_spent_session(id, "a", 300_000).unwrap(), 300_000);
        assert_eq!(db.add_spent_session(id, "a", 480_000).unwrap(), 480_000);
        // Same total reported twice, or a lower one: nothing is added or removed.
        assert_eq!(db.add_spent_session(id, "a", 480_000).unwrap(), 480_000);
        assert_eq!(db.add_spent_session(id, "a", 100).unwrap(), 480_000);
        // A new worker session starts near 0: the spend only grows.
        assert_eq!(db.add_spent_session(id, "b", 5_000).unwrap(), 485_000);
        assert_eq!(db.add_spent_session(id, "b", 7_000).unwrap(), 487_000);
        // The baseline survives a restart (it is in the DB).
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(db.add_spent_session(id, "b", 8_000).unwrap(), 488_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrading_seeds_the_session_baseline_so_spend_is_not_counted_twice() {
        let dir = temp_dir("spent-seed");
        let path = dir.join("moe.db");
        {
            let db = Db::open(&path).unwrap();
            let id = db.add_card(&NewCard { project: "p".into(), title: "t".into(), ..Default::default() }).unwrap();
            // Back to a v1 database: no baseline columns, spend = the holder's cumulative usage.
            db.conn.execute_batch("ALTER TABLE cards DROP COLUMN spent_session_key; ALTER TABLE cards DROP COLUMN spent_session_tokens; PRAGMA user_version = 1;").unwrap();
            db.conn.execute("UPDATE cards SET session_key = 'a', spent_tokens = 300000 WHERE id = ?1", [id]).unwrap();
        }
        let db = Db::open(&path).unwrap();
        let id = db.cards(Some("p")).unwrap()[0].id;
        assert_eq!(db.add_spent_session(id, "a", 320_000).unwrap(), 320_000, "not 620_000");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_dir(tag: &str) -> moe_tmp::TempPath {
        moe_tmp::TempPath::dir(&format!("moe-db-{tag}"))
    }

    fn user_version(db: &Db) -> i64 {
        db.conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_read_completes_while_another_connection_holds_a_write_transaction() {
        let dir = temp_dir("readwhilewrite");
        let path = dir.join("moe.db");
        let writer = Db::open(&path).unwrap();
        let id = writer.add_card(&NewCard { project: "p".into(), title: "t".into(), ..Default::default() }).unwrap();
        // The writer's transaction stays open: a second writer would wait out the busy timeout.
        writer.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        writer.conn.execute("UPDATE cards SET title = 'uncommitted' WHERE id = ?1", [id]).unwrap();
        let reader = Db::open_read_only(&path).unwrap();
        let started = std::time::Instant::now();
        assert_eq!(reader.card(id).unwrap().title, "t");
        assert_eq!(reader.cards(None).unwrap().len(), 1);
        assert!(reader.setting("nope").unwrap().is_none());
        assert!(started.elapsed() < Duration::from_millis(500), "reads waited behind the write: {:?}", started.elapsed());
        // And it cannot write.
        assert!(reader.set_setting("k", "v").is_err());
        writer.conn.execute_batch("COMMIT").unwrap();
        assert_eq!(reader.card(id).unwrap().title, "uncommitted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Card MOE-1178: many connections opening one new file at once (the WAL switch and the first
    /// migration), then writing and closing while others still open.
    #[test]
    fn parallel_opens_of_the_same_database_never_fail_busy() {
        for round in 0..20 {
            let dir = temp_dir("parallel-open");
            let path = dir.join("moe.db");
            let start = std::sync::Arc::new(std::sync::Barrier::new(8));
            let threads: Vec<_> = (0..8)
                .map(|_| {
                    let (path, start) = (path.clone(), start.clone());
                    std::thread::spawn(move || {
                        start.wait();
                        Db::open(&path).map(|db| db.add_to_setting("k", 1).unwrap())
                    })
                })
                .collect();
            for t in threads {
                let r = t.join().unwrap();
                assert!(r.is_ok(), "round {round}: {:?}", r.err());
            }
            assert_eq!(Db::open(&path).unwrap().setting("k").unwrap().as_deref(), Some("8"));
        }
    }

    /// Card MOE-1178: another connection holds the file for longer than one busy wait (a slow
    /// checkpoint on close, on a loaded disk). The open waits for it instead of failing.
    #[test]
    fn open_outlasts_a_lock_held_longer_than_the_busy_timeout() {
        let dir = temp_dir("held-open");
        let path = dir.join("moe.db");
        drop(Db::open(&path).unwrap());
        let holder = Connection::open(&path).unwrap();
        holder.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT").unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(7));
            drop(holder);
        });
        let r = Db::open(&path);
        release.join().unwrap();
        assert!(r.is_ok(), "{:?}", r.err());
    }

    #[test]
    fn a_fresh_database_gets_the_schema_once_and_no_backup() {
        let dir = temp_dir("fresh");
        let path = dir.join("moe.db");
        let db = Db::open(&path).unwrap();
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(db.cards(None).unwrap().len(), 0);
        assert!(!dir.join("backups").exists());
        let sync: i64 = db.conn.query_row("PRAGMA synchronous", [], |r| r.get(0)).unwrap();
        assert_eq!(sync, 1, "NORMAL");
        let limit: i64 = db.conn.query_row("PRAGMA journal_size_limit", [], |r| r.get(0)).unwrap();
        assert_eq!(limit, 16 * 1024 * 1024);
        // Second open: nothing re-runs. Drop a table the schema creates; it must not come back.
        db.conn.execute_batch("DROP TABLE bench_runs").unwrap();
        drop(db);
        let again = Db::open(&path).unwrap();
        assert!(again.conn.prepare("SELECT 1 FROM bench_runs").is_err(), "schema ran again on a gated open");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pre_gating_database_is_backed_up_migrated_and_then_left_alone() {
        let dir = temp_dir("pregate");
        let path = dir.join("moe.db");
        {
            // What today's builds leave behind: full schema, user_version 0, columns already added.
            let old = Db::open(&path).unwrap();
            old.add_card(&NewCard { project: "p".into(), title: "kept".into(), ..Default::default() }).unwrap();
            old.conn.execute_batch("PRAGMA user_version = 0").unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(db.cards(None).unwrap()[0].title, "kept");
        let backups: Vec<_> = std::fs::read_dir(dir.join("backups")).unwrap().collect();
        assert_eq!(backups.len(), 1);
        let copy = backups[0].as_ref().unwrap().path();
        assert_eq!(Db::open_read_only(&copy).unwrap().cards(None).unwrap()[0].title, "kept");
        drop(db);
        // Opened again: no new backup, and the columns are not added a second time.
        Db::open(&path).unwrap();
        assert_eq!(std::fs::read_dir(dir.join("backups")).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_tokens_are_minted_once_and_dropped_with_the_session() {
        let dir = temp_dir("tokens");
        let db = Db::open(&dir.join("moe.db")).unwrap();
        assert_eq!(db.ensure_session_token("k", "first").unwrap(), "first");
        assert_eq!(db.ensure_session_token("k", "second").unwrap(), "first");
        assert_eq!(db.session_tokens().unwrap(), vec![("k".to_string(), "first".to_string())]);
        db.delete_session("k").unwrap();
        assert_eq!(db.session_tokens().unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_gives_every_session_a_token_once() {
        let dir = temp_dir("startup-tokens");
        let db = Db::open(&dir.join("moe.db")).unwrap();
        let mut n = 0;
        let mut mint = || {
            n += 1;
            format!("t{n}")
        };
        assert_eq!(db.ensure_session_token("a", "kept").unwrap(), "kept");
        assert_eq!(db.ensure_session_tokens(&["a", "b", "c"], &mut mint).unwrap(), 2);
        assert_eq!(db.ensure_session_tokens(&["a", "b", "c"], &mut mint).unwrap(), 0);
        let all = db.session_tokens().unwrap();
        assert_eq!(all.len(), 3);
        assert!(all.contains(&("a".to_string(), "kept".to_string())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_database_stamped_at_the_previous_version_gets_the_token_table_and_a_backup() {
        // Version 3 is what develop had before the token table: sharing it would skip the migration
        // and leave every MCP caller untrusted.
        let dir = temp_dir("v3");
        let path = dir.join("moe.db");
        {
            let old = Db::open(&path).unwrap();
            old.conn.execute_batch("DROP TABLE session_tokens; PRAGMA user_version = 3").unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(db.session_tokens().unwrap().len(), 0, "table exists");
        assert_eq!(db.ensure_session_token("k", "t").unwrap(), "t");
        assert_eq!(std::fs::read_dir(dir.join("backups")).unwrap().count(), 1, "ADR 0040 backup before the bump");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_version_1_database_is_backed_up_before_the_token_table() {
        let dir = temp_dir("v1");
        let path = dir.join("moe.db");
        {
            let old = Db::open(&path).unwrap();
            old.conn.execute_batch("DROP TABLE session_tokens; PRAGMA user_version = 1").unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(std::fs::read_dir(dir.join("backups")).unwrap().count(), 1);
        assert_eq!(db.session_tokens().unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn card_in(db: &Db, project: &str) -> i64 {
        db.add_card(&NewCard { project: project.into(), title: "t".into(), ..Default::default() }).unwrap()
    }

    #[test]
    fn a_projects_code_is_suggested_edited_and_never_shared() {
        let db = Db::memory().unwrap();
        let (a, b) = (card_in(&db, "/p/lanterna"), card_in(&db, "/q/lanterna"));
        assert_eq!(db.card_code(a), format!("LAN-{a}"));
        let other = db.ensure_project_code("/q/lanterna").unwrap();
        assert_ne!(other, "LAN", "the same name gets another suggestion, not an error");
        assert_eq!(db.card(b).unwrap().code(), format!("{other}-{b}"));

        assert!(matches!(db.set_project_code("/q/lanterna", "lan"), Err(DbError::Code(CodeRefusal::Taken(c))) if c == "LAN"));
        assert!(matches!(db.set_project_code("/q/lanterna", "L4N"), Err(DbError::Code(CodeRefusal::Invalid))));
        assert!(db.conn.execute("UPDATE project_codes SET code = 'LAN' WHERE project = '/q/lanterna'", []).is_err(), "the table itself is UNIQUE");
        assert_eq!(db.ensure_project_code("/q/lanterna").unwrap(), other, "a refusal changes nothing");

        assert_eq!(db.set_project_code("/q/lanterna", "zed").unwrap(), "ZED");
        assert_eq!(db.card(b).unwrap().code(), format!("ZED-{b}"), "the number stays");
        assert_eq!(db.card_code(9999), "#9999");
    }

    #[test]
    fn every_written_form_finds_the_card_and_another_projects_code_does_not() {
        let db = Db::memory().unwrap();
        let (a, b) = (card_in(&db, "/p/zed"), card_in(&db, "/p/lanterna"));
        let find = |s: String| db.resolve_card(&moe_core::code::parse(&s).unwrap());
        for s in [format!("ZED-{a}"), format!("zed-{a}"), format!("{a}"), format!("#{a}")] {
            assert_eq!(find(s.clone()).unwrap(), a, "{s}");
        }
        let e = find(format!("ZED-{b}")).unwrap_err().to_string();
        assert!(e.contains(&format!("ZED-{b}")) && e.contains(&format!("LAN-{b}")), "{e}");
        assert!(matches!(find("ZED-9999".into()), Err(DbError::NoCard(9999))));
    }

    #[test]
    fn an_older_database_gets_a_code_for_every_project_with_cards() {
        let dir = temp_dir("v12codes");
        let path = dir.join("moe.db");
        let (leftover, tied, real) = {
            let old = Db::open(&path).unwrap();
            // The leftover is older and names no folder; the real project has more cards.
            let ids = (card_in(&old, "lanterna"), card_in(&old, "/q/lanterna"), card_in(&old, "/p/lanterna"));
            card_in(&old, "/p/lanterna");
            rewind_to(&old.conn, 12);
            ids
        };
        let db = Db::open(&path).unwrap();
        assert_eq!(db.card(real).unwrap().code(), format!("LAN-{real}"), "the project with the most cards gets the first suggestion");
        let second = moe_core::code::suggest("lanterna", |c| c == "LAN");
        assert_eq!(db.card(leftover).unwrap().code(), format!("{second}-{leftover}"), "on a tie the oldest chooses first");
        assert_ne!(db.card(tied).unwrap().project_code, Some(second));
        assert_eq!(db.project_codes().unwrap().len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What a database stamped at `v` looks like: the effects of the steps after `v` are missing.
    fn rewind_to(conn: &Connection, v: i64) {
        if v < 24 {
            conn.execute_batch("ALTER TABLE card_events DROP COLUMN who; ALTER TABLE card_events DROP COLUMN name").unwrap();
        }
        if v < 23 {
            conn.execute_batch("DROP TABLE moves").unwrap();
        }
        if v < 22 {
            conn.execute_batch("DROP TABLE review_rounds; DROP TABLE card_reviews; DROP TABLE review_tests").unwrap();
            for (col, _) in comment::REVIEW_COLS {
                conn.execute_batch(&format!("ALTER TABLE card_comments DROP COLUMN {col}")).unwrap();
            }
        }
        if v < 21 {
            conn.execute_batch("DROP TABLE card_comments; DROP TABLE card_members").unwrap();
        }
        if v < 20 {
            conn.execute_batch("ALTER TABLE cards DROP COLUMN part_pos").unwrap();
        }
        if v < 19 {
            conn.execute_batch("ALTER TABLE cards DROP COLUMN draft; ALTER TABLE cards DROP COLUMN answer; ALTER TABLE cards DROP COLUMN part_of").unwrap();
        }
        if v < 18 {
            conn.execute_batch("ALTER TABLE sessions DROP COLUMN contract").unwrap();
        }
        if v < 16 {
            conn.execute_batch("DROP TABLE views").unwrap();
        } else if v < 17 {
            conn.execute_batch("ALTER TABLE views DROP COLUMN ran; ALTER TABLE views DROP COLUMN commit_id").unwrap();
        }
        if v < 15 {
            conn.execute_batch("DROP INDEX card_events_design").unwrap();
        }
        if v < 14 {
            conn.execute_batch("DROP INDEX cards_issue; DROP TABLE github_boards; DROP TABLE github_cards; ALTER TABLE cards DROP COLUMN issue; ALTER TABLE cards DROP COLUMN person; ALTER TABLE cards DROP COLUMN public_spec").unwrap();
        }
        if v < 13 {
            conn.execute_batch("DROP TABLE project_codes").unwrap();
        }
        if v < 11 {
            conn.execute_batch("ALTER TABLE cards DROP COLUMN model; ALTER TABLE cards DROP COLUMN agent").unwrap();
        }
        if v < 12 {
            conn.execute_batch("ALTER TABLE cards DROP COLUMN queue_pos; ALTER TABLE cards DROP COLUMN paused_session").unwrap();
        }
        if v < 10 {
            conn.execute_batch("DROP INDEX cards_pack; ALTER TABLE cards DROP COLUMN pack_id; ALTER TABLE cards DROP COLUMN bundle").unwrap();
        }
        if v < 9 {
            conn.execute_batch("DROP TABLE watchers").unwrap();
        }
        if v < 8 {
            conn.execute_batch("DROP TABLE adr_reservations").unwrap();
        }
        if v < 7 {
            conn.execute_batch("DROP TRIGGER audit_log_no_update; DROP TRIGGER audit_log_no_delete; DROP TABLE audit_log; DROP TABLE devices").unwrap();
        }
        if v < 6 {
            conn.execute_batch("DROP TABLE personas").unwrap();
        }
        if v < 4 {
            conn.execute_batch("DROP TABLE session_tokens").unwrap();
        }
        if v < 3 {
            conn.execute_batch("ALTER TABLE cards DROP COLUMN spent_session_key; ALTER TABLE cards DROP COLUMN spent_session_tokens").unwrap();
        }
        if v < 2 {
            conn.execute_batch("ALTER TABLE cards DROP COLUMN agent_secs").unwrap();
        }
        conn.pragma_update(None, "user_version", v).unwrap();
    }

    fn columns(db: &Db, table: &str) -> Vec<String> {
        db.conn.prepare(&format!("PRAGMA table_info({table})")).unwrap().query_map([], |r| r.get::<_, String>(1)).unwrap().map(|c| c.unwrap()).collect()
    }

    #[test]
    fn the_version_numbers_are_pinned_to_the_steps_they_always_meant() {
        assert_eq!(SCHEMA_VERSION, MIGRATIONS.len() as i64);
        assert_eq!(SCHEMA_VERSION, 24, "append a step, then update this and the rewind helper");
    }

    #[test]
    fn a_log_from_before_says_who_only_where_that_is_known() {
        let dir = temp_dir("said-by");
        let path = dir.join("moe.db");
        {
            let old = Db::open(&path).unwrap();
            rewind_to(&old.conn, 23);
            let log = |kind: &str, text: &str| old.conn.execute("INSERT INTO card_events(card_id, at, kind, text) VALUES(7, 1, ?1, ?2)", params![kind, text]).unwrap();
            log("decision", "leu o diff #7: ok");
            log("decision", "use a flag");
            log("note", "leu o diff #7: ok");
            old.conn.execute("INSERT INTO personas(project, name, character, created_at, card_id) VALUES('/p', 'Lia', '', 1, 7)", []).unwrap();
            log("move", "building → validating: it works");
            log("move", "validating → building: gates failed");
        }
        let db = Db::open(&path).unwrap();
        db.log_by(7, "decision", "go left", "agent", "Ana").unwrap();
        db.log(7, "move", "inbox → building").unwrap();
        db.log(7, "note", "it began").unwrap();
        db.moved_by(7, "person", "").unwrap();
        let all = db.events(7).unwrap();
        let by: Vec<_> = all.iter().map(|e| (e.who.as_str(), e.name.as_str())).collect();
        assert_eq!(by, [("orchestrator", ""), ("", ""), ("", ""), ("agent", "Lia"), ("", ""), ("agent", "Ana"), ("person", ""), ("", "")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Card MOE-1610: a database of the version before is copied, gets the empty table and keeps every row as it was.
    #[test]
    fn a_database_of_before_the_moves_is_copied_and_keeps_all_it_had() {
        let dir = temp_dir("moves");
        let path = dir.join("moe.db");
        let said = SessionRow { key: "k".into(), agent: "claude".into(), title: "door".into(), transcript: "{\"a\":1}".into(), ..SessionRow::default() };
        {
            let mut old = Db::open(&path).unwrap();
            old.save_session_chunked(&said, &[], &[(0, "[1]")], Some(1)).unwrap();
            rewind_to(&old.conn, 22);
        }
        let mut db = Db::open(&path).unwrap();
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(db.sessions().unwrap(), std::slice::from_ref(&said));
        assert_eq!(db.transcript_parts(&["k".into()]).unwrap()[0].2, ["[1]"]);
        assert!(db.moves().unwrap().is_empty());
        let copies: Vec<PathBuf> = std::fs::read_dir(dir.join("backups")).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(copies.len(), 1);
        let copy = Connection::open(&copies[0]).unwrap();
        assert_eq!(copy.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 22);
        assert_eq!(copy.query_row("SELECT count(*) FROM sessions", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        let leaves = moves::Move { id: "1".into(), side: moves::OUT.into(), session_key: "k".into(), state: moves::PACKING.into(), ..moves::Move::default() };
        assert!(db.move_start(&leaves).unwrap());
        drop(db);
        assert_eq!(Db::open(&path).unwrap().moves().unwrap().len(), 1, "a later open runs no step again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Card MOE-1308: the board asks this at each change; it read the log of every card to find a handful of lines.
    #[test]
    fn the_design_matches_are_found_without_reading_the_log() {
        let db = Db::memory().unwrap();
        let (a, b) = (queued(&db, "a"), queued(&db, "it's b"));
        db.log(a, "decision", &format!("{DESIGN_MATCH} Home")).unwrap();
        db.log(a, "decision", "another").unwrap();
        db.log(b, "note", &format!("{DESIGN_MATCH} of a note")).unwrap();
        let found = db.events_of_kind(&[a, b], "decision", Some(DESIGN_MATCH)).unwrap();
        assert_eq!((found.len(), found[&a].len()), (1, 1));
        assert_eq!(db.events_of_kind(&[a, b], "it's", Some("d'oh")).unwrap().len(), 0, "a quote is text");
        let plan = |kind, prefix| -> String {
            let mut st = db.conn.prepare(&format!("EXPLAIN QUERY PLAN {}", events_of_kind_sql(2, kind, prefix))).unwrap();
            st.query_map([a, b], |r| r.get::<_, String>(3)).unwrap().map(|l| l.unwrap()).collect()
        };
        assert!(plan("decision", DESIGN_MATCH).contains("card_events_design"), "{}", plan("decision", DESIGN_MATCH));
        assert!(!plan("move", "").contains("card_events_design"));
    }

    fn queued(db: &Db, title: &str) -> i64 {
        db.add_card(&NewCard { project: "p".into(), title: title.into(), ..Default::default() }).unwrap()
    }

    /// Card #737: a card that never queued sorts by age; `End` and `Next` place a card; a reorder survives closing and reopening the database.
    #[test]
    fn the_queue_places_cards_at_the_end_or_the_top_and_keeps_the_order_after_a_restart() {
        let dir = temp_dir("queue");
        let path = dir.join("moe.db");
        let (a, b, c, d) = {
            let db = Db::open(&path).unwrap();
            let (a, b, c, d) = (queued(&db, "a"), queued(&db, "b"), queued(&db, "c"), queued(&db, "d"));
            assert_eq!(queue_order(&db.cards(Some("p")).unwrap()), vec![a, b, c, d], "never queued: oldest first");
            assert_eq!(db.queue_place(a, QueuePlace::End).unwrap(), vec![b, c, d, a]);
            assert_eq!(db.queue_place(d, QueuePlace::Next).unwrap(), vec![d, b, c, a]);
            assert_eq!(db.queue_reorder("p", &[c, a]).unwrap(), vec![c, a, d, b]);
            (a, b, c, d)
        };
        let db = Db::open(&path).unwrap();
        assert_eq!(queue_order(&db.cards(Some("p")).unwrap()), vec![c, a, d, b], "the order is in the database");
        db.move_card(c, "building", None, None).unwrap();
        assert_eq!(queue_order(&db.cards(Some("p")).unwrap()), vec![a, d, b], "only inbox cards queue");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Card #737: a pause puts the card first in line, remembers the session, fences the old lease and is not a `stopped` event; a lease clears it.
    #[test]
    fn a_paused_card_is_first_in_line_with_its_session_and_a_lease_clears_it() {
        let db = Db::memory().unwrap();
        let (a, b) = (queued(&db, "a"), queued(&db, "b"));
        db.lease(b, "sess-b", None, None, Duration::from_secs(60)).unwrap();
        let epoch = db.card(b).unwrap().lease_epoch;
        let after = db.pause_worker_card(b, "sess-b", "paused for #9").unwrap();
        assert_eq!((after.lane.as_str(), after.session_key.clone(), after.paused_session.as_deref(), after.lease_epoch), ("inbox", None, Some("sess-b"), epoch + 1));
        assert_eq!(queue_order(&db.cards(Some("p")).unwrap()), vec![b, a], "first in line");
        assert!(db.stopped_cards(&[b]).unwrap().is_empty(), "a pause is not a stop: Autopilot may start it");
        assert!(db.events(b).unwrap().iter().any(|e| e.kind == "paused"), "the pause is in the card's log");
        db.lease(b, "sess-b", None, None, Duration::from_secs(60)).unwrap();
        let c = db.card(b).unwrap();
        assert_eq!((c.paused_session, c.queue_pos), (None, None));
    }

    #[test]
    fn watchers_are_put_replaced_listed_and_deleted() {
        let db = Db::memory().unwrap();
        db.watcher_put("a", "owner", "/p", "{\"v\":1}", 5).unwrap();
        db.watcher_put("a", "owner", "/p", "{\"v\":2}", 6).unwrap();
        db.watcher_put("b", "owner", "/p", "{}", 7).unwrap();
        assert_eq!(db.watchers_all().unwrap(), vec![("a".into(), "{\"v\":2}".into()), ("b".into(), "{}".into())]);
        db.watcher_delete("a").unwrap();
        assert_eq!(db.watchers_all().unwrap().len(), 1);
    }

    /// Card MOE-1351: the Views of a project outlive the reading of their conversation, keep their pictures and go with it.
    #[test]
    fn views_are_of_their_project_and_go_with_their_session() {
        let db = Db::memory().unwrap();
        let hash = "a".repeat(64);
        let view = |of: &str, title: &str| ViewRow { session_key: of.into(), title: title.into(), steps: format!("[{{\"picture\":\"{hash}\"}}]"), ..ViewRow::default() };
        db.view_put("/p", &view("s1", "one")).unwrap();
        db.view_put("/p", &view("s2", "two")).unwrap();
        db.view_put("/other", &view("s3", "three")).unwrap();
        let titles = |of: &str, most| db.views_of(of, most).unwrap().into_iter().map(|v| v.title).collect::<Vec<_>>();
        assert_eq!(titles("/p", 9), ["two", "one"]);
        assert_eq!(titles("/p", 1), ["two"]);
        assert!(db.referenced_hashes().unwrap().contains(&hash));
        db.delete_session("s2").unwrap();
        assert_eq!(titles("/p", 9), ["one"]);
        // A test Moe ran is there once, as it ended the last time; what an agent said of the same name stays.
        for commit in ["a1", "b2"] {
            db.view_put("/p", &ViewRow { ran: true, commit: commit.into(), ..view("s1", "one") }).unwrap();
        }
        let all = db.views_of("/p", 9).unwrap();
        assert_eq!(all.iter().map(|v| (v.ran, v.commit.as_str())).collect::<Vec<_>>(), [(true, "b2"), (false, "")]);
        assert_eq!(db.view("/p", all[0].id).unwrap().as_ref(), Some(&all[0]));
        assert_eq!(db.view("/other", all[0].id).unwrap(), None);
        // Card MOE-1354: the person takes one away, of this project and only that one.
        assert_eq!(db.view_delete("/other", all[0].id).unwrap(), None);
        assert_eq!(db.view_delete("/p", all[0].id).unwrap().as_deref(), Some("s1"));
        assert_eq!(db.views_of("/p", 9).unwrap(), all[1..]);
        assert!(db.referenced_hashes().unwrap().contains(&hash), "another one has the same picture");
    }

    /// Card #745: a card keeps the worker model it was added with, can change or clear it, and an old card has none.
    #[test]
    fn a_card_keeps_its_worker_model_and_engine() {
        let dir = temp_dir("card-model");
        let db = Db::open(&dir.join("moe.db")).unwrap();
        let plain = db.add_card(&NewCard { project: "p".into(), title: "plain".into(), ..Default::default() }).unwrap();
        let set = db.add_card(&NewCard { project: "p".into(), title: "set".into(), model: Some("opus".into()), agent: Some("claude".into()), ..Default::default() }).unwrap();
        assert_eq!((db.card(plain).unwrap().model, db.card(plain).unwrap().agent), (None, None));
        assert_eq!((db.card(set).unwrap().model.as_deref(), db.card(set).unwrap().agent.as_deref()), (Some("opus"), Some("claude")));
        let changed = db.set_card_model(plain, Some("sonnet"), None).unwrap();
        assert_eq!((changed.model.as_deref(), changed.agent), (Some("sonnet"), None));
        assert_eq!(db.set_card_model(set, None, None).unwrap().model, None);
        assert!(db.set_card_model(999, None, None).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fresh_database_reaches_the_last_version_without_a_backup() {
        let dir = temp_dir("fresh-len");
        let db = Db::open(&dir.join("moe.db")).unwrap();
        assert_eq!(user_version(&db), MIGRATIONS.len() as i64);
        assert!(!dir.join("backups").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_database_at_each_older_version_migrates_without_duplicate_columns_and_keeps_its_data() {
        for v in 1..SCHEMA_VERSION {
            let dir = temp_dir(&format!("stamp{v}"));
            let path = dir.join("moe.db");
            let id = {
                let old = Db::open(&path).unwrap();
                let id = old.add_card(&NewCard { project: "p".into(), title: "kept".into(), ..Default::default() }).unwrap();
                rewind_to(&old.conn, v);
                id
            };
            let db = Db::open(&path).unwrap();
            assert_eq!(user_version(&db), SCHEMA_VERSION, "from v{v}");
            for t in ["cards", "sessions"] {
                let cols = columns(&db, t);
                let mut uniq = cols.clone();
                uniq.sort();
                uniq.dedup();
                assert_eq!(cols.len(), uniq.len(), "duplicate column in {t} from v{v}");
            }
            for c in ["agent_secs", "spent_session_key", "spent_session_tokens", "heal_attempts", "pack_id", "bundle", "model", "agent", "queue_pos", "paused_session", "issue", "person", "public_spec"] {
                assert!(columns(&db, "cards").iter().any(|x| x == c), "{c} missing from v{v}");
            }
            assert_eq!(db.card(id).unwrap().title, "kept");
            assert_eq!(db.session_tokens().unwrap().len(), 0, "table exists");
            assert!(db.personas(None).unwrap().is_empty(), "personas table exists from v{v}");
            assert_eq!(std::fs::read_dir(dir.join("backups")).unwrap().count(), 1, "ADR 0040 backup from v{v}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Card MOE-1591: what was written before the rounds, a note and a comment, is read as it was.
    #[test]
    fn the_rounds_come_to_a_database_with_notes_and_comments_and_keep_them() {
        let dir = temp_dir("rounds");
        let path = dir.join("moe.db");
        let id = {
            let old = Db::open(&path).unwrap();
            let id = queued(&old, "reviewed");
            old.move_card(id, "building", None, Some("fix a.rs:3")).unwrap();
            old.add_comment(&comment::Comment { card_id: id, who: "person".into(), text: "go on".into(), state: comment::SAID.into(), ..Default::default() }).unwrap();
            rewind_to(&old.conn, 21);
            id
        };
        let mut db = Db::open(&path).unwrap();
        assert_eq!(db.card(id).unwrap().note.as_deref(), Some("fix a.rs:3"));
        assert!(db.events(id).unwrap().iter().any(|e| e.text.ends_with("fix a.rs:3")));
        let said = db.comments(id).unwrap();
        assert_eq!((said.len(), said[0].text.as_str(), said[0].round, said[0].mark.as_str()), (1, "go on", None, ""));
        assert!(db.rounds(id).unwrap().is_empty() && db.round_open(id).unwrap().is_none());
        assert_eq!(db.open_round(id, "abc", "", "", &[]).unwrap().n, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn personas_seed_once_are_claimed_one_card_at_a_time_and_keep_experience() {
        let dir = temp_dir("personas");
        let db = Db::open(&dir.join("moe.db")).unwrap();
        let seeds = [("A", "calm"), ("B", "quick")];
        db.seed_personas("/p", &seeds).unwrap();
        db.seed_personas("/p", &seeds).unwrap();
        db.seed_personas("/q", &seeds).unwrap();
        let ps = db.personas(Some("/p")).unwrap();
        assert_eq!(ps.len(), 2, "seeding twice adds nothing");
        assert_eq!((ps[0].lessons.as_str(), ps[0].areas.as_str(), ps[0].card_id), ("[]", "{}", None));
        assert!(db.claim_persona(ps[0].id, 7).unwrap());
        assert!(db.claim_persona(ps[0].id, 7).unwrap(), "the holder may claim again");
        assert!(!db.claim_persona(ps[0].id, 8).unwrap(), "busy with another card");
        db.save_persona_experience(ps[0].id, r#"["x"]"#, r#"{"crates/a":1}"#).unwrap();
        db.release_persona(7).unwrap();
        let again = db.personas(Some("/p")).unwrap();
        assert_eq!((again[0].card_id, again[0].lessons.as_str()), (None, r#"["x"]"#));
        assert!(db.claim_persona(ps[0].id, 8).unwrap());
        assert_eq!(db.personas(None).unwrap().len(), 4);
    }

    #[test]
    fn adr_numbers_are_reserved_above_the_floor_and_never_twice() {
        let mut db = Db::memory().unwrap();
        assert_eq!(db.reserve_adr_number("/p", Some(1), "a", 69).unwrap(), 70);
        assert_eq!(db.reserve_adr_number("/p", Some(2), "b", 69).unwrap(), 71, "the same floor does not give the same number");
        assert_eq!(db.reserve_adr_number("/p", None, "c", 80).unwrap(), 81, "a higher floor wins");
        assert_eq!(db.reserve_adr_number("/q", None, "d", 0).unwrap(), 1, "projects count apart");
        assert_eq!(db.adr_reservations("/p").unwrap().iter().map(|r| r.0).collect::<Vec<_>>(), [70, 71, 81]);
        assert!(db.release_adr_number("/p", 81).unwrap());
        assert!(!db.release_adr_number("/p", 81).unwrap());
        assert_eq!(db.reserve_adr_number("/p", None, "e", 0).unwrap(), 72);
    }

    #[test]
    fn the_adr_reservations_step_is_additive_on_an_old_database() {
        let dir = moe_tmp::TempPath::new("moe-adr-res", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moe.db");
        {
            let old = Db::open(&path).unwrap();
            old.conn.execute_batch("DROP TABLE adr_reservations; PRAGMA user_version = 7").unwrap();
        }
        let mut db = Db::open(&path).unwrap();
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(db.reserve_adr_number("/p", None, "x", 0).unwrap(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copy_of_a_populated_database_keeps_every_row_through_the_personas_step() {
        let dir = temp_dir("personas-copy");
        let path = dir.join("moe.db");
        {
            let old = Db::open(&path).unwrap();
            old.add_card(&NewCard { project: "p".into(), title: "kept".into(), ..Default::default() }).unwrap();
            rewind_to(&old.conn, 5);
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(db.cards(None).unwrap().len(), 1);
        assert_eq!(std::fs::read_dir(dir.join("backups")).unwrap().count(), 1);
        // Idempotent: reopening does not run the step again.
        drop(db);
        assert!(Db::open(&path).is_ok());
    }

    /// Manual check on a real database: `MOE_REAL_DB_COPY=/path/to/copy/moe.db cargo test -p moe-db real_database_copy -- --ignored`.
    /// Point it at a COPY (a `sqlite3 .backup`), never the live file.
    #[test]
    #[ignore = "needs MOE_REAL_DB_COPY, a copy of a real moe.db"]
    fn real_database_copy_migrates_with_a_backup_and_keeps_its_rows() {
        let path = std::path::PathBuf::from(std::env::var("MOE_REAL_DB_COPY").expect("MOE_REAL_DB_COPY"));
        let count = |p: &Path, t: &str| Connection::open(p).unwrap().query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap();
        let (cards, sessions) = (count(&path, "cards"), count(&path, "sessions"));
        let db = Db::open(&path).unwrap();
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(db.cards(None).unwrap().len() as i64, cards);
        assert_eq!(count(&path, "sessions"), sessions);
        assert_eq!(db.personas(None).unwrap().len(), 0);
        assert!(path.parent().unwrap().join("backups").read_dir().unwrap().count() >= 1, "ADR 0040 backup");
    }

    #[test]
    fn only_the_steps_after_the_stamp_run_and_in_order() {
        use std::sync::Mutex;
        static RAN: Mutex<Vec<i64>> = Mutex::new(Vec::new());
        fn step(n: i64) -> i64 {
            RAN.lock().unwrap().push(n);
            n
        }
        let steps: &[Migration] = &[
            |c| { step(1); c.execute_batch("CREATE TABLE t(a)")?; Ok(()) },
            // depends on the column the previous step created
            |c| { step(2); c.execute_batch("ALTER TABLE t ADD COLUMN b; UPDATE t SET b = a")?; Ok(()) },
            |c| { step(3); c.execute_batch("ALTER TABLE t ADD COLUMN c; UPDATE t SET c = b")?; Ok(()) },
        ];
        let conn = Connection::open_in_memory().unwrap();
        run_steps(&conn, steps, 0).unwrap();
        assert_eq!(*RAN.lock().unwrap(), vec![1, 2, 3]);
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 3);
        RAN.lock().unwrap().clear();
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE t(a); ALTER TABLE t ADD COLUMN b; PRAGMA user_version = 2").unwrap();
        run_steps(&conn, steps, 2).unwrap();
        assert_eq!(*RAN.lock().unwrap(), vec![3]);
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 3);
    }

    // ---- card #300: zstd slices and image files ----------------------------------------------

    fn session(key: &str) -> SessionRow {
        SessionRow { key: key.into(), agent: "claude".into(), cwd: "/x".into(), perm_mode: "default".into(), role: "chat".into(), transcript: "{}".into(), ..Default::default() }
    }

    fn typeof_chunk(db: &Db, key: &str, idx: i64) -> String {
        db.conn.query_row("SELECT typeof(body) FROM session_chunks WHERE key = ?1 AND idx = ?2", params![key, idx], |r| r.get(0)).unwrap()
    }

    fn legacy_slice(db: &Db, key: &str, idx: i64, body: &str) {
        db.conn.execute("INSERT INTO session_chunks(key, idx, body) VALUES(?1, ?2, ?3)", params![key, idx, body]).unwrap();
    }

    #[test]
    fn writes_are_compressed_and_reads_accept_old_and_new_slices_together() {
        let dir = temp_dir("zstd-mixed");
        let mut db = Db::open(&dir.path().join("moe.db")).unwrap();
        let mut s = session("a");
        s.transcript = r#"{"title":"row"}"#.repeat(50);
        db.save_session_chunked(&s, &[], &[(0, r#"["new0"]"#), (1, r#"["new1"]"#)], Some(2)).unwrap();
        assert_eq!(typeof_chunk(&db, "a", 0), "blob", "writers always compress");
        // An old build's slice and row: plain TEXT.
        db.conn.execute("DELETE FROM session_chunks WHERE key = 'a' AND idx = 1", []).unwrap();
        legacy_slice(&db, "a", 1, r#"["old1"]"#);
        db.conn.execute("UPDATE sessions SET transcript = ?1 WHERE key = 'a'", [&s.transcript]).unwrap();
        assert_eq!(typeof_chunk(&db, "a", 1), "text");
        let parts = db.transcript_parts(&["a".to_string()]).unwrap();
        assert_eq!(parts[0].1, s.transcript);
        assert_eq!(parts[0].2, vec![r#"["new0"]"#.to_string(), r#"["old1"]"#.to_string()]);
        assert_eq!(db.sessions().unwrap()[0].transcript, s.transcript);
        assert_eq!(db.all_chunks().unwrap()["a"].len(), 2);
    }

    #[test]
    fn a_blob_that_is_not_a_zstd_frame_is_an_error() {
        let dir = temp_dir("zstd-garbage");
        let db = Db::open(&dir.path().join("moe.db")).unwrap();
        db.conn.execute("INSERT INTO session_chunks(key, idx, body) VALUES('a', 0, ?1)", [b"[1]".to_vec()]).unwrap();
        assert!(db.transcript_parts(&["a".to_string()]).is_ok(), "no session row: skipped");
        db.save_session(&session("a")).unwrap();
        db.conn.execute("INSERT INTO session_chunks(key, idx, body) VALUES('a', 0, ?1)", [b"[1]".to_vec()]).unwrap_or(0);
        db.conn.execute("UPDATE session_chunks SET body = ?1 WHERE key = 'a'", [b"[1]".to_vec()]).unwrap();
        assert!(db.transcript_parts(&["a".to_string()]).is_err());
    }

    #[test]
    fn images_are_written_to_files_named_by_hash_and_read_back() {
        let dir = temp_dir("obj-save");
        let mut db = Db::open(&dir.path().join("moe.db")).unwrap();
        let h = objects::sha256_hex(b"png-bytes");
        db.save_session_chunked(&session("a"), &[(&h, "image/png", b"png-bytes")], &[(0, &format!(r#"[{{"sha256":"{h}"}}]"#))], Some(1)).unwrap();
        assert!(dir.path().join("objects").join(&h[..2]).join(format!("{h}.png")).is_file());
        assert_eq!(db.conn.query_row("SELECT count(*) FROM blobs", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "not in the database");
        assert_eq!(db.get_blob(&h).unwrap().unwrap(), b"png-bytes");
        // A legacy row still reads when there is no file.
        let h2 = objects::sha256_hex(b"old");
        db.conn.execute("INSERT INTO blobs(hash, mime, bytes, created_at) VALUES(?1, 'image/png', ?2, 0)", params![h2, b"old".to_vec()]).unwrap();
        let got = db.get_blobs(&[h.clone(), h2.clone(), "0".repeat(64)]).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[&h2], b"old");
    }

    #[test]
    fn a_failed_file_write_keeps_the_image_in_the_database() {
        let dir = temp_dir("obj-fail");
        let mut db = Db::open(&dir.path().join("moe.db")).unwrap();
        std::fs::write(dir.path().join("objects"), b"a file where the directory should be").unwrap();
        let h = objects::sha256_hex(b"px");
        db.save_session_chunked(&session("a"), &[(&h, "image/png", b"px")], &[(0, &format!(r#"["{h}"]"#))], Some(1)).unwrap();
        assert_eq!(db.get_blob(&h).unwrap().unwrap(), b"px");
        assert_eq!(db.conn.query_row("SELECT count(*) FROM blobs", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    #[test]
    fn gc_keeps_referenced_images_and_removes_unreferenced_rows_and_files() {
        let dir = temp_dir("obj-gc");
        let mut db = Db::open(&dir.path().join("moe.db")).unwrap();
        let keep = objects::sha256_hex(b"keep");
        let drop_file = objects::sha256_hex(b"drop-file");
        let keep_row = objects::sha256_hex(b"keep-row");
        let drop_row = objects::sha256_hex(b"drop-row");
        // keep: referenced from a compressed slice; keep_row: from a legacy text row.
        db.save_session_chunked(&session("a"), &[(&keep, "image/png", b"keep"), (&drop_file, "image/png", b"drop-file")], &[(0, &format!(r#"[{{"sha256":"{keep}"}}]"#))], Some(1)).unwrap();
        let mut b = session("b");
        b.transcript = format!(r#"{{"items":[{{"sha256":"{keep_row}"}}]}}"#);
        db.save_session(&b).unwrap();
        db.conn.execute("UPDATE sessions SET transcript = ?1 WHERE key = 'b'", [&b.transcript]).unwrap();
        for (h, bytes) in [(&keep_row, b"keep-row".to_vec()), (&drop_row, b"drop-row".to_vec())] {
            db.conn.execute("INSERT INTO blobs(hash, mime, bytes, created_at) VALUES(?1, 'image/png', ?2, 0)", params![h, bytes]).unwrap();
        }
        assert_eq!(db.gc_blobs().unwrap(), 2, "one file and one row");
        assert!(db.get_blob(&keep).unwrap().is_some());
        assert!(db.get_blob(&keep_row).unwrap().is_some());
        assert!(db.get_blob(&drop_file).unwrap().is_none());
        assert!(db.get_blob(&drop_row).unwrap().is_none());
        assert_eq!(db.gc_blobs().unwrap(), 0);
    }

    #[test]
    fn gc_deletes_nothing_when_a_value_cannot_be_read() {
        let dir = temp_dir("obj-gc-bad");
        let mut db = Db::open(&dir.path().join("moe.db")).unwrap();
        let h = objects::sha256_hex(b"x");
        db.save_session_chunked(&session("a"), &[(&h, "image/png", b"x")], &[], Some(0)).unwrap();
        db.conn.execute("INSERT INTO session_chunks(key, idx, body) VALUES('a', 0, ?1)", [b"junk".to_vec()]).unwrap();
        assert!(db.gc_blobs().is_err());
        assert!(db.get_blob(&h).unwrap().is_some());
    }

    /// A database as the previous build left it: TEXT slices and rows, images in `blobs`.
    fn legacy_db(path: &Path, slices: usize, images: usize) -> Vec<String> {
        let db = Db::open(path).unwrap();
        db.save_session(&session("a")).unwrap();
        db.save_session(&session("b")).unwrap();
        db.conn.execute("UPDATE sessions SET transcript = '{\"t\":1}'", []).unwrap();
        for i in 0..slices {
            legacy_slice(&db, if i % 2 == 0 { "a" } else { "b" }, i as i64 / 2, &format!(r#"["slice {i}"]"#));
        }
        let mut hashes = vec![];
        for i in 0..images {
            let bytes = format!("image {i}").into_bytes();
            let h = objects::sha256_hex(&bytes);
            db.conn.execute("INSERT INTO blobs(hash, mime, bytes, created_at) VALUES(?1, 'image/png', ?2, 0)", params![h, bytes]).unwrap();
            hashes.push(h);
        }
        db.conn.execute("UPDATE settings SET v = 'pending' WHERE k = 'zstd_migration'", []).unwrap();
        hashes
    }

    fn drain(db: &mut Db) -> Progress {
        loop {
            match db.storage_migration_step().unwrap() {
                Progress::More => {}
                other => return other,
            }
        }
    }

    #[test]
    fn the_migration_converts_everything_and_keeps_a_backup_first() {
        let dir = temp_dir("mig-full");
        let path = dir.path().join("moe.db");
        let hashes = legacy_db(&path, 40, 9);
        let mut db = Db::open(&path).unwrap();
        assert_eq!(drain(&mut db), Progress::Done);
        assert_eq!(db.conn.query_row("SELECT count(*) FROM session_chunks WHERE typeof(body) = 'text'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert_eq!(db.conn.query_row("SELECT count(*) FROM sessions WHERE typeof(transcript) = 'text'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert_eq!(db.conn.query_row("SELECT count(*) FROM blobs", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert_eq!(db.sessions().unwrap()[0].transcript, r#"{"t":1}"#);
        assert_eq!(db.all_chunks().unwrap()["a"][3], r#"["slice 6"]"#);
        assert_eq!(db.get_blobs(&hashes).unwrap().len(), 9);
        assert_eq!(db.setting("zstd_migration").unwrap().as_deref(), Some("done"));
        assert_eq!(db.setting("zstd_vacuum").unwrap().as_deref(), Some("done"));
        let backup = db.setting("zstd_backup").unwrap().unwrap();
        assert!(Path::new(&backup).is_file(), "the pre-migration copy exists");
        // The copy still holds the legacy rows.
        let old = Connection::open(&backup).unwrap();
        assert_eq!(old.query_row("SELECT count(*) FROM blobs", [], |r| r.get::<_, i64>(0)).unwrap(), 9);
        assert_eq!(drain(&mut db), Progress::Done, "a finished migration is a no-op");
    }

    #[test]
    fn a_migration_stopped_mid_batch_resumes_and_every_row_stays_readable() {
        let count = |db: &Db, sql: &str| db.conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        let dir = temp_dir("mig-resume");
        let path = dir.path().join("moe.db");
        let hashes = legacy_db(&path, 100, 9);
        {
            let mut db = Db::open(&path).unwrap();
            for _ in 0..2 {
                assert_eq!(db.storage_migration_step().unwrap(), Progress::More);
            }
            // The process dies here: some slices compressed, some not.
            let texts = count(&db, "SELECT count(*) FROM session_chunks WHERE typeof(body) = 'text'");
            assert!(texts > 0 && texts < 100, "stopped halfway: {texts}");
            assert_eq!(db.all_chunks().unwrap()["a"].len(), 50, "mixed rows read fine");
        }
        {
            let mut db = Db::open(&path).unwrap();
            for _ in 0..6 {
                assert_eq!(db.storage_migration_step().unwrap(), Progress::More);
            }
            // Dies again, with the slices done and the images half moved.
            let left = count(&db, "SELECT count(*) FROM blobs");
            assert!(left > 0 && left < 9, "images halfway: {left}");
            assert_eq!(db.get_blobs(&hashes).unwrap().len(), 9, "every image readable, from a file or a row");
        }
        let mut db = Db::open(&path).unwrap();
        assert_eq!(drain(&mut db), Progress::Done);
        assert_eq!(db.all_chunks().unwrap()["b"][49], r#"["slice 99"]"#);
        assert_eq!(db.get_blobs(&hashes).unwrap().len(), 9);
        assert_eq!(count(&db, "SELECT count(*) FROM blobs"), 0);
    }

    /// MOE-1522: each way a session is written keeps what it may change.
    #[test]
    fn the_contract_of_a_session_is_kept_by_every_write() {
        let mut db = Db::memory().unwrap();
        let with = |c: Option<&str>| SessionRow { contract: c.map(Into::into), ..session("a") };
        let kept = |db: &Db| db.session_rows().unwrap()[0].contract.clone();
        db.save_session(&with(None)).unwrap();
        assert_eq!(kept(&db), None);
        db.save_session(&with(Some("one"))).unwrap();
        assert_eq!(kept(&db).as_deref(), Some("one"));
        assert!(db.update_session_row(&with(Some("two"))).unwrap());
        assert_eq!(kept(&db).as_deref(), Some("two"));
        assert_eq!((db.update_session_rows(&[with(Some("three"))]).unwrap(), db.update_session_rows(&[with(Some("three"))]).unwrap()), (1, 0));
        assert_eq!(db.sessions().unwrap()[0].contract.as_deref(), Some("three"));
    }

    #[test]
    fn update_session_rows_is_one_transaction_that_rolls_back_whole() {
        let dir = temp_dir("rows-atomic");
        let path = dir.path().join("moe.db");
        let mut db = Db::open(&path).unwrap();
        let row = |k: &str, title: &str| SessionRow { key: k.into(), agent: "claude".into(), cwd: "/x".into(), title: title.into(), perm_mode: "default".into(), role: "chat".into(), ..Default::default() };
        for k in ["a", "b", "c"] {
            db.save_session_with_blobs(&row(k, "t"), &[]).unwrap();
        }
        // Unchanged rows: no write at all.
        assert_eq!(db.update_session_rows(&[row("a", "t"), row("b", "t"), row("c", "t")]).unwrap(), 0);
        // A crash/error on the last row of the batch (a trigger makes it fail) undoes the earlier ones.
        db.conn.execute_batch("CREATE TRIGGER boom BEFORE UPDATE ON sessions WHEN NEW.title = 'boom' BEGIN SELECT RAISE(ABORT, 'boom'); END;").unwrap();
        assert!(db.update_session_rows(&[row("a", "new"), row("b", "new"), row("c", "boom")]).is_err());
        drop(db);
        let db = Db::open(&path).unwrap();
        assert!(db.sessions().unwrap().iter().all(|r| r.title == "t"), "all or nothing");
    }

    #[test]
    fn a_blob_row_survives_a_failed_file_write_and_the_migration_reports_incomplete() {
        let dir = temp_dir("mig-fail");
        let path = dir.path().join("moe.db");
        let hashes = legacy_db(&path, 2, 3);
        std::fs::write(dir.path().join("objects"), b"in the way").unwrap();
        let mut db = Db::open(&path).unwrap();
        assert_eq!(drain(&mut db), Progress::Incomplete);
        assert_eq!(db.conn.query_row("SELECT count(*) FROM blobs", [], |r| r.get::<_, i64>(0)).unwrap(), 3, "no row deleted");
        assert_eq!(db.get_blobs(&hashes).unwrap().len(), 3, "still readable");
        assert_ne!(db.setting("zstd_migration").unwrap().as_deref(), Some("done"));
        // Fixed: the next run moves them.
        std::fs::remove_file(dir.path().join("objects")).unwrap();
        assert_eq!(drain(&mut db), Progress::Done);
        assert_eq!(db.get_blobs(&hashes).unwrap().len(), 3);
    }

    #[test]
    fn a_blob_whose_hash_is_not_its_content_is_never_deleted() {
        let dir = temp_dir("mig-badhash");
        let path = dir.path().join("moe.db");
        legacy_db(&path, 0, 0);
        let mut db = Db::open(&path).unwrap();
        db.conn.execute("INSERT INTO blobs(hash, mime, bytes, created_at) VALUES(?1, 'image/png', ?2, 0)", params!["f".repeat(64), b"not that".to_vec()]).unwrap();
        assert_eq!(drain(&mut db), Progress::Incomplete);
        assert_eq!(db.conn.query_row("SELECT count(*) FROM blobs", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    #[test]
    fn opening_a_pre_zstd_database_takes_a_backup_and_records_it_for_the_migration() {
        let dir = temp_dir("mig-gate");
        let path = dir.path().join("moe.db");
        legacy_db(&path, 2, 1);
        {
            let old = Db::open(&path).unwrap();
            old.conn.execute_batch("DELETE FROM settings WHERE k IN ('zstd_migration', 'zstd_backup'); PRAGMA user_version = 4").unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(user_version(&db), SCHEMA_VERSION);
        assert_eq!(db.setting("zstd_migration").unwrap().as_deref(), Some("pending"));
        let backup = db.setting("zstd_backup").unwrap().unwrap();
        assert!(backup.contains("moe-pre-user-version-") && Path::new(&backup).is_file());
    }

    /// Card #300 measurement on a COPY of moe.db: `MOE_BENCH_DB=/copy/moe.db cargo test -p moe-db
    /// bench_storage_migration -- --ignored --nocapture`. Never point it at the live file.
    #[test]
    #[ignore = "needs MOE_BENCH_DB, a copy of a real moe.db"]
    fn bench_storage_migration() {
        let Ok(path) = std::env::var("MOE_BENCH_DB") else { return };
        let path = PathBuf::from(path);
        let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
        println!("before: db {} bytes, wal {} bytes", size(&path), size(&path.with_extension("db-wal")));
        let mut db = Db::open(&path).unwrap();
        let t = std::time::Instant::now();
        let mut steps = 0;
        let end = loop {
            steps += 1;
            match db.storage_migration_step().unwrap() {
                Progress::More => {}
                other => break other,
            }
        };
        println!("migration: {end:?} in {:?}, {steps} steps", t.elapsed());
        println!("after: db {} bytes, wal {} bytes, objects {} bytes", size(&path), size(&path.with_extension("db-wal")), db.objects.as_ref().unwrap().size());
    }

    #[test]
    fn only_runs_of_64_hex_digits_are_hashes_wherever_they_are() {
        let every_byte = |t: &str| -> std::collections::HashSet<String> { t.split(|c| !matches!(c, '0'..='9' | 'a'..='f')).filter(|r| r.len() == 64).map(String::from).collect() };
        for before in 0..130 {
            for run in [63, 64, 65, 128] {
                for (gap, after) in [("-", 0), ("é", 64), ("G", 63), ("\"", 65)] {
                    let digits = |n: usize, from: usize| (0..n).map(|i| char::from(b"0123456789abcdef"[(i * 7 + from) % 16])).collect::<String>();
                    let text = format!("{}{gap}{}{gap}{}", "x".repeat(before), digits(run, 1), digits(after, 5));
                    let mut found = std::collections::HashSet::new();
                    scan_hashes(&text, &mut found);
                    assert_eq!(found, every_byte(&text), "{text}");
                }
            }
        }
    }
}
