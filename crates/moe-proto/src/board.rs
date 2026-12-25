//! What the board commands of stage 5 of the Rune app carry (card #1125).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A frame of a design document, as MCP `board_link_design` names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignRef {
    pub doc: String,
    pub frame: i64,
}

/// One line of a card's log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardLogEntry {
    /// Unix seconds.
    pub at: i64,
    /// `move`, `note`, `decision`, `gate`, `brief`, ...
    pub kind: String,
    pub text: String,
}

/// `GetCardLog`, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardLog {
    pub card: i64,
    pub entries: Vec<CardLogEntry>,
}

/// A frame of an open design document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignFrame {
    pub doc: String,
    pub page: String,
    pub frame: i64,
    pub name: String,
}

/// `ListDesignFrames`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignFrames {
    pub frames: Vec<DesignFrame>,
}

/// A watched pull request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatcherView {
    pub id: String,
    /// `owner/repo#7`.
    pub target: String,
    pub triggers: Vec<String>,
    /// `watching`, `fired`, `paused` or `ended`.
    pub state: String,
    /// Who hears of it: `session` or `board`.
    pub owner: String,
    /// Unix seconds.
    pub last_event: i64,
}

/// `ListWatchers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watchers {
    pub watchers: Vec<WatcherView>,
}

/// The engine and model of a role; `None` follows the default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamPick {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// `GetBoardSettings`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardSettings {
    /// The branch the work starts from and merges into; `None` until someone chooses it.
    pub base: Option<String>,
    /// The start queue is on.
    pub queue: bool,
    pub worker_limit: u32,
    /// The limit of the machine the project runs on (it was one number over every project before MOE-1175); 0 is no limit.
    pub global_worker_limit: u32,
    pub autopilot: bool,
    /// The consequences gate, for every project.
    pub gate: bool,
    pub fsd: bool,
    /// What the project chose, by role: `orchestrator`, `worker`, `reviewer`. A role that follows the default has an empty pick.
    pub team: BTreeMap<String, TeamPick>,
    /// The same, by council role.
    pub council: BTreeMap<String, TeamPick>,
}

/// Where a card is after `StartCard` or `QueueCard`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartState {
    /// It has a worker.
    Started,
    /// It has a place in line.
    Queued,
    /// The consequences gate holds it until someone accepts them.
    Held,
    /// A state from a newer daemon.
    #[serde(other)]
    Unknown,
}

/// `StartCard` and `QueueCard`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardStart {
    pub card: i64,
    pub state: StartState,
    /// The worker's session, when it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// 1 starts first. A card that waits for another one has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<u32>,
    pub message: String,
}

/// One decision of the council.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CouncilDecisionView {
    /// What `CouncilOverturn` takes.
    pub id: i64,
    /// The card it was about; `None` for a question of the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<i64>,
    /// Unix seconds.
    pub at: i64,
    pub question: String,
    pub choice: String,
    /// What each member said.
    pub record: String,
    pub overturned: bool,
}

/// `ListCouncilDecisions`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CouncilDecisions {
    pub decisions: Vec<CouncilDecisionView>,
}

/// `GetProjectRules`: the file as it is; empty when the project has none and Moe guesses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRules {
    pub text: String,
}

/// One architecture decision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdrInfo {
    pub number: u32,
    pub title: String,
    pub status: String,
}

/// `ListAdrs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adrs {
    pub adrs: Vec<AdrInfo>,
}

/// Which sessions of the project `MigrateSessions` moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrateScope {
    All,
    /// The workers with work to finish.
    Workers,
    Orchestrator,
}

/// `MigrateSessions`: the sessions that are moving, by `session_id`. Empty when only the choice for new workers changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Migrating {
    pub sessions: Vec<String>,
}

/// What the user chose about a project's board on GitHub (ADR 0146).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubBoard {
    pub on: bool,
    /// `owner/repo`.
    pub repo: String,
    /// The number of the GitHub Project, one of the repository's owner. `None`: Moe creates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    /// The GitHub logins whose changes there count. The repository's owner always does.
    #[serde(default)]
    pub people: Vec<String>,
}

/// `GetGithubBoard`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubStatus {
    pub board: GithubBoard,
    /// When a round last ended well, Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_at: Option<i64>,
    /// Why the last round did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// `PreviewGithubBoard`: one line for each thing, none of it done.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubPreview {
    /// From Moe to GitHub.
    pub out: Vec<String>,
    /// From GitHub to Moe.
    pub back: Vec<String>,
    /// What stays where it is, and why: private data, a person who is not on the list, a card with a worker.
    pub held: Vec<String>,
}

/// The workers of one machine, over every project that runs on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineWorkers {
    /// Its name in the user's list; `local` is the host's own computer.
    pub machine: String,
    /// Workers at once; 0 is no limit.
    pub limit: u32,
    /// Workers building now.
    pub running: u32,
    /// The tasks that run there, and then the ones that wait for it. Not told of the host's own computer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<MachineTask>,
}

/// A task on a machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineTask {
    /// Its name, with the code of its card.
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
}

/// `ListMachineWorkers`: the host's own computer first, then the listed machines by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineWorkersList {
    pub machines: Vec<MachineWorkers>,
}
