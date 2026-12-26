//! State of the orchestra's long-lived jobs: Autopilot, the consequences gate and the council
//! (card #449). The host owns it; the behaviour that reads it still lives in the shell until
//! card #354 moves `orchestra/*` here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{base_branch, git};

/// What the orchestrator was last told about a held card: when, and the reason plus diff revision it was about.
pub struct Held {
    pub at: Instant,
    pub sig: String,
}

#[derive(Default)]
pub struct Autopilot {
    pub ticking: bool,
    /// A tick was asked for while one was in flight: run another once it settles.
    pub rerun: bool,
    pub queued: bool,
    /// Last reason a project was skipped, so the log says it once.
    pub last_skip: std::collections::HashMap<String, String>,
    pub disk_low: bool,
    /// By project, the cards that held every worker slot while they only waited for the user, when the orchestrator was last told (card MOE-1328).
    pub stuck_told: HashMap<String, Vec<i64>>,
    /// Workers this tick has started so far, by machine: the tick's cards do not show them yet, and the machine's limit counts them (card MOE-1175).
    pub spawned_in_tick: HashMap<String, i64>,
    /// Projects this tick held back because their machine was full, by machine (card MOE-1175).
    pub held_in_tick: HashMap<String, usize>,
    /// Cards the last tick would start if there were room: what "waiting" means on the page of the machines (card MOE-1233).
    pub startable: HashSet<i64>,
    /// Free bytes at the last integrate that hit ENOSPC: it is retried only once free space has grown.
    pub nospace_free: Option<u64>,
    pub briefless_told: HashSet<i64>,
    pub held_told: HashSet<i64>,
    /// Ready cards held for the orchestrator to read their diff, with when it was last told (card #618).
    pub read_held: HashMap<i64, Held>,
    /// Ready cards waiting for another one to integrate with, since when (card #979).
    pub join_wait: HashMap<i64, std::time::Instant>,
    /// Cards whose worker could not start (worktree failed): not retried until they leave the inbox.
    pub spawn_failed: HashSet<i64>,
    /// Cards that landed (id, title, in the Moe project) since the last batch toast.
    pub landed: Vec<(i64, String, bool)>,
    pub bundling: bool,
    /// bundle.sh succeeded for this many landed cards.
    pub built: Option<usize>,
    pub restart_at: Option<Instant>,
    pub postponed_until: Option<Instant>,
    pub last_input: Option<Instant>,
    /// What only the window knows about being quiet, posted by the shell (card #533). A Host with no window: nothing typed, no popup.
    pub window: WindowQuiet,
    /// How the Host builds and how long it announces; `None`: the real ones (bundle.sh, `ANNOUNCE`). A test passes its own, so no
    /// test runs `bundle.sh` or waits 30 s (card #533).
    pub hooks: Option<RestartHooks>,
    /// What the last tick read off the main thread, per project.
    pub probes: std::collections::HashMap<PathBuf, ProjectProbe>,
    /// Free bytes of Moe's data volume at the last tick, with the moment it was read.
    pub data_free: Option<(Option<u64>, Instant)>,
    pub probed_at: Option<Instant>,
}

/// The part of [`super::autopilot::Quiet`] only the window can answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowQuiet {
    pub typed_text: bool,
    pub popup_open: bool,
}

/// How the Host builds and how long it announces a restart.
#[derive(Clone)]
pub struct RestartHooks {
    /// Runs the build in a project; `Err` carries the reason.
    pub bundle: std::sync::Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>,
    pub announce: Duration,
}

/// How old a tick's reading may be for MCP tools to reuse it instead of reading again.
pub const PROBE_MAX_AGE: Duration = Duration::from_secs(30);

impl Autopilot {
    /// The branch checked out in `project`, if the last tick read it recently (a tick reads it only when a card is ready).
    pub fn recent_head(&self, project: &Path) -> Option<String> {
        let fresh = self.probed_at.is_some_and(|t| t.elapsed() < PROBE_MAX_AGE);
        self.probes.get(project).filter(|p| fresh && p.checked && !p.head.is_empty()).map(|p| p.head.clone())
    }

    /// Free bytes of Moe's data volume, if the last tick read it recently. `None`: read it again.
    pub fn recent_data_free(&self) -> Option<u64> {
        self.data_free.filter(|(_, t)| t.elapsed() < PROBE_MAX_AGE).and_then(|(f, _)| f)
    }
}


#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectProbe {
    pub base: Option<String>,
    /// The checked-out branch ("" when unreadable or detached).
    pub head: String,
    pub dirty: bool,
    /// Whether `head` and `dirty` were read (git runs only when a card was ready).
    pub checked: bool,
    /// Free bytes an integrate can count on: the smaller of the checkout's volume and the private integrate target's (ADR 0041).
    pub free: Option<u64>,
    pub min_free: u64,
    /// `min_free` plus a cold-build allowance while the private integrate target does not exist yet (ADR 0041).
    pub integrate_min_free: u64,
    /// `integrate_batch` of the project (card #971), read with the checkout; 0 or 1: cards integrate one at a time.
    pub batch: usize,
}


#[derive(Default)]
pub struct Consequences {
    /// Model calls running (they hold a slot).
    pub inflight: HashSet<(i64, &'static str)>,
    /// The diff revision each ready card's last background check resolved (none until a check ran).
    /// Integrate re-verifies base and head, so an older entry is safe: it is rejected as stale.
    pub resolved: HashMap<i64, DiffRevision>,
    /// Cheap background checks running (no slot).
    pub checking: HashSet<(i64, &'static str)>,
    /// When each card's check last ran, to throttle git rechecks of ready cards.
    pub checked: HashMap<(i64, &'static str), Instant>,
    /// Revisions whose model call failed: held until a user retry or app restart.
    pub failed: HashSet<(i64, String)>,
    /// Cards already announced to the orchestrator as proceeding without a report.
    pub told: HashSet<(i64, &'static str)>,
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRevision {
    pub base: String,
    pub head: String,
}

impl DiffRevision {
    pub fn resolve(project: &Path, branch: &str) -> Option<Self> {
        Self::for_branches(project, &base_branch(project)?, branch)
    }

    pub fn for_branches(project: &Path, base: &str, branch: &str) -> Option<Self> {
        let resolve = |name: &str| git(project, &["rev-parse", "--verify", &format!("refs/heads/{name}^{{commit}}")]).ok();
        Some(Self { base: resolve(base)?, head: resolve(branch)? })
    }

    pub fn key(&self) -> String {
        moe_core::consequences::diff_rev(&format!("{}:{}", self.base, self.head))
    }
}


#[derive(Default)]
pub struct Council {
    /// Questions already sent to a council (card, question): a worker repeating itself is not re-asked.
    pub asked: HashSet<(i64, String)>,
    pub inflight: usize,
    /// When a member last came back with the plan's usage limit: no council runs before it (unix seconds).
    pub limit_until: Option<i64>,
    /// Cards left in `needs_you` only because of that limit: reset moment and the lease epoch they were left at.
    pub limited: std::collections::BTreeMap<i64, (i64, i64)>,
}

