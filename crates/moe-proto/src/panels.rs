//! What the side panels of a client read and write (card MOE-1105): the shapes of the commands of stage 6 of the Rune app. Additive in v1.

use serde::{Deserialize, Serialize};

/// A Terminal tab of a session: the Host's, so every client and the current app see the same ones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermTabView {
    pub tab: String,
    /// The one the shell gave itself, else the one it was opened with.
    pub title: String,
    pub cwd: String,
    /// False once the shell ended.
    pub running: bool,
    /// The session's agent opened it.
    pub by_agent: bool,
    /// The task it only follows: the tab closes by itself after the task ends, unless somebody typed in it or has it on screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

/// `ListTermTabs`, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermTabs {
    pub tabs: Vec<TermTabView>,
}

/// Neighbouring cells of a row that look the same. A colour is `0xRRGGBB`; none is the theme's own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermRun {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    /// Text and background change places.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inverse: bool,
}

/// `ReadTerm`: the visible screen of a tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermScreen {
    pub tab: String,
    pub title: String,
    pub running: bool,
    /// The next `ReadTerm` sends it back as `since`.
    pub revision: u64,
    /// One list of runs per row; `None`: nothing changed since `since`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Vec<TermRun>>>,
    /// Row and column.
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
    /// The program asked for the application form of the arrow keys.
    pub app_cursor: bool,
}

/// A task `RunTask` can run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTask {
    pub name: String,
    pub cmd: String,
    pub kind: moe_core::tasks::Kind,
    /// The machine it asks for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// It runs only with `RunTask.approved`.
    pub confirm: bool,
}

/// `ListProjectTasks`: the project's own tasks, then Moe's defaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTasksReply {
    pub tasks: Vec<ProjectTask>,
    /// The project's `.moe/tasks.toml` as it is; empty when there is none.
    pub text: String,
    /// What is wrong with that file, when it does not parse: then only the defaults are listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `RunTask`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskStarted {
    /// Its id in `ListTasks`, `ReadTaskOutput`, `CancelTask` and `OpenTaskTerminal`.
    pub task: String,
}

/// One changed file of `GetChanges`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    /// From the top folder of the checkout.
    pub path: String,
    pub added: u64,
    pub removed: u64,
    pub staged: bool,
    /// Git does not follow it yet.
    pub untracked: bool,
}

/// `GetChanges`: what the session's checkout has that is not committed, and where its branch stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    /// Empty: no branch is checked out, so there is nothing to push.
    pub branch: String,
    /// A commit here needs `CommitChanges.confirm` with this branch.
    pub on_base: bool,
    pub has_upstream: bool,
    pub ahead: u64,
    pub behind: u64,
    /// The site of the repository takes pull requests (GitHub) or merge requests (GitLab): `github`, `gitlab`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    pub files: Vec<ChangedFile>,
    /// There are more files than these.
    pub truncated: bool,
    /// `GetBlastRadius` is on in the settings.
    pub blast_radius: bool,
}

/// `GetFileDiff`: the changes of one file against the last commit, as `git diff` writes them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    pub text: String,
    /// The diff is longer: this is only its start.
    pub truncated: bool,
}

/// A comment on one line of a diff, for `ReviewChanges`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineComment {
    pub path: String,
    /// Its number in the new file, or in the old one when `removed`.
    pub line: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
    /// The line itself, without the diff's sign.
    pub text: String,
    pub comment: String,
}

/// `GetPullRequestPage`: where the client opens the pull request, already filled with the branches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestPage {
    pub url: String,
}

/// `GetBlastRadius`, as `moe-core` works it out for the current app too.
pub type BlastRadius = moe_core::blast_radius::BlastReport;

/// Who a row of the task manager is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnerKind {
    /// The app itself.
    Moe,
    /// Its short work: builds, gates, programs of plugins.
    Jobs,
    Session,
    /// The shell of a Terminal tab.
    Terminal,
    Figcraft,
    /// An agent no session claims any more.
    Stray,
    /// A kind from a newer daemon.
    #[serde(other)]
    Unknown,
}

/// One process of an owner, parents before their children.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProcessUse {
    pub pid: u32,
    /// How deep it is under the owner's first process.
    pub depth: u32,
    /// `EndProcess` takes it back with the pid.
    pub name: String,
    /// What it is, in a few words.
    pub label: String,
    /// Percent of one core: more than 100 is more than one.
    pub cpu: f32,
    /// Bytes.
    pub mem: u64,
    pub can_end: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnerUse {
    pub kind: OwnerKind,
    /// The session's title, or the tab's; empty where `kind` says it all.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    /// The project of the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub cpu: f32,
    pub mem: u64,
    pub processes: Vec<ProcessUse>,
}

/// A worker's checkout on disk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeInfo {
    pub card: i64,
    pub code: String,
    pub project: String,
    pub branch: String,
    /// The card is done: only then `RemoveWorktree` takes it.
    pub done: bool,
}

/// `GetMachineUse`: what Moe and its agents cost the host's computer now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineUse {
    pub owners: Vec<OwnerUse>,
    pub worktrees: Vec<WorktreeInfo>,
}

/// The size of a worker's checkout, as its files say (copies that share blocks count whole).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeSize {
    pub card: i64,
    pub bytes: u64,
}

/// A folder of compiled files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildSize {
    pub dir: String,
    pub project: String,
    /// The worker's card, when the folder is of its checkout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<i64>,
    /// `project`, `integrate`, `worktree` or `shared`.
    pub kind: String,
    pub occupied: u64,
    /// What deleting it gives back: blocks no other of these folders holds.
    pub freed: u64,
}

/// `MeasureDisk`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskSizes {
    pub worktrees: Vec<WorktreeSize>,
    pub builds: Vec<BuildSize>,
    /// What the builds take together, each block once.
    pub builds_total: u64,
}

/// `EndProcess`: how many ended, of the process and everything below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessEnded {
    pub ended: usize,
    pub of: usize,
}
