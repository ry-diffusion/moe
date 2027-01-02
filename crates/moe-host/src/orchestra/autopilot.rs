//! Autopilot (ADR 0006 rails, card #149): Moe itself does what the orchestrator did by hand on
//! each [moe] note: integrate ready cards, start the next inbox card when a slot frees, and
//! (for the project that builds Moe) rebuild and restart the app at a quiet moment. Deterministic
//! Rust, no LLM turn. The decisions are pure functions below, tested; `Moe::autopilot_tick`
//! reads the app and acts.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use moe_db::Card;

use crate::host::Host;
use crate::store;
use super::{base_branch, git, project_key, wip_limit};
use super::consequences::ConsequencesExt as _;
use crate::orchestra::state::ProjectProbe;

/// What a worker's own build writes on top of the cloned target (measured, ADR 0036).
pub const WORKER_COST_BYTES: u64 = WORKER_COST_GB << 30;
pub const WORKER_COST_GB: u64 = 4;
/// Margin kept on top of the worker cost.
pub const FREE_MARGIN_BYTES: u64 = 2 << 30;
/// The window must have had no keystroke for this long before a restart.
pub const IDLE_BEFORE_RESTART: Duration = Duration::from_secs(120);
/// The same for a restart an agent asked for: the person is waiting for it, and somebody at work never leaves the window alone for minutes.
pub const IDLE_BEFORE_ASKED: Duration = Duration::from_secs(10);
/// A worker or reviewer younger than this blocks a restart.
pub const AGENT_GRACE: Duration = Duration::from_secs(120);
/// The restart is announced this long ahead.
pub const ANNOUNCE: Duration = Duration::from_secs(30);
/// What "Postpone" waits.
pub const POSTPONE: Duration = Duration::from_mins(15);
/// How long a held card sits before the orchestrator is told again.
pub const READ_REMIND: Duration = Duration::from_mins(30);
/// The note a held card carries in its log.
pub const READ_HOLD_NOTE: &str = "esperando o orquestrador ler";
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
    /// The card's place in the project's start queue (`Card::queue_pos`, card #737).
    pub pos: Option<i64>,
}

/// The next card to start: unblocked, not held back, urgent first, then the oldest.
pub fn next_card(c: &[Candidate]) -> Option<i64> {
    c.iter().filter(|c| !c.blocked && !c.held).min_by_key(|c| (!c.urgent, c.created_at, c.id)).map(|c| c.id)
}

