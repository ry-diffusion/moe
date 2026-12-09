//! Autopilot (ADR 0006 rails, card #149): Moe itself does what the orchestrator did by hand on
//! each [moe] note: integrate ready cards, start the next inbox card when a slot frees, and
//! (for the project that builds Moe) rebuild and restart the app at a quiet moment. Deterministic
//! Rust, no LLM turn. The decisions are pure functions below, tested; `Moe::autopilot_tick`
//! reads the app and acts.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use moe_db::Card;

use crate::store;
use super::{git, project_key};
use crate::orchestra::state::ProjectProbe;

/// What a worker's own build writes on top of the cloned target (measured, ADR 0036).
pub const WORKER_COST_BYTES: u64 = WORKER_COST_GB << 30;
pub const WORKER_COST_GB: u64 = 4;
/// Margin kept on top of the worker cost.
pub const FREE_MARGIN_BYTES: u64 = 2 << 30;
/// The window must have had no keystroke for this long before a restart.
pub const IDLE_BEFORE_RESTART: Duration = Duration::from_secs(120);
/// A worker or reviewer younger than this blocks a restart.
pub const AGENT_GRACE: Duration = Duration::from_secs(120);
/// The restart is announced this long ahead.
pub const ANNOUNCE: Duration = Duration::from_secs(30);
/// What "Postpone" waits.
pub const POSTPONE: Duration = Duration::from_mins(15);
pub const RESTART_TOAST: &str = "autopilot-restart";

// ---- the setting ---------------------------------------------------------------------

/// Autopilot is on by default for a project that has an orchestrator.
pub fn autopilot_default(has_orchestrator: bool) -> bool {
    has_orchestrator
}

pub fn autopilot_enabled(project: &Path, has_orchestrator: bool) -> bool {
    let v = store::setting(&format!("autopilot:{}", project_key(project)));
    setting_value(v.as_deref(), has_orchestrator)
}

pub fn setting_value(stored: Option<&str>, has_orchestrator: bool) -> bool {
    match stored {
        Some("1") => true,
        Some("0") => false,
        _ => autopilot_default(has_orchestrator),
    }
}

pub fn set_autopilot(project: &Path, on: bool) {
    tracing::info!(project = %project.display(), on, "autopilot toggled");
    store::set_setting("autopilot", &format!("autopilot:{}", project_key(project)), if on { "1" } else { "0" });
}

// ---- picking the next card -----------------------------------------------------------

/// An inbox card as the picker sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: i64,
    pub urgent: bool,
    pub created_at: i64,
    pub blocked: bool,
    pub held: bool,
}

/// The next card to start: unblocked, not held back, urgent first, then the oldest.
pub fn next_card(c: &[Candidate]) -> Option<i64> {
    c.iter().filter(|c| !c.blocked && !c.held).min_by_key(|c| (!c.urgent, c.created_at, c.id)).map(|c| c.id)
}

// ---- when the app may restart --------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quiet {
    /// Since the last keystroke in the window.
    pub idle: Duration,
    /// The composer (or another focused input) holds text.
    pub typed_text: bool,
    /// A dialog, popup or picker is open.
    pub popup_open: bool,
    /// The youngest running worker or reviewer.
    pub youngest_agent: Option<Duration>,
    /// An integrate (merge and gates) is running.
    pub integrating: bool,
    /// A card sits in validating: its gates or reviewer are running.
    pub validating: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotYet {
    Active,
    TypedText,
    Popup,
    FreshAgent,
    Integrating,
    Validating,
}

pub fn restart_guard(q: &Quiet) -> Result<(), NotYet> {
    if q.idle < IDLE_BEFORE_RESTART {
        Err(NotYet::Active)
    } else if q.typed_text {
        Err(NotYet::TypedText)
    } else if q.popup_open {
        Err(NotYet::Popup)
    } else if q.integrating {
        Err(NotYet::Integrating)
    } else if q.validating {
        Err(NotYet::Validating)
    } else if q.youngest_agent.is_some_and(|a| a < AGENT_GRACE) {
        Err(NotYet::FreshAgent)
    } else {
        Ok(())
    }
}

// ---- disk and the Moe project ---------------------------------------------------------

/// Free bytes the project needs before a worker starts or a card integrates: `min_free_gb` of
/// its `.moe/worktree.toml`, else the worker cost plus a margin (ADR 0036).
pub fn min_free_bytes(project: &Path) -> u64 {
    super::worktree_scripts(project).and_then(|s| s.min_free_gb).map_or(WORKER_COST_BYTES + FREE_MARGIN_BYTES, |g| g << 30)
}

/// The floor for an integrate: the usual floor plus a cold build when the private integrate target (ADR 0041)
/// does not exist yet. Its volume (Moe's data dir) counts as well as the checkout's.
pub fn integrate_min_free_bytes(project: &Path) -> u64 {
    let cold = if super::integrate_target_dir(project).is_dir() { 0 } else { WORKER_COST_BYTES };
    min_free_bytes(project) + cold
}

