//! Autopilot (ADR 0006 rails, card #149): Moe itself does what the orchestrator did by hand on
//! each [moe] note: integrate ready cards, start the next inbox card when a slot frees, and
//! (for the project that builds Moe) rebuild and restart the app at a quiet moment. Deterministic
//! Rust, no LLM turn. The decisions are pure functions below, tested; `Moe::autopilot_tick`
//! reads the app and acts.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::Context;
use moe_db::Card;
use moe_plugins::wit_ui::{Button, Color, Notification, Progress};
use serde_json::json;

use crate::app::Moe;
use crate::store;
use super::{base_branch, git, project_key, short, wip_limit};

/// What a worker's own build writes on top of the cloned target (measured, ADR 0036).
pub const WORKER_COST_BYTES: u64 = WORKER_COST_GB << 30;
const WORKER_COST_GB: u64 = 4;
/// Margin kept on top of the worker cost.
const FREE_MARGIN_BYTES: u64 = 2 << 30;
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

fn setting_value(stored: Option<&str>, has_orchestrator: bool) -> bool {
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
pub(super) fn integrate_free_bytes(project: &Path) -> Option<u64> {
    [free_bytes(project), free_bytes(&moe_db::data_dir())].into_iter().flatten().min()
}

pub fn disk_ok(free: u64, min: u64) -> bool {
    free >= min
}

/// Whether integrate waits: low disk, or no more room than when the gates last hit ENOSPC.
fn integrate_waits(free: Option<u64>, min: u64, failed_at: Option<u64>) -> bool {
    free.is_some_and(|f| !disk_ok(f, min) || failed_at.is_some_and(|x| f <= x))
}

/// Free bytes under `dir` (`df -Pk`); None when it cannot be read, which never blocks work.
pub(super) fn free_bytes(dir: &Path) -> Option<u64> {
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
struct ProbeRequest {
    project: PathBuf,
    base: Option<String>,
    /// A card is ready: only then does anything look at the checkout.
    has_ready: bool,
}

/// What a tick read from disk and git for one project. Git runs only when a card is ready:
/// nothing else looks at the checkout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ProjectProbe {
    base: Option<String>,
    /// The checked-out branch ("" when unreadable or detached).
    head: String,
    dirty: bool,
    /// Whether `head` and `dirty` were read (git runs only when a card was ready).
    checked: bool,
    /// Free bytes an integrate can count on: the smaller of the checkout's volume and the private integrate target's (ADR 0041).
    free: Option<u64>,
    min_free: u64,
    /// `min_free` plus a cold-build allowance while the private integrate target does not exist yet (ADR 0041).
    integrate_min_free: u64,
}

impl ProjectProbe {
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

struct Snapshot {
    probes: std::collections::HashMap<PathBuf, ProjectProbe>,
    data_free: Option<u64>,
}

impl Snapshot {
    /// Blocking: runs on the background executor.
    fn gather(wanted: Vec<ProbeRequest>) -> Self {
        let probes = wanted.iter().map(|r| (r.project.clone(), ProjectProbe::gather(r))).collect();
        Self { probes, data_free: free_bytes(&moe_db::data_dir()) }
    }
}

// ---- the tick's reads ------------------------------------------------------------------

/// Everything a tick reads from the database, in one pass (`load_tick`); the decisions of the tick
/// read only this. A stale entry only decides what to try: spawning, integrating and moving re-check
/// the card in the database before they write (leases and lanes are compare-and-set there).
#[derive(Default)]
pub(super) struct TickReads {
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
pub(super) trait TickSource {
    fn cards(&self) -> moe_db::Result<Vec<Card>>;
    fn revs(&self, ids: &[i64]) -> moe_db::Result<HashMap<(i64, String), String>>;
    fn open_blockers(&self, ids: &[i64]) -> moe_db::Result<HashMap<i64, Vec<(i64, String)>>>;
    /// Events of one kind per card, optionally only those whose text starts with the prefix.
    fn events_of_kind(&self, ids: &[i64], kind: &str, prefix: Option<&str>) -> moe_db::Result<HashMap<i64, Vec<moe_db::CardEvent>>>;
}

pub(super) struct DbSource<'a>(pub &'a moe_db::Db);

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
pub(super) fn load_tick(src: &impl TickSource) -> moe_db::Result<TickReads> {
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
fn wip_of(cards: &[Card]) -> i64 {
    cards.iter().filter(|c| c.in_wip()).count() as i64
}

// ---- state -----------------------------------------------------------------------------

#[derive(Default)]
pub struct Autopilot {
    ticking: bool,
    /// A tick was asked for while one was in flight: run another once it settles.
    rerun: bool,
    queued: bool,
    /// Last reason a project was skipped, so the log says it once.
    last_skip: std::collections::HashMap<String, String>,
    disk_low: bool,
    /// Free bytes at the last integrate that hit ENOSPC: it is retried only once free space has grown.
    pub(super) nospace_free: Option<u64>,
    briefless_told: HashSet<i64>,
    held_told: HashSet<i64>,
    /// Cards whose worker could not start (worktree failed): not retried until they leave the inbox.
    pub(super) spawn_failed: HashSet<i64>,
    /// Cards that landed (id, title, in the Moe project) since the last batch toast.
    landed: Vec<(i64, String, bool)>,
    bundling: bool,
    /// bundle.sh succeeded for this many landed cards.
    built: Option<usize>,
    restart_at: Option<Instant>,
    postponed_until: Option<Instant>,
    pub last_input: Option<Instant>,
    /// What the last tick read off the main thread, per project.
    probes: std::collections::HashMap<PathBuf, ProjectProbe>,
    /// Free bytes of Moe's data volume at the last tick, with the moment it was read.
    data_free: Option<(Option<u64>, Instant)>,
    probed_at: Option<Instant>,
}

/// How old a tick's reading may be for MCP tools to reuse it instead of reading again.
const PROBE_MAX_AGE: Duration = Duration::from_secs(30);

impl Autopilot {
    /// The branch checked out in `project`, if the last tick read it recently (a tick reads it only when a card is ready).
    pub(super) fn recent_head(&self, project: &Path) -> Option<String> {
        let fresh = self.probed_at.is_some_and(|t| t.elapsed() < PROBE_MAX_AGE);
        self.probes.get(project).filter(|p| fresh && p.checked && !p.head.is_empty()).map(|p| p.head.clone())
    }

    /// Free bytes of Moe's data volume, if the last tick read it recently. `None`: read it again.
    pub(super) fn recent_data_free(&self) -> Option<u64> {
        self.data_free.filter(|(_, t)| t.elapsed() < PROBE_MAX_AGE).and_then(|(f, _)| f)
    }
}

impl Moe {
    /// A card landed on the base branch of an Autopilot project; counted for the batch toast
    /// and, for the Moe project, for the rebuild.
    pub(super) fn autopilot_landed(&mut self, id: i64, project: &Path) {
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

    fn autopilot_on(&self, project: &Path) -> bool {
        autopilot_enabled(project, self.coordinator(project).is_some())
    }

    /// Runs soon, not now: callers are mid-change (`board_changed` fires inside spawn and move).
    pub fn autopilot_soon(&mut self, cx: &mut Context<Self>) {
        if self.autopilot.queued {
            return;
        }
        self.autopilot.queued = true;
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this, cx| {
                this.autopilot.queued = false;
                this.autopilot_tick(cx);
            });
        })
        .detach();
    }

    fn skip(&mut self, project: &Path, why: &str) {
        if self.autopilot.last_skip.insert(project_key(project), why.into()).as_deref() != Some(why) {
            tracing::info!(project = %project.display(), why, "autopilot: skipped");
        }
    }

    /// Every minute and after each board change. One batched read (cards, report revisions, blockers,
    /// design holds) and the slow probes (git, `df`) run in background tasks; the decisions then run on
    /// the main thread over those two snapshots, without touching the database again.
    pub fn autopilot_tick(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.autopilot.ticking, true) {
            self.autopilot.rerun = true;
            return;
        }
        super::tmp_sweep::sweep_if_due();
        cx.spawn(async move |this, cx| {
            let reads = store::read_async("autopilot tick", |db| load_tick(&DbSource(db))).await.unwrap_or_default();
            let reads = Arc::new(reads);
            let task_reads = reads.clone();
            let wanted = this
                .update(cx, |this, cx| {
                    this.ensure_consequences(&task_reads.cards, &task_reads.revs, cx);
                    this.probe_requests(&task_reads)
                })
                .unwrap_or_default();
            let snapshot = cx.background_executor().spawn(async move { Snapshot::gather(wanted) }).await;
            let _ = this.update(cx, |this, cx| {
                this.autopilot_decide(snapshot, &reads, cx);
                this.autopilot.ticking = false;
                if std::mem::take(&mut this.autopilot.rerun) {
                    this.autopilot_tick(cx);
                }
            });
        })
        .detach();
    }

    /// The projects Autopilot works on, from the tick's cards (no DB read).
    fn probe_requests(&self, reads: &TickReads) -> Vec<ProbeRequest> {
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

    fn autopilot_decide(&mut self, snapshot: Snapshot, reads: &TickReads, cx: &mut Context<Self>) {
        let Snapshot { probes, data_free } = snapshot;
        self.autopilot.probes = probes;
        self.autopilot.probed_at = Some(Instant::now());
        self.autopilot.data_free = Some((data_free, Instant::now()));
        let projects: Vec<PathBuf> = self.autopilot.probes.keys().cloned().collect();
        for project in projects {
            // The project may have switched autopilot off while the snapshot was gathered.
            if self.autopilot_on(&project) {
                self.autopilot_project(&project, reads, data_free, cx);
            }
        }
        self.autopilot_restart(cx);
    }

    fn autopilot_project(&mut self, project: &Path, reads: &TickReads, data_free: Option<u64>, cx: &mut Context<Self>) {
        let Some(probe) = self.autopilot.probes.get(project).cloned() else { return };
        let key = project_key(project);
        let mut cards: Vec<Card> = reads.cards.iter().filter(|c| c.project == key).cloned().collect();
        // a. integrate one ready card at a time, only into a clean checkout on the base branch:
        // a refused integrate would otherwise send the ready card back to building.
        // The gates run in the project checkout: its volume counts, not Moe's data volume.
        let low_disk = integrate_waits(probe.free, probe.integrate_min_free, self.autopilot.nospace_free);
        if !low_disk {
            self.autopilot.nospace_free = None;
        }
        let blocker = probe.blocker();
        if let Some(why) = blocker.filter(|_| cards.iter().any(|c| c.lane == "ready")) {
            self.skip(project, why);
        } else if low_disk && cards.iter().any(|c| c.lane == "ready") {
            // The gates would run out of space halfway: wait for room instead.
            self.skip(project, "low disk: integrate waits");
        } else if self.host.integrating.is_none()
            && let Some(c) = cards.iter().find(|c| c.lane == "ready" && c.branch.is_some() && super::consequences::ready_diff_revision_in(c, &self.consequences, &reads.revs).is_some() && reads.blockers.get(&c.id).is_none_or(Vec::is_empty))
        {
            match self.board_tool("integrate", &json!({"project": project, "card": c.id}), None, cx) {
                Ok(m) => tracing::info!(card = c.id, "autopilot: integrating: {m}"),
                Err(e) => self.skip(project, &format!("integrate #{}: {}", c.id, short(&e, 160))),
            }
        }
        // c. spawn into free slots
        let limit = wip_limit(project);
        if wip_of(&cards) >= limit || !cards.iter().any(|c| c.lane == "inbox") {
            return;
        }
        if base_branch(project).is_none() {
            return self.skip(project, "no base branch set");
        }
        // d. disk
        let min = probe.min_free;
        if let Some(free) = data_free.filter(|f| !disk_ok(*f, min)) {
            if !self.autopilot.disk_low {
                self.autopilot.disk_low = true;
                tracing::warn!(free, "autopilot: low disk; not starting workers");
                let body = self.i18n.ta("autopilot-disk-low-body", &[("gb", ((free >> 30) as i64).into()), ("need", ((min >> 30) as i64).into())]);
                let title = self.i18n.t("autopilot-disk-low");
                self.notify_user(&title, &body, 0);
                self.notify("autopilot-disk-low", Notification { title, body: Some(body), color: Color::Amber, progress: Progress::None, sticky: true, buttons: vec![] });
            }
            return self.skip(project, "low disk");
        }
        if std::mem::take(&mut self.autopilot.disk_low) {
            tracing::info!("autopilot: disk space is back; resuming");
            self.toasts.dismiss(crate::toast::APP, "autopilot-disk-low");
        }
        for _ in 0..limit {
            if wip_of(&cards) >= limit {
                break;
            }
            // The first pass reads the tick's cards; a spawn refreshes the cache (board_changed), which later passes read.
            let fresh = cards.clone();
            forget_moved(&mut self.autopilot.spawn_failed, fresh.iter().filter(|c| c.lane == "inbox").map(|c| c.id));
            let pending_ids: std::collections::HashSet<i64> = fresh.iter().filter(|c| self.consequences.pending(c, &reads.revs)).map(|c| c.id).collect();
            let report_pending = |c: &moe_db::Card| pending_ids.contains(&c.id);
            let cands: Vec<Candidate> = fresh
                .iter()
                .filter(|c| c.lane == "inbox" && c.session_key.is_none())
                .map(|c| Candidate {
                    id: c.id,
                    urgent: c.urgent,
                    created_at: c.created_at,
                    blocked: reads.blockers.get(&c.id).is_some_and(|b| !b.is_empty()),
                    held: self.autopilot.spawn_failed.contains(&c.id) || report_pending(c) || reads.proposed.contains(&c.id),
                })
                .collect();
            // A card without its report waits for the orchestrator; it is told once.
            let held: Vec<i64> = fresh.iter().filter(|c| c.lane == "inbox" && c.session_key.is_none() && report_pending(c)).map(|c| c.id).filter(|id| cands.iter().any(|k| k.id == *id && !k.blocked) && !self.autopilot.spawn_failed.contains(id) && !reads.proposed.contains(id)).collect();
            for id in held {
                if self.autopilot.held_told.insert(id) {
                    tracing::info!(card = id, "autopilot: held until its consequences report is ready");
                    let why = "its report is not ready. Moe will not start it without a report; retry spawn_worker once it appears, or disable the consequences gate.";
                    self.notify_coordinator(project, format!("Autopilot: card #{id} is held: {why}"), false, cx);
                }
            }
            // A card without a brief waits for the orchestrator; it is told once.
            let mut cands = cands;
            let id = loop {
                let Some(id) = next_card(&cands) else { return };
                if brief_of(&fresh, id, &reads.briefs).is_some() {
                    break id;
                }
                if self.autopilot.briefless_told.insert(id) {
                    tracing::info!(card = id, "autopilot: no brief stored; leaving the card for the orchestrator");
                    self.notify_coordinator(project, format!("Autopilot: card #{id} has no brief yet; Autopilot will not start it. Spawn it yourself with spawn_worker (its brief is then kept for re-spawns)."), false, cx);
                }
                cands.retain(|c| c.id != id);
            };
            let brief = brief_of(&fresh, id, &reads.briefs).unwrap_or_default();
            match self.spawn_worker_now(project, &json!({"project": project, "card": id, "brief": brief}), None, data_free, cx) {
                // The lease lands a moment later; the cards cache already shows the holder, so the loop sees the slot taken.
                Ok(_) => {
                    tracing::info!(card = id, "autopilot: worker spawned from the stored brief");
                    cards = self.project_cards(project);
                }
                Err(e) => return self.skip(project, &format!("spawn #{id}: {}", short(&e, 160))),
            }
        }
    }

    /// The batch toast, bundle.sh and the guarded restart (Moe's own project only).
    fn autopilot_restart(&mut self, cx: &mut Context<Self>) {
        // Other projects: one batch toast once nothing else is waiting to merge.
        if self.host.integrating.is_none() && self.autopilot.landed.iter().any(|l| !l.2) && !self.integration_pending(None) {
            let (rest, mine): (Vec<_>, Vec<_>) = std::mem::take(&mut self.autopilot.landed).into_iter().partition(|l| l.2);
            self.autopilot.landed = rest;
            self.landed_toast(&mine);
        }
        if !self.autopilot.landed.iter().any(|l| l.2) {
            return;
        }
        let Some(project) = self.moe_project() else { return };
        let quiet_board = self.host.integrating.is_none() && !self.integration_pending(Some(&project));
        if self.autopilot.built.is_none() && !self.autopilot.bundling && quiet_board {
            self.autopilot.bundling = true;
            let n = self.autopilot.landed.len();
            tracing::info!(n, "autopilot: running bundle.sh in the background");
            let dir = project.clone();
            cx.spawn(async move |this, cx| {
                let r = cx
                    .background_executor()
                    .spawn(async move { std::process::Command::new("./bundle.sh").current_dir(&dir).output().map_err(|e| e.to_string()).and_then(|o| if o.status.success() { Ok(()) } else { Err(short(&String::from_utf8_lossy(&o.stderr), 400)) }) })
                    .await;
                let _ = this.update(cx, |this, cx| this.bundle_done(n, r, cx));
            })
            .detach();
        }
        let Some(n) = self.autopilot.built else { return };
        if self.autopilot.restart_at.is_some() || self.autopilot.postponed_until.is_some_and(|t| Instant::now() < t) {
            return;
        }
        match restart_guard(&self.quiet(false, cx)) {
            Ok(()) => {
                tracing::info!(n, "autopilot: announcing the restart in 30 s");
                self.autopilot.restart_at = Some(Instant::now() + ANNOUNCE);
                let title = self.i18n.ta("autopilot-restart-toast", &[("n", (n as i64).into())]);
                let button = Button { label: self.i18n.t("autopilot-postpone"), action: "autopilot-postpone".into() };
                self.notify(RESTART_TOAST, Notification { title, body: None, color: Color::Accent, progress: Progress::Indeterminate, sticky: true, buttons: vec![button] });
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(ANNOUNCE).await;
                    let _ = this.update(cx, Moe::autopilot_restart_now);
                })
                .detach();
                cx.notify();
            }
            Err(why) => tracing::debug!(?why, "autopilot: restart waits for a quiet moment"),
        }
    }

    fn bundle_done(&mut self, n: usize, r: Result<(), String>, cx: &mut Context<Self>) {
        self.autopilot.bundling = false;
        match r {
            Ok(()) => {
                tracing::info!(n, "autopilot: bundle.sh succeeded");
                if !build_covers(self.autopilot.landed.len(), n) {
                    // A card landed while it ran: it is not in this build; build again.
                    tracing::info!(n, landed = self.autopilot.landed.len(), "autopilot: more cards landed during the build; rebuilding");
                    cx.notify();
                    return;
                }
                self.autopilot.built = Some(n);
                let landed = self.autopilot.landed.clone();
                self.landed_toast(&landed);
            }
            Err(e) => {
                tracing::warn!(error = %e, "autopilot: bundle.sh failed; not restarting");
                self.autopilot.landed.clear();
                let title = self.i18n.t("autopilot-build-failed");
                self.notify_user(&title, &e, 0);
                self.notify("autopilot-build-failed", Notification { title, body: Some(e), color: Color::Red, progress: Progress::None, sticky: true, buttons: vec![] });
            }
        }
        cx.notify();
    }

    /// "N changes landed": a macOS notification and a toast listing what is now there to try.
    fn landed_toast(&mut self, landed: &[(i64, String, bool)]) {
        if landed.is_empty() {
            return;
        }
        let title = self.i18n.ta("autopilot-landed", &[("n", (landed.len() as i64).into())]);
        let list = landed.iter().map(|(id, t, _)| format!("#{id} {t}")).collect::<Vec<_>>().join("\n");
        tracing::info!(n = landed.len(), "autopilot: a batch landed");
        self.notify_user(&title, &short(&list, 300), landed[0].0);
        self.notify("autopilot-landed", Notification { title, body: Some(list), color: Color::Green, progress: Progress::None, sticky: false, buttons: vec![] });
    }

    pub(crate) fn autopilot_postpone(&mut self, cx: &mut Context<Self>) {
        tracing::info!("autopilot: restart postponed 15 minutes");
        self.autopilot.restart_at = None;
        self.autopilot.postponed_until = Some(Instant::now() + POSTPONE);
        self.toasts.dismiss(crate::toast::APP, RESTART_TOAST);
        cx.notify();
    }

    fn autopilot_restart_now(&mut self, cx: &mut Context<Self>) {
        // Postponed in the meantime (restart_at cleared), or something started: skip this round.
        if self.autopilot.restart_at.take().is_none() {
            return;
        }
        if let Err(why) = restart_guard(&self.quiet(true, cx)) {
            tracing::info!(?why, "autopilot: restart cancelled, the app is busy again");
            self.toasts.dismiss(crate::toast::APP, RESTART_TOAST);
            return;
        }
        tracing::info!("autopilot: restarting to apply the new build");
        // Only what the build contained is applied; later landings stay for the next build.
        let n = self.autopilot.built.take().unwrap_or_default();
        drain_built(&mut self.autopilot.landed, n);
        // `restart` saves once (card #335).
        cx.defer(crate::restart);
    }

    /// A ready card Autopilot will integrate (its project is on, the card unblocked, the checkout clean on the base branch):
    /// the only kind worth waiting for before a build or a batch toast.
    fn integration_pending(&self, only: Option<&Path>) -> bool {
        // From the board caches (refreshed on every card change): this only decides whether to wait or to announce.
        self.cards_project_paths().into_iter().filter(|p| only.is_none_or(|o| o == p.as_path()) && p.is_dir() && self.autopilot_on(p)).any(|p| {
            let clean = ProjectProbe::clean_or_unknown(self.autopilot.probes.get(&p));
            clean && ready_waiting(&self.project_cards(&p), |id| self.host.card_meta.get(&id).is_none_or(|m| !m.blockers.is_empty()))
        })
    }

    /// The Moe project among the projects Autopilot works on, if any.
    fn moe_project(&self) -> Option<PathBuf> {
        self.cards_project_paths().into_iter().find(|p| is_moe_project(p) && self.autopilot_on(p))
    }

    /// Every project with a card, sorted, from the cards cache.
    fn cards_project_paths(&self) -> Vec<PathBuf> {
        let mut projects: Vec<&str> = self.host.cards_sorted.iter().map(|c| c.project.as_str()).collect();
        projects.sort_unstable();
        projects.dedup();
        projects.into_iter().map(PathBuf::from).collect()
    }

    /// `fresh_board`: ask the database whether a card is validating (the restart itself); otherwise the
    /// cards cache answers (the announcement, which `autopilot_restart_now` checks again).
    fn quiet(&self, fresh_board: bool, cx: &Context<Self>) -> Quiet {
        let now = Instant::now();
        let typed = !self.composer.read(cx).value().trim().is_empty();
        let youngest = self
            .host.sessions
            .iter()
            .filter(|s| matches!(s.role.as_str(), "worker" | "reviewer") && !s.archived && s.client.is_some())
            .filter_map(|s| age_from_key(&s.key))
            .min();
        Quiet {
            idle: self.autopilot.last_input.map_or(IDLE_BEFORE_RESTART, |t| now.duration_since(t)),
            typed_text: typed,
            popup_open: self.slash_open || self.chat_find_open || self.design_pick.is_some(),
            youngest_agent: youngest,
            integrating: self.host.integrating.is_some(),
            validating: if fresh_board { store::read("cards", |db| db.cards(None)).unwrap_or_default().iter().any(|c| c.lane == "validating") } else { self.host.cards_sorted.iter().any(|c| c.lane == "validating") },
        }
    }

    /// A macOS notification (and a log line) for something that needs the person.
    fn notify_user(&self, title: &str, body: &str, card: i64) {
        if self.notifications {
            crate::notify::post(&crate::notify::Note { title: title.into(), body: body.into(), target: crate::notify::Target::Card(card) });
        }
    }
}