/// The next card when the project's start queue is on (card #737, ADR 0107): the first of the saved order, nothing else. Urgent is not special
/// here; the order is. A card that is blocked or held is skipped, so one stuck card does not stall the line.
pub fn next_queued(c: &[Candidate]) -> Option<i64> {
    c.iter().filter(|c| !c.blocked && !c.held).min_by_key(|c| (c.pos.unwrap_or(i64::MAX), c.created_at, c.id)).map(|c| c.id)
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

impl NotYet {
    /// What the restart waits for, for the agent that asked for it.
    pub fn reason(self) -> &'static str {
        match self {
            NotYet::Active => "the user is using the window",
            NotYet::TypedText => "the user has written something and not sent it",
            NotYet::Popup => "the user has something open over the window",
            NotYet::FreshAgent => "a worker or reviewer has just started",
            NotYet::Integrating => "an integrate is running",
            NotYet::Validating => "a card is being validated",
        }
    }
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
///
/// Without `min_free_gb` the cost is what live workers really wrote on top of their APFS clone (ADR 0072), not the
/// flat 4 GB guess; `min_free_gb`, when set, is used as is.
pub fn min_free_bytes(project: &Path) -> u64 {
    super::worktree_scripts(project).and_then(|s| s.min_free_gb).map_or_else(|| worker_cost_bytes(project) + FREE_MARGIN_BYTES, |g| g << 30)
}

/// The cost of one more worker: the largest unshared size among the project's worker targets, between 1 GB and the cold
/// 4 GB; the cold figure when none exists. The walk is cached for ten minutes (the probe runs every tick).
pub fn worker_cost_bytes(project: &Path) -> u64 {
    type Memo = std::sync::Mutex<std::collections::HashMap<PathBuf, (std::time::Instant, u64)>>;
    static MEMO: std::sync::OnceLock<Memo> = std::sync::OnceLock::new();
    let memo = MEMO.get_or_init(Default::default);
    if let Some((at, v)) = memo.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(project)
        && at.elapsed() < std::time::Duration::from_mins(10)
    {
        return *v;
    }
    let v = measured_worker_cost(project, &super::worktree::worktree_dir(project, 0).parent().map_or_else(PathBuf::new, Path::to_path_buf)).unwrap_or(WORKER_COST_BYTES);
    memo.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(project.to_path_buf(), (std::time::Instant::now(), v));
    v
}

/// Largest `unshared_bytes` of `<worktrees>/card-*/target` against the folder they were cloned from, clamped to 1 GB..4 GB.
pub fn measured_worker_cost(project: &Path, worktrees: &Path) -> Option<u64> {
    let origin = super::worktree::warm_target(project);
    let worst = std::fs::read_dir(worktrees)
        .ok()?
        .flatten()
        .map(|e| e.path().join("target"))
        .filter(|t| t.is_dir())
        .map(|t| super::unit_prune::unshared_bytes(&t, Some(&origin).filter(|o| o.is_dir()).map(PathBuf::as_path)))
        .max()?;
    Some(worst.clamp(1 << 30, WORKER_COST_BYTES))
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

/// Free bytes under `dir` (the space available to the user, as `df` shows it); None when it cannot be read, which never blocks work.
/// A `statvfs` call since card #822, not a `df` process: the autopilot tick asked it twice per project per tick. Inside
/// [`FreeMemo::scope`] a path is asked once.
pub fn free_bytes(dir: &Path) -> Option<u64> {
    if let Some(v) = FREE_MEMO.with(|m| m.borrow().as_ref().and_then(|m| m.get(dir).copied())) {
        return v;
    }
    FREE_PROBES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let v = statvfs_free(dir);
    FREE_MEMO.with(|m| {
        if let Some(m) = m.borrow_mut().as_mut() {
            m.insert(dir.to_path_buf(), v);
        }
    });
    v
}

#[cfg(unix)]
#[allow(unsafe_code)]
fn statvfs_free(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt as _;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut st = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: statvfs fills `st` when it returns 0; the path is a valid C string.
    if unsafe { libc::statvfs(c.as_ptr(), st.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: initialised by the successful call above.
    let st = unsafe { st.assume_init() };
    // The field types differ by platform (u32 on macOS, u64 on Linux).
    #[allow(clippy::useless_conversion, clippy::unnecessary_cast, clippy::cast_lossless)]
    Some((st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
}

#[cfg(not(unix))]
fn statvfs_free(dir: &Path) -> Option<u64> {
    let out = std::process::Command::new("df").arg("-Pk").arg(dir).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().nth(1)?.split_whitespace().nth(3)?.parse::<u64>().ok().map(|k| k * 1024)
}

/// Free-space probes this process made (a test counts them per tick).
pub static FREE_PROBES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

thread_local! {
    static FREE_MEMO: std::cell::RefCell<Option<std::collections::HashMap<PathBuf, Option<u64>>>> = const { std::cell::RefCell::new(None) };
}

/// One snapshot's memory of free space: within [`FreeMemo::scope`] each path is probed once on this thread.
pub struct FreeMemo;

impl FreeMemo {
    pub fn scope<T>(f: impl FnOnce() -> T) -> T {
        FREE_MEMO.with(|m| *m.borrow_mut() = Some(std::collections::HashMap::new()));
        let out = f();
        FREE_MEMO.with(|m| *m.borrow_mut() = None);
        out
    }
}

/// The project whose repo builds this app.
pub fn is_moe_project(project: &Path) -> bool {
    project.join("crates/moe-host").is_dir() && project.join("bundle.sh").is_file()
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
        probe.batch = super::batch::batch_limit(project);
        probe.head = super::hold::checked_out(project).unwrap_or_default();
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

/// What an integrate of `project` needs to know of its checkout and disk, read now. Blocking (git).
pub fn probe_for_integrate(project: &Path) -> ProjectProbe {
    ProjectProbe::gather(&ProbeRequest { project: project.to_path_buf(), base: base_branch(project), has_ready: true })
}

pub struct Snapshot {
    pub probes: std::collections::HashMap<PathBuf, ProjectProbe>,
    pub data_free: Option<u64>,
}

impl Snapshot {
    /// Blocking: runs on the background executor.
    pub fn gather(wanted: Vec<ProbeRequest>) -> Self {
        // Each project asked the free space of its checkout and of Moe's data volume: the data volume once per project (card #822).
        FreeMemo::scope(|| {
            let probes = wanted.iter().map(|r| (r.project.clone(), ProjectProbe::gather(r))).collect();
            Self { probes, data_free: free_bytes(&moe_db::data_dir()) }
        })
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
    /// Inbox cards whose worker the orchestrator ended (`stop_session` end) and that nothing moved or spawned since: Autopilot
    /// leaves them alone (card #615, ADR 0082).
    pub stopped: HashSet<i64>,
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
    /// Of `ids`, the cards whose newest move/lease/stopped event is a stop by the orchestrator.
    fn stopped(&self, ids: &[i64]) -> moe_db::Result<HashSet<i64>>;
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
    fn stopped(&self, ids: &[i64]) -> moe_db::Result<HashSet<i64>> {
        self.0.stopped_cards(ids)
    }
}

/// Five queries and the cards, for any number of cards (the counting test holds this to it).
pub fn load_tick(src: &impl TickSource) -> moe_db::Result<TickReads> {
    let cards = src.cards()?;
    let inbox: Vec<i64> = cards.iter().filter(|c| c.lane == "inbox").map(|c| c.id).collect();
    let open: Vec<i64> = cards.iter().filter(|c| matches!(c.lane.as_str(), "inbox" | "ready")).map(|c| c.id).collect();
    let revs = super::Revs::from(src.revs(&open)?);
    let blockers = src.open_blockers(&open)?;
    let proposed = src.events_of_kind(&inbox, "decision", Some(crate::design_link::PROPOSED))?.into_keys().collect();
    let stopped = src.stopped(&inbox)?;
    let briefs = src.events_of_kind(&inbox, "brief", None)?.into_iter().filter_map(|(id, ev)| Some((id, ev.into_iter().next_back()?.text))).collect();
    Ok(TickReads { cards, revs, blockers, proposed, stopped, briefs })
}

/// Workers running in the project (the predicate of `Db::wip`), from its cards.
pub fn wip_of(cards: &[Card]) -> i64 {
    cards.iter().filter(|c| c.in_wip()).count() as i64
}

/// Why the start queue of `project` starts nothing although it has cards, in words for the orchestrator (card MOE-1328); `None` when it can
/// start one, or has none. `all`: the cards of every project, read only when the machine is what is left to ask.
pub fn queue_hold(project: &Path, cards: &[Card], disk_low: bool, all: impl FnOnce() -> Vec<Card>) -> Option<String> {
    if !cards.iter().any(|c| c.lane == "inbox") {
        return None;
    }
    if !super::queue::queue_enabled(project) {
        return Some("the start queue is off: a card starts only when somebody starts it".into());
    }
    if let Some(full) = slots_full(cards, wip_limit(project)) {
        return Some(full);
    }
    if base_branch(project).is_none() {
        return Some("no base branch is set".into());
    }
    if disk_low {
        return Some("the disk is low".into());
    }
    super::MachineLoad::of(&all(), project).full_text().map(|t| format!("the machine is full ({t} workers, over every project)"))
}

/// Who holds the worker slots of a project when none is free, and which of them only wait for the user: a card in `needs_you` keeps its worker.
fn slots_full(cards: &[Card], limit: i64) -> Option<String> {
    let holds: Vec<&Card> = cards.iter().filter(|c| c.in_wip()).collect();
    if !moe_core::machines::is_full(holds.len() as i64, Some(limit)) {
        return None;
    }
    let codes = |lane: &str| holds.iter().filter(|c| c.lane == lane).map(|c| store::code_of(c.id)).collect::<Vec<_>>().join(", ");
    let (works, waits) = (codes("building"), codes("needs_you"));
    let works = if works.is_empty() { works } else { format!("; at work: {works}") };
    let waits = if waits.is_empty() { waits } else { format!("; only waiting for the user: {waits}") };
    Some(format!("{} of {limit} worker slots are taken{works}{waits}", holds.len()))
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

/// The most a spec-built brief grows to (characters); the last decision always stays whole (card #635).
pub const BRIEF_CAP: usize = 12_000;

/// Title of the decisions section of a brief built from the spec.
pub const DECISIONS_TITLE: &str = "Decisões do orquestrador (valem sobre a spec)";

/// Whether a decision record is bookkeeping that stays out of a brief: the automatic consequences go-ahead
/// (`consequences acknowledged <rev>`) and the `leu o diff <card>: ...` records (card #618). Exact prefixes, nothing else.
pub fn is_bookkeeping_decision(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with(super::consequences::ACK_PREFIX) || t.get(..moe_core::consequences::READ_MARK.len()).is_some_and(|h| h.eq_ignore_ascii_case(moe_core::consequences::READ_MARK))
}

/// The spec followed by the card's decisions (kind `decision`, oldest first, each with its UTC date), bookkeeping left out.
/// The one place the cap is applied: past `cap` the end is cut, but the last decision is kept whole.
pub fn brief_with_decisions(spec: &str, decisions: &[moe_db::CardEvent], cap: usize) -> String {
    let spec = spec.trim();
    let lines: Vec<String> = decisions
        .iter()
        .filter(|e| e.kind == "decision" && !is_bookkeeping_decision(&e.text))
        .map(|e| format!("- {}: {}", jiff::Timestamp::from_second(e.at).map_or_else(|_| "?".into(), |t| t.strftime("%Y-%m-%d").to_string()), e.text.trim()))
        .collect();
    let Some((last, before)) = lines.split_last() else { return spec.to_string() };
    let head = std::iter::once(format!("{spec}\n\n{DECISIONS_TITLE}:")).chain(before.iter().cloned()).collect::<Vec<_>>().join("\n");
    let tail = format!("\n{last}");
    if head.chars().count() + tail.chars().count() <= cap {
        return head + &tail;
    }
    let kept: String = head.chars().take(cap.saturating_sub(tail.chars().count() + 1)).collect();
    format!("{kept}…{tail}")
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

// ---- the host's decisions ----------------------------------------------------------------

/// What the spawn pass of a project found before it starts any worker.
#[derive(Debug, PartialEq, Eq)]
pub enum SpawnGate {
    /// Nothing to start (slots full, nothing in the inbox, no base branch, or the disk is low and already announced).
    Stop,
    /// The disk just got low: say so once (the pass stops).
    DiskLow { free: u64, min: u64 },
    /// Start up to `limit` workers; `disk_back`: the disk had been low and is not any more.
    Go { limit: i64, disk_back: bool },
}

/// One pass of the spawn loop: what the orchestrator is told and the card to start.
#[derive(Debug, PartialEq, Eq)]
pub struct SpawnPass {
    /// Notices for the orchestrator, in the order they are sent.
    pub notices: Vec<String>,
    /// The card to start and the brief to give its worker; `None` ends the pass.
    pub pick: Option<(i64, String)>,
}

/// What the restart check asks the shell to do.
#[derive(Debug, PartialEq, Eq)]
pub enum RestartStep {
    Nothing,
    /// Run `bundle.sh` in the project for `n` landed cards.
    Bundle { project: PathBuf, n: usize },
    /// Announce the restart in [`ANNOUNCE`] with a "Postpone" button; the build holds `n` cards.
    Announce { n: usize },
}

/// How a `bundle.sh` run ended.
#[derive(Debug, PartialEq, Eq)]
pub enum BundleNext {
    /// A card landed during the build: it is not in it, build again.
    Rebuild,
    /// The build holds every landed card: show them.
    Built(Vec<(i64, String, bool)>),
    Failed(String),
}

/// The restart announced earlier, when its time came.
#[derive(Debug, PartialEq, Eq)]
pub enum RestartNow {
    /// Postponed meanwhile, or announced twice: nothing.
    Skip,
    /// The app is busy again: cancel the announcement.
    Cancelled(NotYet),
    /// Restart now; the landed cards the build held are drained.
    Go,
}

impl Host {
    /// The project's cards from the cache, in the board's order.
    pub fn project_cards(&self, project: &Path) -> Vec<Card> {
        let key = project_key(project);
        self.cards_sorted.iter().filter(|c| c.project == key).cloned().collect()
    }

    pub fn autopilot_on(&self, project: &Path) -> bool {
        // A headless Host (the daemon) never takes the app's "an orchestrator is open" default: only an explicit `1` turns it on.
        autopilot_enabled(project, !self.headless && self.coordinator(project).is_some())
    }

    /// A card landed on the base branch of an Autopilot project; counted for the batch toast and, for the Moe project, for the rebuild.
    pub fn autopilot_landed(&mut self, id: i64, project: &Path) {
        if !self.autopilot_on(project) {
            return;
        }
        let title = store::read("card", |db| db.card(id)).map_or_default(|c| c.title);
        self.autopilot.landed.push((id, title, is_moe_project(project)));
        // A new landing makes a finished build stale (unless its restart is already announced).
        if self.autopilot.restart_at.is_none() {
            self.autopilot.built = None;
        }
        tracing::info!(card = id, "autopilot: card landed");
    }

    /// Why a project was skipped, logged once per reason.
    pub fn autopilot_skip(&mut self, project: &Path, why: &str) {
        if self.autopilot.last_skip.insert(project_key(project), why.into()).as_deref() != Some(why) {
            tracing::info!(project = %project.display(), why, "autopilot: skipped");
        }
    }

    /// The projects Autopilot works on, from the tick's cards (no DB read).
    pub fn probe_requests(&self, reads: &TickReads) -> Vec<ProbeRequest> {
        let mut projects: Vec<&str> = reads.cards.iter().map(|c| c.project.as_str()).collect();
        projects.sort_unstable();
        projects.dedup();
        projects
            .into_iter()
            .map(PathBuf::from)
            .filter(|p| p.is_dir() && self.autopilot_on(p) && !super::is_worker_worktree(p))
            .map(|project| {
                let key = project_key(&project);
                let has_ready = reads.cards.iter().any(|c| c.project == key && c.lane == "ready");
                ProbeRequest { base: base_branch(&project), project, has_ready }
            })
            .collect()
    }

    /// Keeps what the tick read and returns the projects it probed, with Moe's data volume free space.
    pub fn autopilot_probed(&mut self, snapshot: Snapshot) -> (Vec<PathBuf>, Option<u64>) {
        let Snapshot { probes, data_free } = snapshot;
        self.autopilot.probes = probes;
        self.autopilot.probed_at = Some(std::time::Instant::now());
        self.autopilot.data_free = Some((data_free, std::time::Instant::now()));
        (self.autopilot.probes.keys().cloned().collect(), data_free)
    }

    /// Why no card of the probed project may be integrated now, whichever it is: the checkout or the disk. Autopilot and the screen's button
    /// (card #1125) both stop here, before an integrate that would only send the ready card back to building.
    pub fn integrate_hold(&mut self, probe: &ProjectProbe) -> Option<super::Refusal> {
        let low_disk = integrate_waits(probe.free, probe.integrate_min_free, self.autopilot.nospace_free);
        if !low_disk {
            self.autopilot.nospace_free = None;
        }
        let checkout = probe.blocker().map(|why| super::Refusal::new(moe_proto::Reason::CheckoutNotReady, why));
        // The gates would run out of space halfway: wait for room instead.
        checkout.or_else(|| low_disk.then(|| super::Refusal::new(moe_proto::Reason::DiskLow, "low disk: integrate waits")))
    }

    /// Step a: integrate one ready card at a time, only into a clean checkout on the base branch (a refused integrate would
    /// otherwise send the ready card back to building). The gates run in the project checkout: its volume counts, not
    /// Moe's data volume. Returns the card to integrate; the reason a project waits is logged.
    pub fn autopilot_integrate_step(&mut self, project: &Path, probe: &ProjectProbe, cards: &[Card], reads: &TickReads) -> Option<i64> {
        let ready = cards.iter().any(|c| c.lane == "ready");
        if let Some(why) = self.integrate_hold(probe).filter(|_| ready) {
            self.autopilot_skip(project, &why);
        } else if self.integrating.is_none() {
            let open: Vec<&Card> = cards.iter().filter(|c| c.lane == "ready" && c.person.is_none() && c.branch.is_some() && super::consequences::ready_diff_revision_in(c, &self.consequences, &reads.revs).is_some() && reads.blockers.get(&c.id).is_none_or(Vec::is_empty)).collect();
            // A card that left ready is forgotten only once its reminder would be due anyway: one that flickers out of ready for a tick
            // (a gate pass, a stale read) must not be told as new again on every return (card #694).
            self.autopilot.read_held.retain(|id, held| held.at.elapsed() < READ_REMIND || cards.iter().any(|c| c.id == *id && c.lane == "ready"));
            // A sensitive card waits for the orchestrator's decision that it read the diff (card #618); a common one goes on as before.
            for c in open {
                let why = self.read_hold(c);
                if !why.is_empty() {
                    self.read_hold_notice(project, c, &why);
                    continue;
                }
                match self.missing_besides_impact(c).first() {
                    None => return Some(c.id),
                    Some(lacks) => tracing::debug!(card = c.id, lacks = lacks.what, "autopilot: a ready card is not integrated"),
                }
            }
        }
        None
    }

    /// A ready card is held for the orchestrator to read: the log says so once, the orchestrator is told through its coordinator queue
    /// (ADR 0066, so an idle one wakes), and told again every [`READ_REMIND`] while the card sits.
    pub fn read_hold_notice(&mut self, project: &Path, card: &Card, why: &[String]) {
        let id = card.id;
        let why = why.join("; ");
        // What this notice is about: a different reason or a new diff revision tells again at once.
        let sig = format!("{}|{why}", self.consequences.resolved.get(&id).map_or_default(super::state::DiffRevision::key));
        let first = !self.autopilot.read_held.contains_key(&id);
        let changed = self.autopilot.read_held.get(&id).is_some_and(|h| h.sig != sig);
        if !first && !changed && self.autopilot.read_held[&id].at.elapsed() < READ_REMIND {
            return;
        }
        self.autopilot.read_held.insert(id, super::state::Held { at: std::time::Instant::now(), sig });
        let first = first || changed;
        tracing::info!(card = id, %why, first, "autopilot: ready card held until the orchestrator reads its diff");
        if first {
            store::log_card("read hold", id, "note", &format!("{READ_HOLD_NOTE}: {why}"));
        }
        let again = if first { "" } else { " (reminder: it is still waiting)" };
        let record = moe_core::consequences::read_record(&store::code_of(id), "<your decision>");
        self.notify_coordinator(project, format!("Autopilot: card {id_code} \"{}\" is ready but held{again}: {why}. Read its diff, then call board_decide with card={id_code} and text \"{record}\"; Autopilot integrates it after that.", card.title, id_code = store::code_of(id)), first);
    }

    /// Tells the orchestrator, once, that the queue stopped because every slot is held by a card that only waits for the user (card MOE-1328).
    /// It is told again when other cards hold them.
    fn tell_stuck(&mut self, project: &Path, cards: &[Card], limit: i64) {
        let holds: Vec<i64> = cards.iter().filter(|c| c.in_wip()).map(|c| c.id).collect();
        let stuck = moe_core::machines::is_full(holds.len() as i64, Some(limit))
            && cards.iter().filter(|c| c.in_wip()).all(|c| c.lane == "needs_you")
            && cards.iter().any(|c| c.lane == "inbox")
            && super::queue::queue_enabled(project);
        let key = project_key(project);
        if !stuck {
            self.autopilot.stuck_told.remove(&key);
            return;
        }
        if self.autopilot.stuck_told.insert(key, holds.clone()).as_ref() == Some(&holds) {
            return;
        }
        let why = slots_full(cards, limit).unwrap_or_default();
        tracing::info!(project = %project.display(), %why, "autopilot: the queue stopped");
        self.notify_coordinator(project, format!("Autopilot: the queue stopped: {why}. Nothing starts until one of them moves: answer it, ask the user, or move it to paused to free its slot."), false);
    }

    /// Step c and d: whether workers start in the free slots of this project, and the disk check.
    pub fn autopilot_spawn_gate(&mut self, project: &Path, probe: &ProjectProbe, cards: &[Card], data_free: Option<u64>) -> SpawnGate {
        let limit = wip_limit(project);
        self.tell_stuck(project, cards, limit);
        if moe_core::machines::is_full(wip_of(cards), Some(limit)) || !cards.iter().any(|c| c.lane == "inbox") {
            return SpawnGate::Stop;
        }
        // With the queue off a worker starts only when somebody starts it (card MOE-1261, ADR 0107).
        if !super::queue::queue_enabled(project) {
            return SpawnGate::Stop;
        }
        if base_branch(project).is_none() {
            self.autopilot_skip(project, "no base branch set");
            return SpawnGate::Stop;
        }
        let min = probe.min_free;
        if let Some(free) = data_free.filter(|f| !disk_ok(*f, min)) {
            let first = !self.autopilot.disk_low;
            self.autopilot.disk_low = true;
            self.autopilot_skip(project, "low disk");
            if first {
                tracing::warn!(free, "autopilot: low disk; not starting workers");
                return SpawnGate::DiskLow { free, min };
            }
            return SpawnGate::Stop;
        }
        let disk_back = std::mem::take(&mut self.autopilot.disk_low);
        if disk_back {
            tracing::info!("autopilot: disk space is back; resuming");
        }
        SpawnGate::Go { limit, disk_back }
    }

    /// One pass of the spawn loop over `cards` (the first pass reads the tick's cards; later ones, the cache after a spawn).
    /// Held and briefless cards wait for the orchestrator, which is told once each.
    pub fn autopilot_spawn_pass(&mut self, cards: &[Card], reads: &TickReads) -> SpawnPass {
        self.spawn_pass(cards, reads, moe_acp::which("claude").is_some())
    }

    /// The cards whose consequences report can still arrive. A bundle's members never start on their own: only the bundle does (card #696, ADR 0095).
    fn pending_reports(&self, fresh: &[Card], reads: &TickReads, cli: bool) -> HashSet<i64> {
        fresh.iter().filter(|c| c.pack_id.is_none() && self.consequences.pending_with(cli, c, &reads.revs)).map(|c| c.id).collect()
    }

    /// The cards of the inbox a worker could take, each with what holds it.
    fn candidates(&self, fresh: &[Card], reads: &TickReads, pending_ids: &HashSet<i64>) -> Vec<Candidate> {
        // What is made of parts never starts itself: they do.
        let whole: HashSet<i64> = fresh.iter().filter_map(|c| c.part_of).collect();
        fresh
            .iter()
            .filter(|c| c.lane == "inbox" && c.session_key.is_none() && c.pack_id.is_none() && c.person.is_none() && !c.draft && !whole.contains(&c.id))
            .map(|c| Candidate {
                id: c.id,
                urgent: c.urgent,
                created_at: c.created_at,
                blocked: reads.blockers.get(&c.id).is_some_and(|b| !b.is_empty()),
                held: self.autopilot.spawn_failed.contains(&c.id) || pending_ids.contains(&c.id) || reads.proposed.contains(&c.id) || reads.stopped.contains(&c.id),
                pos: c.queue_pos,
            })
            .collect()
    }

    /// Of these cards of one project, the ones that start by themselves once there is room.
    fn startable(&self, cards: &[Card], reads: &TickReads, cli: bool) -> Vec<i64> {
        let pending = self.pending_reports(cards, reads, cli);
        let all = self.candidates(cards, reads, &pending);
        all.iter().filter(|c| !c.blocked && !c.held && brief_of(cards, c.id, &reads.briefs).is_some()).map(|c| c.id).collect()
    }

    pub fn spawn_pass(&mut self, fresh: &[Card], reads: &TickReads, cli: bool) -> SpawnPass {
        let mut notices = vec![];
        forget_moved(&mut self.autopilot.spawn_failed, fresh.iter().filter(|c| c.lane == "inbox").map(|c| c.id));
        let pending_ids = self.pending_reports(fresh, reads, cli);
        let mut cands = self.candidates(fresh, reads, &pending_ids);
        // A card without its report waits for the orchestrator; it is told once.
        let held: Vec<i64> = fresh.iter().filter(|c| c.lane == "inbox" && c.session_key.is_none() && pending_ids.contains(&c.id)).map(|c| c.id).filter(|id| cands.iter().any(|k| k.id == *id && !k.blocked) && !self.autopilot.spawn_failed.contains(id) && !reads.proposed.contains(id)).collect();
        for id in held {
            if self.autopilot.held_told.insert(id) {
                tracing::info!(card = id, "autopilot: held until its consequences report is ready");
                let why = "its report is not ready. Moe will not start it without a report; retry spawn_worker once it appears, or disable the consequences gate.";
                notices.push(format!("Autopilot: card {id_code} is held: {why}", id_code = store::code_of(id)));
            }
        }
        // A card without a brief waits for the orchestrator; it is told once.
        let queued = fresh.first().is_some_and(|c| super::queue::queue_enabled(Path::new(&c.project)));
        let pick = loop {
            let Some(id) = (if queued { next_queued(&cands) } else { next_card(&cands) }) else { break None };
            if let Some(brief) = brief_of(fresh, id, &reads.briefs) {
                break Some((id, brief));
            }
            if self.autopilot.briefless_told.insert(id) {
                tracing::info!(card = id, "autopilot: no brief stored; leaving the card for the orchestrator");
                notices.push(format!("Autopilot: card {id_code} has no brief yet; Autopilot will not start it. Spawn it yourself with spawn_worker (its brief is then kept for re-spawns).", id_code = store::code_of(id)));
            }
            cands.retain(|c| c.id != id);
        };
        SpawnPass { notices, pick }
    }

    /// Every project with a card, sorted, from the cards cache.
    fn cards_project_paths(&self) -> Vec<PathBuf> {
        let mut projects: Vec<&str> = self.cards_sorted.iter().map(|c| c.project.as_str()).collect();
        projects.sort_unstable();
        projects.dedup();
        projects.into_iter().map(PathBuf::from).collect()
    }

    /// The Moe project among the projects Autopilot works on, if any.
    pub fn moe_project(&self) -> Option<PathBuf> {
        self.cards_project_paths().into_iter().find(|p| is_moe_project(p) && self.autopilot_on(p))
    }

    /// A ready card Autopilot will integrate (its project is on, the card unblocked, the checkout clean on the base branch):
    /// the only kind worth waiting for before a build or a batch toast. From the board caches: it only decides whether to
    /// wait or to announce.
    pub fn integration_pending(&self, only: Option<&Path>) -> bool {
        self.cards_project_paths().into_iter().filter(|p| only.is_none_or(|o| o == p.as_path()) && p.is_dir() && self.autopilot_on(p)).any(|p| {
            let clean = ProjectProbe::clean_or_unknown(self.autopilot.probes.get(&p));
            clean && ready_waiting(&self.project_cards(&p), |id| self.card_meta.get(&id).is_none_or(|m| !m.blockers.is_empty()))
        })
    }

    /// The part of [`Quiet`] the host knows; the shell adds what only the window knows (typed text, open popups, the last keystroke).
    /// `fresh_board`: ask the database whether a card is validating (the restart itself); otherwise the cards cache answers
    /// (the announcement, which `restart_now` checks again).
    pub fn quiet_base(&self, fresh_board: bool) -> Quiet {
        let youngest = self
            .sessions
            .iter()
            .filter(|s| matches!(s.role.as_str(), "worker" | "reviewer") && !s.archived && s.client.is_some())
            .filter_map(|s| age_from_key(&s.key))
            .min();
        Quiet {
            idle: self.autopilot.last_input.map_or(IDLE_BEFORE_RESTART, |t| std::time::Instant::now().duration_since(t)),
            typed_text: false,
            popup_open: false,
            youngest_agent: youngest,
            integrating: self.integrating.is_some(),
            validating: if fresh_board { store::read("cards", |db| db.cards(None)).unwrap_or_default().iter().any(|c| c.lane == "validating") } else { self.cards_sorted.iter().any(|c| c.lane == "validating") },
        }
    }

    /// Other projects: one batch toast once nothing else is waiting to merge. Returns the cards to list.
    pub fn take_batch_toast(&mut self) -> Option<Vec<(i64, String, bool)>> {
        if self.integrating.is_none() && self.autopilot.landed.iter().any(|l| !l.2) && !self.integration_pending(None) {
            let (rest, mine): (Vec<_>, Vec<_>) = std::mem::take(&mut self.autopilot.landed).into_iter().partition(|l| l.2);
            self.autopilot.landed = rest;
            return Some(mine);
        }
        None
    }

    /// The bundle, the announcement and the guarded restart of Moe's own project. `quiet` is read only when it matters.
    pub fn restart_step(&mut self, quiet: impl FnOnce() -> Quiet) -> RestartStep {
        if !self.autopilot.landed.iter().any(|l| l.2) {
            return RestartStep::Nothing;
        }
        let Some(project) = self.moe_project() else { return RestartStep::Nothing };
        let quiet_board = self.integrating.is_none() && !self.integration_pending(Some(&project));
        if self.autopilot.built.is_none() && !self.autopilot.bundling && quiet_board {
            self.autopilot.bundling = true;
            let n = self.autopilot.landed.len();
            tracing::info!(n, "autopilot: running bundle.sh in the background");
            return RestartStep::Bundle { project, n };
        }
        let Some(n) = self.autopilot.built else { return RestartStep::Nothing };
        if self.autopilot.restart_at.is_some() || self.autopilot.postponed_until.is_some_and(|t| std::time::Instant::now() < t) {
            return RestartStep::Nothing;
        }
        match restart_guard(&quiet()) {
            Ok(()) => {
                tracing::info!(n, "autopilot: announcing the restart in 30 s");
                self.autopilot.restart_at = Some(std::time::Instant::now() + ANNOUNCE);
                RestartStep::Announce { n }
            }
            Err(why) => {
                tracing::debug!(?why, "autopilot: restart waits for a quiet moment");
                RestartStep::Nothing
            }
        }
    }

    /// `bundle.sh` ended for `n` landed cards.
    pub fn bundle_finished(&mut self, n: usize, r: Result<(), String>) -> BundleNext {
        self.autopilot.bundling = false;
        match r {
            Ok(()) => {
                tracing::info!(n, "autopilot: bundle.sh succeeded");
                if !build_covers(self.autopilot.landed.len(), n) {
                    tracing::info!(n, landed = self.autopilot.landed.len(), "autopilot: more cards landed during the build; rebuilding");
                    return BundleNext::Rebuild;
                }
                self.autopilot.built = Some(n);
                BundleNext::Built(self.autopilot.landed.clone())
            }
            Err(e) => {
                tracing::warn!(error = %e, "autopilot: bundle.sh failed; not restarting");
                self.autopilot.landed.clear();
                BundleNext::Failed(e)
            }
        }
    }

    pub fn autopilot_postpone(&mut self) {
        tracing::info!("autopilot: restart postponed 15 minutes");
        self.autopilot.restart_at = None;
        self.autopilot.postponed_until = Some(std::time::Instant::now() + POSTPONE);
    }

    /// The announced restart's time came: postponed meanwhile (`restart_at` cleared), or something started: skip this round.
    pub fn restart_now(&mut self, quiet: impl FnOnce() -> Quiet) -> RestartNow {
        if self.autopilot.restart_at.take().is_none() {
            return RestartNow::Skip;
        }
        if let Err(why) = restart_guard(&quiet()) {
            tracing::info!(?why, "autopilot: restart cancelled, the app is busy again");
            return RestartNow::Cancelled(why);
        }
        tracing::info!("autopilot: restarting to apply the new build");
        // Only what the build contained is applied; later landings stay for the next build.
        let n = self.autopilot.built.take().unwrap_or_default();
        drain_built(&mut self.autopilot.landed, n);
        RestartNow::Go
    }
}

/// Whether the program at `exe` is the one of a Moe bundle, and not a window that a developer opened (ADR 0177).
pub fn in_app_bundle(exe: &Path) -> bool {
    exe.parent().and_then(Path::parent).is_some_and(|contents| contents.join("Resources/moe-owner").is_file())
}

/// The real build of Moe's rebuild (ADR 0150): the project's `bundle` task, through the `run_task` queues, so it shows in the status, can
/// be cancelled and compiles where the user set the project to run (`env:<project>`). With `run_task` off, or in a project without that
/// task, the script here. `Err` says why, with the log.
pub fn run_bundle(project: &Path) -> Result<(), String> {
    let has_task = moe_core::tasks::load::project_tasks(project).tasks.iter().any(|t| t.name == "bundle");
    if !has_task || !crate::run_task::enabled() {
        tracing::info!(has_task, "autopilot: bundling here, outside run_task");
        return run_bundle_sh(project);
    }
    // No session and no card: it is nobody's, so every tasks item lists it.
    let ask = crate::run_task::Ask { name: "bundle".into(), args: String::new(), cwd: project.to_path_buf(), session: None, card: None, perm_mode: "default".into(), on: None };
    let run = crate::run_task::start(&ask, &[]).map_err(|e| e.to_string())?;
    let record = crate::run_task::record_path(&run);
    loop {
        let Some(r) = crate::run_task::read_record(&record) else { return Err("the bundle task was removed".into()) };
        if r.state.ended() {
            if r.state == moe_core::tasks::record::State::Done {
                return Ok(());
            }
            return Err(super::short(&format!("bundle {}: {}\n{}", r.state.word(), r.log, r.errors.join("\n")), 400));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

fn run_bundle_sh(project: &Path) -> Result<(), String> {
    // Card #822: it compiles the app, a heavy task: it waits for a slot of the machine, at integrate priority.
    let _slot = super::heavy::acquire(super::heavy::HeavyTask::new(crate::task_queue::Priority::Integrate, None, "bundle"));
    std::process::Command::new("./bundle.sh").current_dir(project).envs(super::heavy::task_env()).output().map_err(|e| e.to_string()).and_then(|o| if o.status.success() { Ok(()) } else { Err(super::short(&String::from_utf8_lossy(&o.stderr), 400)) })
}

impl Host {
    fn restart_hooks(&self) -> crate::orchestra::state::RestartHooks {
        self.autopilot.hooks.clone().unwrap_or_else(|| crate::orchestra::state::RestartHooks { bundle: std::sync::Arc::new(run_bundle), announce: ANNOUNCE })
    }

    /// The window's half of being quiet, posted by the shell when a composer or a popup changes (card #533).
    pub fn set_window_quiet(&mut self, w: crate::orchestra::state::WindowQuiet) {
        self.autopilot.window = w;
    }

    fn quiet_now(&self, fresh_board: bool) -> Quiet {
        let w = self.autopilot.window;
        Quiet { typed_text: w.typed_text, popup_open: w.popup_open, ..self.quiet_base(fresh_board) }
    }

    /// Whether an agent's `restart_app` may go now, by the rule of Autopilot's own restart (ADR 0177) but for a shorter pause.
    pub fn may_restart(&self) -> Result<(), NotYet> {
        let mut quiet = self.quiet_now(true);
        if quiet.idle >= IDLE_BEFORE_ASKED {
            quiet.idle = IDLE_BEFORE_RESTART;
        }
        restart_guard(&quiet)
    }

    /// The end of a tick, whole on the actor (card #533): the batch toast, `bundle.sh` on the runtime and the guarded, announced restart.
    /// What needs the window arrives as a [`UiEffect`](crate::agent_event::UiEffect); nothing here waits and nothing here relaunches.
    pub fn restart_pass(&mut self) {
        use crate::agent_event::UiEffect;
        if let Some(mine) = self.take_batch_toast() {
            self.park_landed(mine);
        }
        let quiet = self.quiet_now(false);
        match self.restart_step(|| quiet) {
            RestartStep::Nothing => {}
            RestartStep::Bundle { project, n } => {
                let Some(me) = self.mailbox.clone() else {
                    self.autopilot.bundling = false;
                    return;
                };
                let bundle = self.restart_hooks().bundle;
                self.runtime
                    .spawn(async move {
                        let r = smol::unblock(move || bundle(&project)).await;
                        me.post_named("bundle_end", move |h| h.bundle_end(n, r));
                    })
                    .detach();
            }
            RestartStep::Announce { n } => {
                self.park_ui_effect(UiEffect::RestartAnnounce { n });
                if let Some(me) = self.mailbox.clone() {
                    self.runtime.after(self.restart_hooks().announce, move || me.post_named("restart_due", Host::restart_due)).detach();
                }
            }
        }
    }

    fn park_landed(&self, cards: Vec<(i64, String, bool)>) {
        if !cards.is_empty() {
            self.park_ui_effect(crate::agent_event::UiEffect::AutopilotLanded { cards });
        }
    }

    /// `bundle.sh` ended for `n` landed cards.
    pub fn bundle_end(&mut self, n: usize, r: Result<(), String>) {
        match self.bundle_finished(n, r) {
            // A card landed while it ran: it is not in this build; the next tick builds again.
            BundleNext::Rebuild => {}
            BundleNext::Built(landed) => self.park_landed(landed),
            BundleNext::Failed(error) => self.park_ui_effect(crate::agent_event::UiEffect::AutopilotBuildFailed { error }),
        }
    }

    /// The announce time is up: restart, cancel (the app is busy again) or nothing (postponed meanwhile).
    pub fn restart_due(&mut self) {
        use crate::agent_event::UiEffect;
        // Postponed or already handled: no need to read the board.
        if self.autopilot.restart_at.is_none() {
            return;
        }
        let quiet = self.quiet_now(true);
        match self.restart_now(|| quiet) {
            RestartNow::Skip => {}
            RestartNow::Cancelled(_) => self.park_ui_effect(UiEffect::RestartCancelled),
            RestartNow::Go => self.park_ui_effect(UiEffect::Restart),
        }
    }
}

impl Host {
    /// Runs soon, not now: callers are mid-change (a board change fires inside a spawn or a move). One tick is queued however many ask (card #533).
    pub fn autopilot_soon(&mut self) {
        if std::mem::replace(&mut self.autopilot.queued, true) {
            return;
        }
        let Some(me) = self.mailbox.clone() else {
            self.autopilot.queued = false;
            return;
        };
        self.runtime
            .spawn(async move {
                me.post_named("autopilot_soon", |h| {
                    h.autopilot.queued = false;
                    h.autopilot_tick();
                });
            })
            .detach();
    }

    /// Every minute and after each board change, whole on the actor (card #533). One batched read (cards, report revisions, blockers, design
    /// holds) and the slow probes (git, `df`) run off the actor; the decisions then run on it over those two snapshots, without touching the
    /// database again. A tick asked while one runs makes it run once more when it ends.
    pub fn autopilot_tick(&mut self) {
        if std::mem::replace(&mut self.autopilot.ticking, true) {
            self.autopilot.rerun = true;
            return;
        }
        super::tmp_sweep::sweep_if_due(self.integrating.is_some());
        super::gate_guard::reap_orphan_gates_once();
        super::gate_disk::sweep_for_waiting_gates(self.integrating.is_some());
        let Some(me) = self.mailbox.clone() else {
            self.autopilot.ticking = false;
            return;
        };
        self.runtime
            .spawn(async move {
                let reads = std::sync::Arc::new(store::read_async("autopilot tick", |db| load_tick(&DbSource(db))).await.unwrap_or_default());
                me.post_named("autopilot_read", move |h| h.autopilot_read(reads));
            })
            .detach();
    }

    /// The tick's reads landed: the reports that are due start, and the probes the projects need run off the actor.
    fn autopilot_read(&mut self, reads: std::sync::Arc<TickReads>) {
        self.consequences_ensure(&reads.cards, &reads.revs);
        let wanted = self.probe_requests(&reads);
        let Some(me) = self.mailbox.clone() else {
            self.autopilot.ticking = false;
            return;
        };
        self.runtime
            .spawn(async move {
                let snapshot = smol::unblock(move || Snapshot::gather(wanted)).await;
                me.post_named("autopilot_decide", move |h| h.autopilot_decide(snapshot, &reads));
            })
            .detach();
    }

    /// The probes landed: every project that has Autopilot on is decided, then the end of the tick (the build and the restart) runs.
    fn autopilot_decide(&mut self, snapshot: Snapshot, reads: &TickReads) {
        let (projects, data_free) = self.autopilot_probed(snapshot);
        self.council_limit_reset(moe_db::now());
        self.autopilot.spawned_in_tick.clear();
        self.autopilot.held_in_tick.clear();
        self.autopilot.startable.clear();
        let cli = moe_acp::which("claude").is_some();
        for project in projects {
            // The project may have switched autopilot off while the snapshot was gathered.
            if self.autopilot_on(&project) {
                if base_branch(&project).is_some() && super::queue::queue_enabled(&project) {
                    let key = project_key(&project);
                    let cards: Vec<Card> = reads.cards.iter().filter(|c| c.project == key).cloned().collect();
                    let ids = self.startable(&cards, reads, cli);
                    self.autopilot.startable.extend(ids);
                }
                self.autopilot_project(&project, reads, data_free);
            }
        }
        super::set_machine_waiting(self.autopilot.held_in_tick.clone());
        self.restart_pass();
        self.autopilot.ticking = false;
        if std::mem::take(&mut self.autopilot.rerun) {
            self.autopilot_tick();
        }
    }

    /// One project: integrate a ready card, free the disk or announce it low, and spawn the next worker from the stored brief.
    fn autopilot_project(&mut self, project: &Path, reads: &TickReads, data_free: Option<u64>) {
        use crate::agent_event::UiEffect;
        let Some(probe) = self.autopilot.probes.get(project).cloned() else { return };
        let key = project_key(project);
        let cards: Vec<Card> = reads.cards.iter().filter(|c| c.project == key).cloned().collect();
        // a. integrate one ready card (the Host decides which, and why a project waits)
        // Card #979: it may first wait a little for a card in review, to go together.
        if let Some(id) = self.autopilot_integrate_step(project, &probe, &cards, reads).filter(|id| !self.batch_waits(*id, &cards, probe.batch)) {
            // Started on the runtime; the spawn pass below sees the merge lock (it is one actor message after the other).
            // Card #971: the other ready cards join it when the project batches; it goes alone otherwise.
            let others: Vec<i64> = cards.iter().filter(|c| c.lane == "ready" && c.person.is_none()).map(|c| c.id).collect();
            match self.integrate_batch_start(id, &others, project, probe.batch, None) {
                Some(m) => tracing::info!(card = id, "autopilot: {m}"),
                None => match self.integrate_start(id, project) {
                    Ok(m) => tracing::info!(card = id, "autopilot: integrating: {m}"),
                    Err(e) => self.autopilot_skip(project, &format!("integrate {id_code}: {}", super::short(&e, 160), id_code = store::code_of(id))),
                },
            }
        }
        // c. spawn into free slots, d. disk
        let limit = match self.autopilot_spawn_gate(project, &probe, &cards, data_free) {
            SpawnGate::Stop => return,
            SpawnGate::DiskLow { free, min } => {
                // Free what can be freed first (finished cards' targets, idle integrate targets), then say how much (card #495).
                let (busy, me) = (self.integrating.is_some(), self.mailbox.clone());
                if let Some(me) = me {
                    self.runtime
                        .spawn(async move {
                            let freed = smol::unblock(move || super::target_sweep::sweep_now(busy)).await;
                            me.post_named("autopilot_disk_low", move |h| h.park_ui_effect(UiEffect::AutopilotDiskLow { free, min, freed }));
                        })
                        .detach();
                }
                return;
            }
            SpawnGate::Go { limit, disk_back } => {
                if disk_back {
                    self.park_ui_effect(UiEffect::AutopilotDiskBack);
                }
                limit
            }
        };
        // One pass: the gate answers and the lease lands after it, so the next worker is picked by the tick the landing runs (card #511).
        if moe_core::machines::is_full(wip_of(&cards), Some(limit)) {
            return;
        }
        // Card MOE-1175: the limit of the project's machine. The card stays in the inbox (its place in the start queue holds) until a slot opens there.
        let mut load = super::MachineLoad::of(&reads.cards, project);
        load.running += self.autopilot.spawned_in_tick.get(&load.machine).copied().unwrap_or(0);
        if load.full() {
            tracing::debug!(?load, project = %project.display(), "autopilot: the machine is full; the card waits");
            *self.autopilot.held_in_tick.entry(load.machine).or_default() += 1;
            return;
        }
        let pass = self.autopilot_spawn_pass(&cards, reads);
        for notice in pass.notices {
            self.notify_coordinator(project, notice, false);
        }
        let Some((id, brief)) = pass.pick else { return };
        let request = super::spawn::SpawnRequest { project: project.to_path_buf(), card: id, brief, agent: None, model: None, from: None, free: data_free, queue: None, contract: crate::contract::last_of(id) };
        *self.autopilot.spawned_in_tick.entry(load.machine).or_default() += 1;
        let reply = self.spawn_worker(request);
        let (project, me) = (project.to_path_buf(), self.mailbox.clone());
        self.runtime
            .spawn(async move {
                match reply.await {
                    // Ok also answers a card the consequences gate held (nothing was created): "spawned" only when the reply carries a session (card #486).
                    Ok(Ok(reply)) if reply_has_session(&reply) => tracing::info!(card = id, "autopilot: worker spawned from the stored brief"),
                    Ok(Ok(_)) => tracing::info!(card = id, "autopilot: no worker created, the card is held for an answer"),
                    Ok(Err(e)) => {
                        tracing::warn!(card = id, error = %e, "autopilot: spawn failed");
                        if let Some(me) = me {
                            me.post_named("autopilot_skip", move |h| h.autopilot_skip(&project, &format!("spawn {id_code}: {}", super::short(&e, 160), id_code = store::code_of(id))));
                        }
                    }
                    Err(_) => {}
                }
            })
            .detach();
        // The gate answered and the lease lands a moment later: the cards cache does not show this holder yet, so another pass would pick the same
        // card. The worker's landing is a board change, and that runs the next tick (card #511).
    }
}

/// Whether a `spawn_worker` reply describes a created session (a gate hold is plain text, not that JSON).
pub fn reply_has_session(reply: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(reply).is_ok_and(|v| v["session_id"].as_str().is_some_and(|k| !k.is_empty()))
}

#[cfg(test)]
mod queue_order_tests {
    use super::*;

    fn cand(id: i64, urgent: bool, created_at: i64, pos: Option<i64>) -> Candidate {
        Candidate { id, urgent, created_at, blocked: false, held: false, pos }
    }

    /// Card #737: with the queue on, the saved order is the only rule; an urgent card does not jump it (the old rule did).
    /// Card #822: a tick over three projects with no ready card reads the free space of each checkout and of Moe's data volume once
    /// (it was two `df` processes per project plus one), runs no git and never re-reads the settings.
    #[test]
    fn a_tick_probes_each_volume_path_once_and_reads_no_settings() {
        use std::sync::atomic::Ordering::Relaxed;
        let root = std::env::temp_dir().join(format!("moe-tick-probe-{}", std::process::id()));
        let projects: Vec<PathBuf> = (0..3).map(|i| root.join(format!("p{i}"))).collect();
        for p in &projects {
            std::fs::create_dir_all(p).unwrap();
        }
        let wanted = projects.iter().map(|p| ProbeRequest { project: p.clone(), base: Some("main".into()), has_ready: false }).collect();
        let (probes, settings) = (FREE_PROBES.load(Relaxed), crate::store::settings_loads());
        let snap = Snapshot::gather(wanted);
        assert_eq!(snap.probes.len(), 3);
        assert!(snap.probes.values().all(|p| !p.checked), "no git without a ready card");
        assert_eq!(FREE_PROBES.load(Relaxed) - probes, 4, "three checkouts and the data volume, once each");
        assert_eq!(crate::store::settings_loads(), settings, "a tick reads no settings from the database");
        assert!(free_bytes(&root).is_some_and(|f| f > 0), "statvfs reads the volume");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_lowest_place_wins_even_over_an_urgent_or_older_card() {
        let c = [cand(1, true, 1, Some(5)), cand(2, false, 50, Some(0)), cand(3, false, 10, Some(3))];
        assert_eq!(next_queued(&c), Some(2));
        assert_eq!(next_card(&c), Some(1), "the queue off keeps urgent first");
    }

    #[test]
    fn cards_that_never_queued_come_after_the_queued_ones_oldest_first() {
        let c = [cand(1, true, 1, None), cand(2, false, 30, None), cand(3, false, 90, Some(7)), cand(4, false, 20, None)];
        assert_eq!(next_queued(&c), Some(3));
        assert_eq!(next_queued(&[c[0].clone(), c[1].clone(), c[3].clone()]), Some(1), "no place anywhere: oldest, ties by id");
        assert_eq!(next_queued(&[cand(6, false, 5, None), cand(5, false, 5, None)]), Some(5));
        assert_eq!(next_queued(&[]), None);
    }

    #[test]
    fn a_blocked_or_held_card_is_skipped_so_one_stuck_card_does_not_stall_the_line() {
        let first = Candidate { blocked: true, ..cand(1, false, 1, Some(0)) };
        let second = Candidate { held: true, ..cand(2, false, 2, Some(1)) };
        assert_eq!(next_queued(&[first.clone(), second.clone(), cand(3, false, 3, Some(2))]), Some(3));
        assert_eq!(next_queued(&[first, second]), None);
    }
}

#[cfg(test)]
mod reply_tests {
    use super::reply_has_session;

    #[test]
    fn only_a_reply_with_a_session_counts_as_spawned() {
        assert!(reply_has_session(r#"{"session_id":"abc","card":1}"#));
        assert!(!reply_has_session(r#"{"session_id":"","card":1}"#));
        assert!(!reply_has_session("Held: the consequences need an answer"));
    }
}

#[cfg(test)]
mod host_tests {
    use super::*;
    use crate::host::tests::ONE_AT_A_TIME;
    use crate::orchestra::state::DiffRevision;

    fn temp_project(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moe-autopilot-host-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn card(id: i64, project: &Path, lane: &str) -> Card {
        Card { id, project: project_key(project), lane: lane.into(), title: format!("c{id}"), spec: "do it".into(), created_at: id, ..Default::default() }
    }

    /// Every inbox card has its report on file, so no test depends on whether the claude CLI is installed.
    fn reads_for(cards: &[Card]) -> TickReads {
        let revs: HashMap<(i64, String), String> = cards.iter().map(|c| ((c.id, "spec".to_string()), crate::orchestra::consequences::spec_key(c))).collect();
        TickReads { cards: cards.to_vec(), revs: revs.into(), ..TickReads::default() }
    }

    fn set(key: String, v: &str) {
        store::set_setting("test setting", &key, v);
        store::flush();
    }

    fn dec(at: i64, text: &str) -> moe_db::CardEvent {
        moe_db::CardEvent { card_id: 1, at, kind: "decision".into(), text: text.into(), ..Default::default() }
    }

    #[test]
    fn a_brief_carries_the_decisions_in_order_without_the_bookkeeping() {
        let log = [
            dec(1_765_670_400, "escopo mudou: chibis em código"),
            dec(1_765_670_500, "consequences acknowledged abc123"),
            dec(1_765_670_600, "leu o diff #618: ok"),
            dec(1_765_756_800, "usar wasmtime"),
        ];
        let b = brief_with_decisions("  a spec ", &log, BRIEF_CAP);
        assert_eq!(b, format!("a spec\n\n{DECISIONS_TITLE}:\n- 2025-12-14: escopo mudou: chibis em código\n- 2025-12-15: usar wasmtime"));
        assert_eq!(brief_with_decisions("a spec", &[dec(0, "consequences acknowledged x")], BRIEF_CAP), "a spec", "nothing left: the spec alone");
        assert!(is_bookkeeping_decision("Leu o diff #7: x") && !is_bookkeeping_decision("consequences are high") && !is_bookkeeping_decision("decided: leu o diff"));
    }

    #[test]
    fn the_cap_cuts_the_end_but_keeps_the_last_decision_whole() {
        let last = "a última decisão inteira";
        let log = [dec(0, &"x".repeat(200)), dec(0, last)];
        let b = brief_with_decisions(&"s".repeat(100), &log, 120);
        assert!(b.ends_with(&format!("\n- 1970-01-01: {last}")), "{b}");
        assert!(b.contains('…') && b.chars().count() <= 120);
        let big = brief_with_decisions("s", &[dec(0, &"y".repeat(500))], 50);
        assert!(big.ends_with(&"y".repeat(500)), "a last decision longer than the cap stays whole");
    }

    #[test]
    fn the_spawn_pass_takes_the_urgent_then_oldest_card_with_its_brief() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let p = PathBuf::from("/p");
        let mut urgent = card(3, &p, "inbox");
        urgent.urgent = true;
        let cards = [card(1, &p, "inbox"), card(2, &p, "inbox"), urgent];
        let mut reads = reads_for(&cards);
        reads.briefs.insert(1, "stored brief".into());
        assert_eq!(h.spawn_pass(&cards, &reads, true), SpawnPass { notices: vec![], pick: Some((3, "do it".into())) });
        let cards = [card(1, &p, "inbox"), card(2, &p, "inbox")];
        assert_eq!(h.spawn_pass(&cards, &reads_for(&cards), true).pick.map(|(id, _)| id), Some(1), "the oldest");
        assert_eq!(h.spawn_pass(&cards, &reads, true).pick, Some((1, "stored brief".into())), "the last brief wins over the spec");
    }

    #[test]
    fn a_briefless_or_report_less_card_is_left_to_the_orchestrator_and_told_once() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let p = PathBuf::from("/p");
        let mut empty = card(1, &p, "inbox");
        empty.spec = " ".into();
        let ok = card(2, &p, "inbox");
        let cards = [empty, ok.clone()];
        let reads = reads_for(&cards);
        let pass = h.spawn_pass(&cards, &reads, true);
        assert_eq!(pass.pick.map(|(id, _)| id), Some(2), "the next card goes");
        assert_eq!(pass.notices.len(), 1);
        assert!(pass.notices[0].starts_with("Autopilot: card #1 has no brief yet"));
        assert!(h.spawn_pass(&cards, &reads, true).notices.is_empty(), "told once");
        // No report yet (and the analysis can still run): held, told once, and the held card is not picked.
        let waiting = [card(7, &p, "inbox")];
        let none = TickReads { cards: waiting.to_vec(), ..TickReads::default() };
        let pass = h.spawn_pass(&waiting, &none, true);
        assert_eq!(pass.pick, None);
        assert_eq!(pass.notices, ["Autopilot: card #7 is held: its report is not ready. Moe will not start it without a report; retry spawn_worker once it appears, or disable the consequences gate."]);
        assert_eq!(h.spawn_pass(&waiting, &none, true).notices.len(), 0);
        // The report can never come (no claude CLI): not held.
        let mut h2 = Host::new();
        assert!(h2.spawn_pass(&waiting, &none, false).pick.is_some());
    }

    #[test]
    fn a_failed_spawn_stays_held_until_the_card_leaves_the_inbox() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let p = PathBuf::from("/p");
        let cards = [card(1, &p, "inbox"), card(2, &p, "inbox")];
        let reads = reads_for(&cards);
        h.autopilot.spawn_failed.insert(1);
        assert_eq!(h.spawn_pass(&cards, &reads, true).pick.map(|(id, _)| id), Some(2));
        let moved = [card(2, &p, "inbox")];
        h.spawn_pass(&moved, &reads_for(&moved), true);
        assert!(h.autopilot.spawn_failed.is_empty(), "card 1 left the inbox");
    }

    /// Card #615: a card whose worker the orchestrator ended is held back like a failed spawn, however many passes run.
    #[test]
    fn a_card_the_orchestrator_stopped_is_not_picked_pass_after_pass() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let p = PathBuf::from("/p");
        let cards = [card(1, &p, "inbox"), card(2, &p, "inbox")];
        let mut reads = reads_for(&cards);
        reads.stopped.insert(1);
        for _ in 0..3 {
            assert_eq!(h.spawn_pass(&cards, &reads, true).pick.map(|(id, _)| id), Some(2));
        }
        let only = [card(1, &p, "inbox")];
        let mut reads = reads_for(&only);
        reads.stopped.insert(1);
        assert_eq!(h.spawn_pass(&only, &reads, true).pick, None, "nothing else to start: nothing starts");
        reads.stopped.clear();
        assert_eq!(h.spawn_pass(&only, &reads, true).pick.map(|(id, _)| id), Some(1), "a later move or spawn clears the mark");
    }

    #[test]
    fn the_spawn_gate_respects_slots_base_branch_and_disk() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let p = temp_project("gate");
        let min = 5 << 30;
        let probe = ProjectProbe { min_free: min, ..ProjectProbe::default() };
        let inbox = [card(1, &p, "inbox")];
        assert_eq!(h.autopilot_spawn_gate(&p, &probe, &[card(1, &p, "ready")], None), SpawnGate::Stop, "nothing in the inbox");
        let full: Vec<Card> = (10..13).map(|i| Card { session_key: Some("k".into()), lease_until: Some(1), ..card(i, &p, "building") }).chain(inbox.clone()).collect();
        assert_eq!(h.autopilot_spawn_gate(&p, &probe, &full, None), SpawnGate::Stop, "every slot is taken");
        set(format!("base:{}", project_key(&p)), "develop");
        assert_eq!(h.autopilot_spawn_gate(&p, &probe, &inbox, None), SpawnGate::Stop, "the queue is off: nobody starts by itself");
        let hold = |cards: &[Card], disk_low| queue_hold(&p, cards, disk_low, Vec::new);
        assert!(hold(&inbox, false).unwrap().contains("queue is off"));
        set(format!("queue:{}", project_key(&p)), "1");
        // Card MOE-1328: every slot held by a card that waits for the user.
        let waits: Vec<Card> = full.iter().map(|c| Card { lane: if c.lane == "building" { "needs_you".into() } else { c.lane.clone() }, ..c.clone() }).collect();
        assert!(hold(&full, false).unwrap().starts_with("3 of 3 worker slots are taken; at work: "));
        assert!(hold(&waits, false).unwrap().contains("; only waiting for the user: "));
        assert_eq!((hold(&inbox, false), hold(&waits[..3], false)), (None, None), "it can start one, or has none to start");
        assert!(hold(&inbox, true).unwrap().contains("disk"));
        h.autopilot_spawn_gate(&p, &probe, &full, None);
        assert!(h.autopilot.stuck_told.is_empty(), "they are at work: that is not a stop");
        h.autopilot_spawn_gate(&p, &probe, &waits, None);
        assert_eq!(h.autopilot.stuck_told[&project_key(&p)], [10, 11, 12]);
        h.autopilot_spawn_gate(&p, &probe, &inbox, None);
        assert!(h.autopilot.stuck_told.is_empty(), "a slot opened: the next stop is told");
        set(format!("base:{}", project_key(&p)), "");
        assert_eq!(h.autopilot_spawn_gate(&p, &probe, &inbox, None), SpawnGate::Stop, "no base branch");
        assert_eq!(h.autopilot.last_skip[&project_key(&p)], "no base branch set");
        set(format!("base:{}", project_key(&p)), "develop");
        assert_eq!(h.autopilot_spawn_gate(&p, &probe, &inbox, Some(min - 1)), SpawnGate::DiskLow { free: min - 1, min }, "announced once");
        assert_eq!(h.autopilot_spawn_gate(&p, &probe, &inbox, Some(min - 1)), SpawnGate::Stop);
        assert_eq!(h.autopilot_spawn_gate(&p, &probe, &inbox, Some(min)), SpawnGate::Go { limit: WIP_LIMIT_FOR_TEST, disk_back: true });
        assert_eq!(h.autopilot_spawn_gate(&p, &probe, &inbox, None), SpawnGate::Go { limit: WIP_LIMIT_FOR_TEST, disk_back: false });
    }

    const WIP_LIMIT_FOR_TEST: i64 = super::super::WIP_LIMIT;

    #[test]
    fn autopilot_integrates_one_unblocked_ready_card_into_a_clean_checkout() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let p = PathBuf::from("/p");
        let mut ready = card(5, &p, "ready");
        ready.branch = Some("moe/card-5".into());
        let rev = DiffRevision { base: "b".into(), head: "h".into() };
        h.consequences.resolved.insert(5, rev.clone());
        let revs: HashMap<(i64, String), String> = [((5, "diff".to_string()), rev.key())].into();
        let reads = TickReads { cards: vec![ready.clone()], revs: revs.into(), ..TickReads::default() };
        store_diff_report(5, &rev, moe_core::consequences::Report { sensitive: Some(false), ..Default::default() });
        let clean = ProjectProbe { checked: true, head: "develop".into(), base: Some("develop".into()), free: Some(50 << 30), min_free: 1 << 30, integrate_min_free: 1 << 30, ..ProjectProbe::default() };
        assert_eq!(h.autopilot_integrate_step(&p, &clean, &[ready.clone()], &reads), Some(5));
        h.integrating = Some(9);
        assert_eq!(h.autopilot_integrate_step(&p, &clean, &[ready.clone()], &reads), None, "serial merges");
        h.integrating = None;
        let dirty = ProjectProbe { dirty: true, ..clean.clone() };
        assert_eq!(h.autopilot_integrate_step(&p, &dirty, &[ready.clone()], &reads), None);
        assert_eq!(h.autopilot.last_skip["/p"], "checkout has uncommitted changes");
        let low = ProjectProbe { free: Some(1 << 20), ..clean.clone() };
        assert_eq!(h.autopilot_integrate_step(&p, &low, &[ready.clone()], &reads), None);
        assert_eq!(h.autopilot.last_skip["/p"], "low disk: integrate waits");
        let mut blocked = reads;
        blocked.blockers.insert(5, vec![(4, "building".into())]);
        assert_eq!(h.autopilot_integrate_step(&p, &clean, &[ready], &blocked), None);
    }

    fn store_diff_report(id: i64, rev: &DiffRevision, report: moe_core::consequences::Report) {
        let (key, json) = (rev.key(), serde_json::to_string(&report).unwrap());
        store::with("test: report", move |db| db.set_consequences(id, "diff", &key, &json)).expect("stored");
        store::flush();
    }

    /// Card #618: Autopilot passes a sensitive ready card by (it stays ready with the note, the orchestrator is told once and reminded after
    /// `READ_REMIND`), takes the common card behind it, and takes the sensitive one after the structured decision.
    #[test]
    fn autopilot_holds_a_sensitive_ready_card_until_the_decision_and_takes_a_common_one() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let p = PathBuf::from("/p");
        let rev = DiffRevision { base: "b".into(), head: "h".into() };
        let (mut sensitive, mut common) = (card(880_101, &p, "ready"), card(880_102, &p, "ready"));
        sensitive.branch = Some("moe/card-a".into());
        common.branch = Some("moe/card-b".into());
        let mut revs: HashMap<(i64, String), String> = HashMap::new();
        for (c, report) in [
            (&sensitive, moe_core::consequences::Report { sensitive: Some(true), ..Default::default() }),
            (&common, moe_core::consequences::Report { sensitive: Some(false), ..Default::default() }),
        ] {
            h.consequences.resolved.insert(c.id, rev.clone());
            revs.insert((c.id, "diff".into()), rev.key());
            store_diff_report(c.id, &rev, report);
        }
        let cards = vec![sensitive.clone(), common.clone()];
        let reads = TickReads { cards: cards.clone(), revs: revs.into(), ..TickReads::default() };
        let clean = ProjectProbe { checked: true, head: "develop".into(), base: Some("develop".into()), free: Some(50 << 30), min_free: 1 << 30, integrate_min_free: 1 << 30, ..ProjectProbe::default() };
        assert_eq!(h.autopilot_integrate_step(&p, &clean, &cards, &reads), Some(880_102), "the common card goes on, the sensitive one is passed by");
        assert!(h.autopilot.read_held.contains_key(&880_101) && !h.autopilot.read_held.contains_key(&880_102));
        store::flush();
        let log = store::read("events", |db| db.events(880_101)).unwrap_or_default();
        assert!(log.iter().any(|e| e.kind == "note" && e.text.starts_with(READ_HOLD_NOTE)), "the card carries the note");
        // told once: the next tick does not log or notify again before the reminder is due
        let told = h.autopilot.read_held[&880_101].at;
        h.autopilot_integrate_step(&p, &clean, &cards, &reads);
        assert_eq!(h.autopilot.read_held[&880_101].at, told);
        h.autopilot.read_held.get_mut(&880_101).unwrap().at = std::time::Instant::now().checked_sub(READ_REMIND + Duration::from_secs(1)).expect("an instant 30 minutes back");
        h.autopilot_integrate_step(&p, &clean, &cards, &reads);
        assert!(h.autopilot.read_held[&880_101].at.elapsed() < READ_REMIND, "the reminder went out and restarted the clock");
        // the structured decision releases it
        store::log_card("test: decision", 880_101, "decision", &moe_core::consequences::read_record("#880101", "read it"));
        store::flush();
        assert_eq!(h.autopilot_integrate_step(&p, &clean, &[sensitive], &TickReads { cards: vec![], revs: reads.revs.clone(), ..TickReads::default() }), Some(880_101));
    }

    /// Card #694: many ticks with a sensitive card sitting in ready and no decision tell the orchestrator once, and again only after
    /// `READ_REMIND`, a new reason or a new diff revision.
    #[test]
    fn many_ticks_on_a_held_card_queue_one_notice_then_a_reminder() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let p = PathBuf::from("/p694");
        let mut s = crate::session::Session::new(2, moe_acp::AgentKind::Claude, p.clone(), moe_core::Level::default());
        s.role = "coordinator".into();
        s.key = "coord694".into();
        h.sessions = vec![s].into();
        h.sessions[0].running = true;
        let rev = DiffRevision { base: "b".into(), head: "h".into() };
        let mut sensitive = card(880_201, &p, "ready");
        sensitive.branch = Some("moe/card-s".into());
        h.consequences.resolved.insert(sensitive.id, rev.clone());
        store_diff_report(sensitive.id, &rev, moe_core::consequences::Report { sensitive: Some(true), ..Default::default() });
        let cards = vec![sensitive.clone()];
        let reads = TickReads { cards: cards.clone(), revs: HashMap::from([((sensitive.id, "diff".to_string()), rev.key())]).into(), ..TickReads::default() };
        let clean = ProjectProbe { checked: true, head: "develop".into(), base: Some("develop".into()), free: Some(50 << 30), min_free: 1 << 30, integrate_min_free: 1 << 30, ..ProjectProbe::default() };
        let held = |h: &Host| h.coord_queue.get(&2).map_or(0, |q| q.iter().filter(|n| n.contains("#880201")).count());
        // The card leaves ready for a tick now and then (a gate pass, a stale read) and comes back: still one notice.
        let mut away = sensitive.clone();
        away.lane = "validating".into();
        for i in 0..50 {
            if i % 2 == 1 {
                h.autopilot_integrate_step(&p, &clean, &[away.clone()], &reads);
            }
            h.autopilot_integrate_step(&p, &clean, &cards, &reads);
        }
        assert_eq!(held(&h), 1, "fifty ticks, one notice");
        h.autopilot.read_held.get_mut(&880_201).unwrap().at = std::time::Instant::now().checked_sub(READ_REMIND + Duration::from_secs(1)).expect("an instant back");
        for _ in 0..50 {
            h.autopilot_integrate_step(&p, &clean, &cards, &reads);
        }
        let q = &h.coord_queue[&2];
        assert_eq!(held(&h), 2, "the reminder adds one: {q:?}");
        assert!(q[1].contains("reminder"));
    }

    /// Card #694: a different reason or a new diff revision tells the orchestrator again at once, before `READ_REMIND`.
    #[test]
    fn a_held_card_is_told_again_when_the_reason_or_the_revision_changes() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        let p = PathBuf::from("/p694b");
        let mut s = crate::session::Session::new(2, moe_acp::AgentKind::Claude, p.clone(), moe_core::Level::default());
        s.role = "coordinator".into();
        s.key = "coord694b".into();
        s.running = true;
        h.sessions = vec![s].into();
        let mut c = card(880_202, &p, "ready");
        c.branch = Some("moe/card-t".into());
        let rev = DiffRevision { base: "b".into(), head: "h1".into() };
        h.consequences.resolved.insert(c.id, rev);
        let count = |h: &Host| h.coord_queue.get(&2).map_or(0, Vec::len);
        let (a, b) = (vec!["review 4/5".to_string()], vec!["touches the schema".to_string()]);
        for _ in 0..5 {
            h.read_hold_notice(&p, &c, &a);
        }
        assert_eq!(count(&h), 1);
        h.read_hold_notice(&p, &c, &b);
        assert_eq!(count(&h), 2, "another reason");
        // delivered meanwhile (an identical copy still waiting would be the same notice)
        h.coord_queue.clear();
        h.consequences.resolved.insert(c.id, DiffRevision { base: "b".into(), head: "h2".into() });
        for _ in 0..5 {
            h.read_hold_notice(&p, &c, &b);
        }
        assert_eq!(count(&h), 1, "a new diff revision, once");
    }

    fn quiet(idle_s: u64) -> Quiet {
        Quiet { idle: Duration::from_secs(idle_s), typed_text: false, popup_open: false, youngest_agent: None, integrating: false, validating: false }
    }

    #[test]
    fn a_restart_that_was_asked_for_waits_for_a_short_pause_and_never_over_words_not_sent() {
        let mut host = Host::new();
        let ago = |s| std::time::Instant::now().checked_sub(Duration::from_secs(s));
        host.autopilot.last_input = ago(3);
        assert_eq!(host.may_restart(), Err(NotYet::Active));
        host.autopilot.last_input = ago(15);
        assert_eq!(host.may_restart(), Ok(()));
        host.set_window_quiet(crate::orchestra::state::WindowQuiet { typed_text: true, popup_open: false });
        assert_eq!(host.may_restart(), Err(NotYet::TypedText));
    }

    /// Card MOE-1174: the rebuild is the project's `bundle` task, in the run_task queues.
    #[cfg(unix)]
    #[test]
    fn the_rebuild_is_the_bundle_task_in_the_queues() {
        let _q = crate::orchestra::queue_test_lock();
        let moe = temp_project("bundle-task");
        std::fs::create_dir_all(moe.join(".git")).unwrap();
        std::fs::create_dir_all(moe.join(".moe")).unwrap();
        std::fs::write(moe.join(".moe/tasks.toml"), "[[task]]\nname = \"bundle\"\nqueue = \"other\"\non = \"local\"\ncmd = \"touch built\"\n").unwrap();
        run_bundle(&moe).unwrap();
        assert!(moe.join("built").is_file());
        let listed = crate::run_task::tracked().into_iter().find(|r| r.name == "bundle" && r.project == moe.display().to_string()).expect("the status knows the run");
        assert_eq!((listed.session, listed.card), (None, None));

        std::fs::write(moe.join(".moe/tasks.toml"), "[[task]]\nname = \"bundle\"\nqueue = \"other\"\ncmd = \"echo boom; exit 1\"\n").unwrap();
        let e = run_bundle(&moe).unwrap_err();
        assert!(e.starts_with("bundle failed:"), "{e}");
    }

    #[test]
    fn only_the_program_of_a_bundle_with_the_new_interface_is_one() {
        let app = temp_project("app-bundle").join("Moe.app/Contents");
        for dir in ["MacOS", "Resources"] {
            std::fs::create_dir_all(app.join(dir)).unwrap();
        }
        let exe = app.join("MacOS/Moe");
        assert!(!in_app_bundle(&exe));
        std::fs::write(app.join("Resources/moe-owner"), "").unwrap();
        assert!(in_app_bundle(&exe));
        assert!(!in_app_bundle(Path::new("moe-app")));
    }

    /// Card #1164: a bundle.sh that fails at any step, compiled here or elsewhere, leaves the app that was in dist as it was.
    #[cfg(unix)]
    #[test]
    fn a_bundle_that_fails_leaves_the_previous_app() {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/bundle.test.sh");
        let out = std::process::Command::new("bash").arg(script).output().expect("bash runs");
        assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn a_landed_moe_card_builds_announces_postpones_and_restarts_only_what_the_build_held() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let moe = temp_project("moe");
        std::fs::create_dir_all(moe.join("crates/moe-host")).unwrap();
        std::fs::write(moe.join("bundle.sh"), "").unwrap();
        set(format!("autopilot:{}", project_key(&moe)), "1");
        let mut h = Host::new();
        let mut c = card(1, &moe, "done");
        c.title = "landed".into();
        h.cards_sorted = std::sync::Arc::new(vec![c]);
        assert_eq!(h.restart_step(|| quiet(500)), RestartStep::Nothing, "nothing landed");
        h.autopilot.landed.push((1, "landed".into(), true));
        assert_eq!(h.restart_step(|| quiet(500)), RestartStep::Bundle { project: moe.clone(), n: 1 });
        assert_eq!(h.restart_step(|| quiet(500)), RestartStep::Nothing, "one build at a time");
        // A card lands during the build: the build is stale.
        h.autopilot.landed.push((2, "second".into(), true));
        assert_eq!(h.bundle_finished(1, Ok(())), BundleNext::Rebuild);
        assert_eq!(h.restart_step(|| quiet(500)), RestartStep::Bundle { project: moe.clone(), n: 2 });
        assert!(matches!(h.bundle_finished(2, Ok(())), BundleNext::Built(l) if l.len() == 2));
        assert_eq!(h.restart_step(|| quiet(10)), RestartStep::Nothing, "the window is not idle yet");
        assert_eq!(h.restart_step(|| quiet(500)), RestartStep::Announce { n: 2 });
        assert_eq!(h.restart_step(|| quiet(500)), RestartStep::Nothing, "announced once");
        h.autopilot_postpone();
        assert_eq!(h.restart_step(|| quiet(500)), RestartStep::Nothing, "postponed");
        assert_eq!(h.restart_now(|| quiet(500)), RestartNow::Skip, "the postponed announcement does nothing");
        // Announced again after the postponement; a card lands before the restart.
        h.autopilot.postponed_until = None;
        assert_eq!(h.restart_step(|| quiet(500)), RestartStep::Announce { n: 2 });
        h.autopilot.landed.push((3, "third".into(), true));
        assert_eq!(h.restart_now(|| Quiet { typed_text: true, ..quiet(500) }), RestartNow::Cancelled(NotYet::TypedText));
        h.autopilot.restart_at = Some(std::time::Instant::now());
        assert_eq!(h.restart_now(|| quiet(500)), RestartNow::Go);
        assert_eq!(h.autopilot.landed.iter().map(|l| l.0).collect::<Vec<_>>(), [3], "the card that landed later waits for the next build");
        // A failed build forgets what landed.
        assert_eq!(h.bundle_finished(1, Err("boom".into())), BundleNext::Failed("boom".into()));
        assert_eq!(h.autopilot.landed.len(), 0);
    }

    #[test]
    fn other_projects_get_one_batch_toast_once_nothing_waits_to_merge() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut h = Host::new();
        h.autopilot.landed = vec![(1, "a".into(), false), (2, "moe".into(), true), (3, "c".into(), false)];
        h.integrating = Some(9);
        assert!(h.take_batch_toast().is_none(), "an integrate is running");
        h.integrating = None;
        let toast = h.take_batch_toast().expect("a batch");
        assert_eq!(toast.iter().map(|l| l.0).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(h.autopilot.landed.iter().map(|l| l.0).collect::<Vec<_>>(), [2], "Moe's own stay for the rebuild");
    }

    /// Card #567: the orchestrator moves a card to building with no worker; the clock passes the lease timeout, the card stays in
    /// building, the log says why and Autopilot does not start it. Memory database, injected clock, no sleep.
    #[test]
    fn a_card_the_orchestrator_holds_in_building_outlives_the_lease_timeout_and_autopilot_leaves_it() {
        use crate::orchestra::cards::{MoveArgs, move_write};
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut db = moe_db::Db::memory().unwrap();
        let p = PathBuf::from("/p");
        let key = project_key(&p);
        db.save_session(&moe_db::SessionRow { key: "coord".into(), agent: "claude".into(), cwd: key.clone(), role: "coordinator".into(), ..Default::default() }).unwrap();
        let id = db.add_card(&moe_db::NewCard { project: key, title: "t".into(), ..Default::default() }).unwrap();
        let args = MoveArgs { id, lane: "building".into(), epoch: None, note: None, deps: None };
        let (_, card) = move_write(&mut db, "coordinator", &args).unwrap().unwrap();
        assert_eq!((card.lane.as_str(), card.session_key.as_deref()), ("building", Some("coord")));
        assert!(db.events(id).unwrap().iter().any(|e| e.kind == "lease" && e.text.contains("held by the orchestrator")));
        let later = moe_db::now() + 10 * super::super::LEASE.as_secs() as i64;
        assert!(db.expire_leases(later).unwrap().is_empty(), "no timeout while the coordinator lives");
        let card = db.card(id).unwrap();
        assert_eq!(card.lane, "building");
        let mut h = Host::new();
        let cards = [card];
        assert_eq!(h.spawn_pass(&cards, &reads_for(&cards), true).pick, None, "Autopilot does not start it");
        // The coordinator is closed: the card goes back to the inbox, as an unheld one does today.
        db.save_session(&moe_db::SessionRow { key: "coord".into(), agent: "claude".into(), cwd: project_key(&p), role: "coordinator".into(), archived: true, ..Default::default() }).unwrap();
        assert_eq!(db.expire_leases(later).unwrap(), vec![id]);
        assert_eq!(db.card(id).unwrap().lane, "inbox");
    }

    /// Card #567, the worker's side stays as it was: its lease expires, and a worker's own move to building takes no coordinator hold.
    #[test]
    fn a_worker_lease_still_expires_and_a_worker_move_is_not_held_by_the_orchestrator() {
        use crate::orchestra::cards::{MoveArgs, move_write};
        let mut db = moe_db::Db::memory().unwrap();
        let key = project_key(Path::new("/p"));
        db.save_session(&moe_db::SessionRow { key: "coord".into(), agent: "claude".into(), cwd: key.clone(), role: "coordinator".into(), ..Default::default() }).unwrap();
        db.save_session(&moe_db::SessionRow { key: "w1".into(), agent: "claude".into(), cwd: key.clone(), role: "worker".into(), ..Default::default() }).unwrap();
        let id = db.add_card(&moe_db::NewCard { project: key, title: "t".into(), ..Default::default() }).unwrap();
        let epoch = db.lease(id, "w1", None, None, Duration::from_secs(60)).unwrap();
        let later = moe_db::now() + 3600;
        assert_eq!(db.expire_leases(later).unwrap(), vec![id], "the silent worker loses the card, its session being alive or not");
        db.move_card(id, "needs_you", None, None).unwrap();
        let args = MoveArgs { id, lane: "building".into(), epoch: Some(epoch + 1), note: None, deps: None };
        let (_, card) = move_write(&mut db, "worker", &args).unwrap().unwrap();
        assert_eq!(card.session_key, None, "only the coordinator's move is held by the orchestrator");
    }
}