/// Free bytes the integrate can count on: the smaller of the checkout's volume and the private target's.
pub fn integrate_free_bytes(project: &Path) -> Option<u64> {
    [free_bytes(project), free_bytes(&moe_db::data_dir())].into_iter().flatten().min()
}

pub fn disk_ok(free: u64, min: u64) -> bool {
    free >= min
}

/// Whether integrate waits: low disk, or no more room than when the gates last hit ENOSPC.
pub fn integrate_waits(free: Option<u64>, min: u64, failed_at: Option<u64>) -> bool {
    free.is_some_and(|f| !disk_ok(f, min) || failed_at.is_some_and(|x| f <= x))
}

/// Free bytes under `dir` (`df -Pk`); None when it cannot be read, which never blocks work.
pub fn free_bytes(dir: &Path) -> Option<u64> {
    let out = std::process::Command::new("df").arg("-Pk").arg(dir).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().nth(1)?.split_whitespace().nth(3)?.parse::<u64>().ok().map(|k| k * 1024)
}

/// The project whose repo builds this app.
pub fn is_moe_project(project: &Path) -> bool {
    project.join("crates/moe").is_dir() && project.join("bundle.sh").is_file()
}

// ---- the snapshot a tick decides on ------------------------------------------------------

/// What a tick needs to know about one project (read on the main thread, cheap).
pub struct ProbeRequest {
    pub project: PathBuf,
    pub base: Option<String>,
    /// A card is ready: only then does anything look at the checkout.
    pub has_ready: bool,
}

/// What a tick read from disk and git for one project. Git runs only when a card is ready:
/// nothing else looks at the checkout.
/// What a probe can tell (its gather and verdicts need shell-side helpers).
pub trait ProbeExt: Sized {
    fn gather(req: &ProbeRequest) -> Self;
    fn clean_or_unknown(probe: Option<&Self>) -> bool;
    fn blocker(&self) -> Option<&'static str>;
}

impl ProbeExt for ProjectProbe {
    fn gather(req: &ProbeRequest) -> Self {
        let project = req.project.as_path();
        let mut probe = Self { base: req.base.clone(), free: integrate_free_bytes(project), min_free: min_free_bytes(project), integrate_min_free: integrate_min_free_bytes(project), ..Self::default() };
        if !req.has_ready {
            return probe;
        }
        probe.checked = true;
        probe.head = git(project, &["symbolic-ref", "--short", "HEAD"]).unwrap_or_default();
        probe.dirty = git(project, &["status", "--porcelain"]).map_or(true, |s| !s.is_empty());
        probe
    }

    /// Why Autopilot must not integrate right now, over the snapshot.
    /// Whether the checkout is known to be clean on the base branch. A probe taken before any
    /// card was ready (or none yet) proves nothing, so it counts as clean: a card that just turned
    /// ready must still hold back a restart until the next tick has looked.
    fn clean_or_unknown(probe: Option<&Self>) -> bool {
        probe.is_none_or(|p| !p.checked || p.blocker().is_none())
    }

    fn blocker(&self) -> Option<&'static str> {
        checkout_blocker(&self.head, self.base.as_deref(), self.dirty)
    }
}

pub struct Snapshot {
    pub probes: std::collections::HashMap<PathBuf, ProjectProbe>,
    pub data_free: Option<u64>,
}

impl Snapshot {
    /// Blocking: runs on the background executor.
    pub fn gather(wanted: Vec<ProbeRequest>) -> Self {
        let probes = wanted.iter().map(|r| (r.project.clone(), ProjectProbe::gather(r))).collect();
        Self { probes, data_free: free_bytes(&moe_db::data_dir()) }
    }
}

// ---- the tick's reads ------------------------------------------------------------------

/// Everything a tick reads from the database, in one pass (`load_tick`); the decisions of the tick
/// read only this. A stale entry only decides what to try: spawning, integrating and moving re-check
/// the card in the database before they write (leases and lanes are compare-and-set there).
#[derive(Default)]
pub struct TickReads {
    pub cards: Vec<Card>,
    /// Report revisions of the inbox and ready cards.
    pub revs: super::Revs,
    /// Open blockers of the inbox and ready cards (absent: none).
    pub blockers: HashMap<i64, Vec<(i64, String)>>,
    /// Inbox cards proposed from `FigCraft`: a person starts them (decision text starts with `design_link::PROPOSED`).
    pub proposed: HashSet<i64>,
    /// The last brief of each inbox card.
    pub briefs: HashMap<i64, String>,
}