/// A session key is its creation time in nanoseconds since the epoch, in hex (`store::new_key`).
fn age_from_key(key: &str) -> Option<Duration> {
    let nanos = u128::from_str_radix(key, 16).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(Duration::from_nanos(u64::try_from(now.checked_sub(nanos)?).ok()?))
}

/// A ready card Autopilot can integrate: it has a branch and nothing blocks it.
fn ready_waiting(cards: &[Card], blocked: impl Fn(i64) -> bool) -> bool {
    cards.iter().any(|c| c.lane == "ready" && c.branch.is_some() && !blocked(c.id))
}

/// Removes the first `n` landed entries (those the restarted build contains).
fn drain_built<T>(landed: &mut Vec<T>, n: usize) {
    landed.drain(..n.min(landed.len()));
}

/// A build made for `n` landed cards is current only if no card landed since it started.
fn build_covers(landed_now: usize, n: usize) -> bool {
    landed_now == n
}

/// Failed-spawn cards stay blocked only while they sit in the inbox: once someone moves one
/// out (orchestrator, user), the entry goes and a later return to the inbox is a fresh chance.
fn forget_moved(failed: &mut HashSet<i64>, inbox: impl Iterator<Item = i64>) {
    let inbox: HashSet<i64> = inbox.collect();
    failed.retain(|id| inbox.contains(id));
}

