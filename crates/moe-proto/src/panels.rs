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