/// The queries a tick makes: each one is a single read whatever the number of cards.
pub trait TickSource {
    fn cards(&self) -> moe_db::Result<Vec<Card>>;
    fn revs(&self, ids: &[i64]) -> moe_db::Result<HashMap<(i64, String), String>>;
    fn open_blockers(&self, ids: &[i64]) -> moe_db::Result<HashMap<i64, Vec<(i64, String)>>>;
    /// Events of one kind per card, optionally only those whose text starts with the prefix.
    fn events_of_kind(&self, ids: &[i64], kind: &str, prefix: Option<&str>) -> moe_db::Result<HashMap<i64, Vec<moe_db::CardEvent>>>;
}

pub struct DbSource<'a>(pub &'a moe_db::Db);

impl TickSource for DbSource<'_> {
    fn cards(&self) -> moe_db::Result<Vec<Card>> {
        self.0.cards(None)
    }
    fn revs(&self, ids: &[i64]) -> moe_db::Result<HashMap<(i64, String), String>> {
        self.0.consequence_revs(ids)
    }
    fn open_blockers(&self, ids: &[i64]) -> moe_db::Result<HashMap<i64, Vec<(i64, String)>>> {
        self.0.open_blockers_for(ids)
    }
    fn events_of_kind(&self, ids: &[i64], kind: &str, prefix: Option<&str>) -> moe_db::Result<HashMap<i64, Vec<moe_db::CardEvent>>> {
        self.0.events_of_kind(ids, kind, prefix)
    }
}

/// Four queries and the cards, for any number of cards (the counting test holds this to it).
pub fn load_tick(src: &impl TickSource) -> moe_db::Result<TickReads> {
    let cards = src.cards()?;
    let inbox: Vec<i64> = cards.iter().filter(|c| c.lane == "inbox").map(|c| c.id).collect();
    let open: Vec<i64> = cards.iter().filter(|c| matches!(c.lane.as_str(), "inbox" | "ready")).map(|c| c.id).collect();
    let revs = super::Revs::from(src.revs(&open)?);
    let blockers = src.open_blockers(&open)?;
    let proposed = src.events_of_kind(&inbox, "decision", Some(crate::design_link::PROPOSED))?.into_keys().collect();
    let briefs = src.events_of_kind(&inbox, "brief", None)?.into_iter().filter_map(|(id, ev)| Some((id, ev.into_iter().next_back()?.text))).collect();
    Ok(TickReads { cards, revs, blockers, proposed, briefs })
}

/// Workers running in the project (the predicate of `Db::wip`), from its cards.
pub fn wip_of(cards: &[Card]) -> i64 {
    cards.iter().filter(|c| c.in_wip()).count() as i64
}

// ---- state -----------------------------------------------------------------------------


/// A session key is its creation time in nanoseconds since the epoch, in hex (`store::new_key`).
pub fn age_from_key(key: &str) -> Option<Duration> {
    let nanos = u128::from_str_radix(key, 16).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(Duration::from_nanos(u64::try_from(now.checked_sub(nanos)?).ok()?))
}

/// A ready card Autopilot can integrate: it has a branch and nothing blocks it.
pub fn ready_waiting(cards: &[Card], blocked: impl Fn(i64) -> bool) -> bool {
    cards.iter().any(|c| c.lane == "ready" && c.branch.is_some() && !blocked(c.id))
}

/// Removes the first `n` landed entries (those the restarted build contains).
pub fn drain_built<T>(landed: &mut Vec<T>, n: usize) {
    landed.drain(..n.min(landed.len()));
}

/// A build made for `n` landed cards is current only if no card landed since it started.
pub fn build_covers(landed_now: usize, n: usize) -> bool {
    landed_now == n
}

/// Failed-spawn cards stay blocked only while they sit in the inbox: once someone moves one
/// out (orchestrator, user), the entry goes and a later return to the inbox is a fresh chance.
pub fn forget_moved(failed: &mut HashSet<i64>, inbox: impl Iterator<Item = i64>) {
    let inbox: HashSet<i64> = inbox.collect();
    failed.retain(|id| inbox.contains(id));
}

/// What to brief the worker with: the last spawn's brief, else the card's own spec.
pub fn brief_of(cards: &[Card], id: i64, briefs: &HashMap<i64, String>) -> Option<String> {
    briefs.get(&id).cloned().or_else(|| cards.iter().find(|c| c.id == id).map(|c| c.spec.trim().to_string()).filter(|s| !s.is_empty()))
}

/// Why Autopilot must not integrate right now (the integrate would be refused and demote the card).
pub fn checkout_blocker(current: &str, base: Option<&str>, dirty: bool) -> Option<&'static str> {
    if base.is_some_and(|b| b != current) {
        Some("checkout is not on the base branch")
    } else if dirty {
        Some("checkout has uncommitted changes")
    } else {
        None
    }
}

/// The brief of the card's last spawn (kept by `spawn_worker`).
pub fn last_brief(card: i64) -> Option<String> {
    store::read("events", |db| db.events(card)).unwrap_or_default().into_iter().rev().find(|e| e.kind == "brief").map(|e| e.text)
}