/// What to brief the worker with: the last spawn's brief, else the card's own spec.
fn brief_of(cards: &[Card], id: i64, briefs: &HashMap<i64, String>) -> Option<String> {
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
pub(super) fn last_brief(card: i64) -> Option<String> {
    store::read("events", |db| db.events(card)).unwrap_or_default().into_iter().rev().find(|e| e.kind == "brief").map(|e| e.text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A store that only counts the queries a tick makes.
    struct Fake {
        cards: Vec<Card>,
        reads: Cell<usize>,
    }

    impl TickSource for Fake {
        fn cards(&self) -> moe_db::Result<Vec<Card>> {
            self.reads.set(self.reads.get() + 1);
            Ok(self.cards.clone())
        }
        fn revs(&self, _: &[i64]) -> moe_db::Result<HashMap<(i64, String), String>> {
            self.reads.set(self.reads.get() + 1);
            Ok(HashMap::new())
        }
        fn open_blockers(&self, ids: &[i64]) -> moe_db::Result<HashMap<i64, Vec<(i64, String)>>> {
            self.reads.set(self.reads.get() + 1);
            Ok(ids.iter().map(|id| (*id, vec![(0, "building".to_string())])).collect())
        }
        fn events_of_kind(&self, ids: &[i64], kind: &str, _: Option<&str>) -> moe_db::Result<HashMap<i64, Vec<moe_db::CardEvent>>> {
            self.reads.set(self.reads.get() + 1);
            Ok(ids.iter().map(|id| (*id, vec![moe_db::CardEvent { id: *id, card_id: *id, at: 0, kind: kind.into(), text: format!("t{id}") }])).collect())
        }
    }

    fn board(n: i64) -> Vec<Card> {
        (1..=n).map(|id| Card { id, project: "/p".into(), lane: ["inbox", "ready", "building", "done"][(id % 4) as usize].into(), ..Default::default() }).collect()
    }

    /// The reads of a tick do not grow with the board: 5 queries for 4 cards and for 4000.
    #[test]
    fn a_tick_reads_a_constant_number_of_times_whatever_the_card_count() {
        let counts: Vec<usize> = [4, 40, 4000]
            .into_iter()
            .map(|n| {
                let fake = Fake { cards: board(n), reads: Cell::new(0) };
                let reads = load_tick(&fake).unwrap();
                assert_eq!(reads.cards.len(), n as usize);
                assert!(!reads.briefs.is_empty() && !reads.proposed.is_empty() && !reads.blockers.is_empty());
                fake.reads.get()
            })
            .collect();
        assert_eq!(counts, [5, 5, 5], "one read per kind of data, not per card");
    }

    #[test]
    fn wip_counts_workers_in_building_and_needs_you_only() {
        let c = |lane: &str, key: Option<&str>| Card { lane: lane.into(), session_key: key.map(Into::into), ..Default::default() };
        assert_eq!(wip_of(&[c("building", Some("k")), c("needs_you", Some("k")), c("validating", Some("k")), c("building", None), c("inbox", None)]), 2);
    }

    /// MCP tools reuse a tick's readings only while they are recent, and only when the tick really read them.
    #[test]
    fn recent_readings_are_reused_only_when_fresh_and_read() {
        use super::*;
        let mut a = Autopilot::default();
        let p = PathBuf::from("/p");
        a.probes.insert(p.clone(), ProjectProbe { checked: true, head: "develop".into(), ..ProjectProbe::default() });
        assert_eq!(a.recent_head(&p), None, "no tick has finished");
        a.probed_at = Some(Instant::now());
        assert_eq!(a.recent_head(&p).as_deref(), Some("develop"));
        a.probes.insert(p.clone(), ProjectProbe::default());
        assert_eq!(a.recent_head(&p), None, "git was not read at that tick");
        assert_eq!(a.recent_data_free(), None);
        a.data_free = Some((Some(5 << 30), Instant::now()));
        assert_eq!(a.recent_data_free(), Some(5 << 30));
        a.data_free = Some((Some(5 << 30), Instant::now().checked_sub(PROBE_MAX_AGE * 2).unwrap()));
        assert_eq!(a.recent_data_free(), None, "stale: read again");
    }

    fn cand(id: i64, urgent: bool, at: i64) -> Candidate {
        Candidate { id, urgent, created_at: at, blocked: false, held: false }
    }

    #[test]
    fn the_picker_takes_urgent_first_then_the_oldest() {
        assert_eq!(next_card(&[cand(1, false, 20), cand(2, false, 10), cand(3, true, 30)]), Some(3));
        assert_eq!(next_card(&[cand(1, false, 20), cand(2, false, 10)]), Some(2));
        assert_eq!(next_card(&[cand(5, false, 10), cand(4, false, 10)]), Some(4), "ties by id");
        assert_eq!(next_card(&[]), None);
    }

    #[test]
    fn the_picker_skips_blocked_and_held_cards() {
        let blocked = Candidate { blocked: true, ..cand(1, true, 1) };
        let held = Candidate { held: true, ..cand(2, true, 2) };
        assert_eq!(next_card(&[blocked.clone(), held.clone(), cand(3, false, 3)]), Some(3));
        assert_eq!(next_card(&[blocked, held]), None);
    }

    #[test]
    fn the_restart_waits_for_a_quiet_moment() {
        let quiet = Quiet { idle: Duration::from_secs(121), typed_text: false, popup_open: false, youngest_agent: Some(Duration::from_secs(300)), integrating: false, validating: false };
        assert_eq!(restart_guard(&quiet), Ok(()));
        assert_eq!(restart_guard(&Quiet { youngest_agent: None, ..quiet }), Ok(()));
        assert_eq!(restart_guard(&Quiet { idle: Duration::from_secs(119), ..quiet }), Err(NotYet::Active));
        assert_eq!(restart_guard(&Quiet { typed_text: true, ..quiet }), Err(NotYet::TypedText));
        assert_eq!(restart_guard(&Quiet { popup_open: true, ..quiet }), Err(NotYet::Popup));
        assert_eq!(restart_guard(&Quiet { youngest_agent: Some(Duration::from_secs(60)), ..quiet }), Err(NotYet::FreshAgent));
        assert_eq!(restart_guard(&Quiet { integrating: true, ..quiet }), Err(NotYet::Integrating), "an integrate's gates must not be killed");
        assert_eq!(restart_guard(&Quiet { validating: true, ..quiet }), Err(NotYet::Validating), "a card's gates or reviewer are running");
    }

    #[test]
    fn the_setting_defaults_to_on_only_with_an_orchestrator() {
        assert!(setting_value(None, true));
        assert!(!setting_value(None, false));
        assert!(!setting_value(Some("0"), true), "an explicit off wins");
        assert!(setting_value(Some("1"), false), "an explicit on wins");
        assert!(!setting_value(Some(""), false));
    }

    #[test]
    fn a_session_key_tells_its_age() {
        let fresh = crate::store::new_key();
        assert!(age_from_key(&fresh).unwrap() < Duration::from_secs(5));
        assert_eq!(age_from_key("not hex"), None);
    }

    #[test]
    fn integrate_waits_for_a_clean_checkout_on_the_base_branch() {
        assert_eq!(checkout_blocker("develop", Some("develop"), false), None);
        assert_eq!(checkout_blocker("main", None, false), None, "no base set: the integrate tool decides");
        assert!(checkout_blocker("feature", Some("develop"), false).is_some());
        assert!(checkout_blocker("develop", Some("develop"), true).is_some());
    }

    #[test]
    fn a_failed_spawn_is_not_retried_until_the_card_leaves_the_inbox() {
        let mut failed: HashSet<i64> = [7, 8].into();
        forget_moved(&mut failed, [7, 9].into_iter());
        assert_eq!(failed, [7].into(), "8 left the inbox");
        let held = Candidate { held: failed.contains(&7), ..cand(7, true, 1) };
        assert_eq!(next_card(&[held, cand(9, false, 2)]), Some(9));
    }

    #[test]
    fn only_integratable_ready_cards_hold_things_back() {
        let card = |id, lane: &str, branch: Option<&str>| Card { id, lane: lane.into(), branch: branch.map(Into::into), ..Card::default() };
        let cards = [card(1, "ready", Some("b")), card(2, "ready", None), card(3, "building", Some("b"))];
        assert!(ready_waiting(&cards, |_| false));
        assert!(!ready_waiting(&cards, |id| id == 1), "blocked by an open dependency");
        assert!(!ready_waiting(&cards[1..], |_| false), "no branch, nothing to merge");
    }

    #[test]
    fn a_restart_applies_only_what_the_build_contained() {
        let mut landed = vec![1, 2, 3];
        drain_built(&mut landed, 2);
        assert_eq!(landed, vec![3], "the card that landed during the announce waits for the next build");
        drain_built(&mut landed, 9);
        assert_eq!(landed, Vec::<i32>::new());
    }

    #[test]
    fn a_build_is_stale_when_a_card_landed_during_it() {
        assert!(build_covers(2, 2));
        assert!(!build_covers(3, 2));
    }

    #[test]
    fn low_disk_is_under_the_configured_minimum() {
        let min = FREE_MARGIN_BYTES + WORKER_COST_BYTES;
        assert!(!disk_ok(min - 1, min));
        assert!(disk_ok(min, min));
        let d = moe_tmp::TempPath::new("moe-minfree", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        assert_eq!(min_free_bytes(&d), min, "default: the worker cost plus 2 GB");
        std::fs::write(d.join(".moe/worktree.toml"), "min_free_gb = 9\n").unwrap();
        assert_eq!(min_free_bytes(&d), 9 << 30);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn integrate_waits_for_room_and_for_growth_after_enospc() {
        let (min, gb) = (5 << 30, 1u64 << 30);
        assert!(integrate_waits(Some(4 * gb), min, None), "below the minimum");
        assert!(!integrate_waits(Some(6 * gb), min, None));
        assert!(integrate_waits(Some(6 * gb), min, Some(6 * gb)), "above the minimum but ENOSPC at the same free space: no loop");
        assert!(!integrate_waits(Some(7 * gb), min, Some(6 * gb)), "space grew: retry");
        assert!(!integrate_waits(None, min, Some(6 * gb)), "unreadable free space never blocks");
    }

    #[test]
    fn the_snapshot_decides_the_checkout_blocker_like_the_inputs_do() {
        let probe = |head: &str, base: Option<&str>, dirty| ProjectProbe { head: head.into(), base: base.map(Into::into), dirty, ..ProjectProbe::default() };
        assert_eq!(probe("develop", Some("develop"), false).blocker(), None);
        assert_eq!(probe("feature", Some("develop"), false).blocker(), checkout_blocker("feature", Some("develop"), false));
        assert!(probe("develop", Some("develop"), true).blocker().is_some());
        assert_eq!(probe("", None, false).blocker(), None, "no base set: the integrate tool decides");
    }

    #[test]
    fn a_missing_or_unchecked_probe_still_counts_as_pending() {
        assert!(ProjectProbe::clean_or_unknown(None), "no tick yet");
        let unchecked = ProjectProbe { base: Some("develop".into()), ..ProjectProbe::default() };
        assert!(unchecked.blocker().is_some() && ProjectProbe::clean_or_unknown(Some(&unchecked)), "taken with no ready card");
        let dirty = ProjectProbe { checked: true, head: "develop".into(), base: Some("develop".into()), dirty: true, ..ProjectProbe::default() };
        assert!(!ProjectProbe::clean_or_unknown(Some(&dirty)), "a checked dirty checkout is a real blocker");
        let clean = ProjectProbe { dirty: false, ..dirty };
        assert!(ProjectProbe::clean_or_unknown(Some(&clean)));
    }

    #[test]
    fn a_project_without_ready_cards_costs_no_git() {
        let dir = std::env::temp_dir().join("moe-no-such-project-243");
        let probe = ProjectProbe::gather(&ProbeRequest { project: dir, base: Some("develop".into()), has_ready: false });
        assert!(!probe.checked && probe.head.is_empty() && !probe.dirty);
    }

    #[test]
    fn an_unreadable_checkout_with_a_ready_card_blocks_the_integrate() {
        let dir = std::env::temp_dir().join("moe-no-such-project-243");
        let probe = ProjectProbe::gather(&ProbeRequest { project: dir, base: Some("develop".into()), has_ready: true });
        assert!(probe.blocker().is_some());
    }

    #[test]
    fn the_moe_project_is_the_one_with_crates_moe_and_bundle_sh() {
        let d = moe_tmp::TempPath::new("moe-selfupdate", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("crates/moe")).unwrap();
        assert!(!is_moe_project(&d));
        std::fs::write(d.join("bundle.sh"), "").unwrap();
        assert!(is_moe_project(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}
