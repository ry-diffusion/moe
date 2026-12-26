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

/// A document `FigCraft` has open, or the project's file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignDoc {
    pub id: String,
    pub name: String,
    /// The one in front.
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesignPage {
    pub id: i64,
    pub name: String,
    pub frames: Vec<DesignPageFrame>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesignPageFrame {
    pub id: i64,
    pub name: String,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignReply {
    pub author: String,
    pub text: String,
    /// Unix seconds, 0 when unknown.
    pub created: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesignComment {
    pub id: i64,
    pub author: String,
    pub text: String,
    /// Unix seconds, 0 when unknown.
    pub created: i64,
    pub resolved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<i64>,
    /// Where its pin is, in the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<DesignReply>,
}

/// `GetDesign`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Design {
    pub docs: Vec<DesignDoc>,
    /// The one the rest is about.
    pub doc: String,
    /// Changes when the document does: a picture is asked again only then.
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_page: Option<i64>,
    pub pages: Vec<DesignPage>,
    pub comments: Vec<DesignComment>,
    /// The app is running: layers, comments and the prototype need it.
    pub live: bool,
}

/// `RenderDesign`: a PNG.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesignImage {
    /// Standard base64.
    pub data: String,
    /// Smaller than the one asked for when the picture did not fit in one answer.
    pub scale: f32,
}

/// The box of a layer, in the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesignLayer {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// `GetDesignLayers`: a parent before its children, back to front.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesignLayers {
    pub layers: Vec<DesignLayer>,
    pub truncated: bool,
}

/// What `AddDesignComment`, `ReplyDesignComment` and `ResolveDesignComment` answer: the comments after it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesignComments {
    pub comments: Vec<DesignComment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginColor {
    Accent,
    Red,
    Amber,
    Green,
    Muted,
    /// A colour from a newer daemon.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginButtonStyle {
    Primary,
    #[default]
    Secondary,
    Danger,
    Ghost,
    /// A style from a newer daemon.
    #[serde(other)]
    Unknown,
}

/// `action` goes back in `RunPluginAction`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginButton {
    pub label: String,
    pub action: String,
    #[serde(default)]
    pub style: PluginButtonStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginChip {
    pub label: String,
    pub on: bool,
    pub action: String,
}

/// A number with its label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginStat {
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<PluginColor>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginNotice {
    pub text: String,
    pub buttons: Vec<PluginButton>,
}

/// What a plugin shows by the composer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBand {
    pub plugin: String,
    pub id: String,
    pub chips: Vec<PluginChip>,
    pub buttons: Vec<PluginButton>,
    pub metrics: Vec<PluginStat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<PluginNotice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginItem {
    pub text: String,
    pub color: PluginColor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
}

/// A plugin's section of the sidebar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginPanel {
    pub plugin: String,
    pub id: String,
    pub title: String,
    pub items: Vec<PluginItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginBadge {
    pub text: String,
    pub color: PluginColor,
}

/// A plugin's screen, as a list names it; `GetPluginView` has what is in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginViewInfo {
    pub plugin: String,
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<PluginBadge>,
}

/// `GetPluginUi`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginUi {
    /// Changes when any of it does.
    pub revision: u64,
    pub bands: Vec<PluginBand>,
    pub panels: Vec<PluginPanel>,
    pub views: Vec<PluginViewInfo>,
    /// The plugins at work now.
    pub busy: Vec<String>,
    /// The icon each one says it has, by its name. Additive in v1 (card MOE-1287).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub icons: std::collections::BTreeMap<String, String>,
    /// The band the session's own agent draws: the tree it sent, as JSON text. `PressAgentBand` presses its buttons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_band: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginRow {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<PluginBadge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dot: Option<PluginColor>,
    #[serde(default)]
    pub selected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<PluginButton>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginFact {
    pub key: String,
    pub value: String,
    pub mono: bool,
}

/// A piece of a plugin's screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum PluginBlock {
    Chips(Vec<PluginChip>),
    Banner {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        color: PluginColor,
        buttons: Vec<PluginButton>,
    },
    Stats(Vec<PluginStat>),
    Actions(Vec<PluginButton>),
    Rows(Vec<PluginRow>),
    Facts(Vec<PluginFact>),
    Code {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        text: String,
    },
    Text(String),
    Empty {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<String>,
        actions: Vec<PluginButton>,
    },
    /// A piece from a newer daemon.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
    pub blocks: Vec<PluginBlock>,
}

/// `GetPluginView`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginView {
    pub info: PluginViewInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    pub header_actions: Vec<PluginButton>,
    pub sections: Vec<PluginSection>,
    /// It has more than fits in one answer.
    pub truncated: bool,
}

/// What a plugin asks of the window where its button was pressed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum PluginEffect {
    Copy { text: String },
    /// A page or a file, that the plugin's permissions let it open.
    Open { target: String },
    ShowView { plugin: String, id: String },
    /// An effect from a newer daemon.
    #[serde(other)]
    Unknown,
}

/// `RunPluginAction`: the plugin ended its work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginActed {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<PluginEffect>,
}

/// The conversation beside a session's, when it has one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideChat {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}
