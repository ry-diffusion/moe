//! The one way a command that changes something leaves this window (ADR 0138 item 6): what it changes on screen at once, what takes it back,
//! and what is said about it. The [`model`](crate::model) keeps what is on its way as a layer over what the Host confirmed, so a refusal takes
//! the change back by dropping the layer. A new write is an arm in each function here and its two messages.

use moe_proto::{Command, LayoutOp, ProjectsReply, ProtoError, SessionInfo};

use crate::model::Patience;

/// A command that left and was not answered yet.
#[derive(Debug)]
pub struct Pending {
    pub(crate) id: u64,
    pub command: Command,
    pub(crate) undo: Option<Command>,
    pub(crate) since: f64,
    pub patience: Patience,
}

/// Something the person is told about a write.
#[derive(Debug)]
pub struct Notice {
    pub id: u64,
    /// The write it is about, for its messages ([`what`]).
    pub what: &'static str,
    pub end: End,
    /// When it leaves by itself. `None`: only when it is closed.
    pub(crate) until: Option<f64>,
}

#[derive(Debug)]
pub enum End {
    /// It was done, and this takes it back.
    Done {
        undo: Command,
    },
    Refused(ProtoError),
    /// There was no connection, so it never left.
    NotSent,
    /// The connection fell before the answer: it may have been done or not. It is never sent again by itself.
    Unknown,
}

/// The name of its messages: `<name>-done` and `<name>-failed`.
pub fn what(cmd: &Command) -> &'static str {
    match cmd {
        Command::MoveSession { .. } => "write-move-session",
        Command::EditSidebar {
            edit: LayoutOp::MoveProject { .. },
        } => "write-move-project",
        Command::EditSidebar { .. } => "write-fold",
        Command::SetGithubBoard { .. } => "write-github",
        _ => "write-other",
    }
}

/// Every name [`what`] gives.
pub const WHATS: &[&str] = &[
    "write-move-session",
    "write-move-project",
    "write-fold",
    "write-github",
    "write-other",
];

/// Does to the lists what the Host will do. True when something changed.
pub fn apply(cmd: &Command, projects: &mut ProjectsReply, sessions: &mut Vec<SessionInfo>) -> bool {
    match cmd {
        Command::EditSidebar { edit } => {
            let layout = projects.layout.get_or_insert_default();
            edit.apply_among(layout, &projects.projects)
        }
        Command::MoveSession { session_id, before } => {
            let Some(from) = position(sessions, session_id) else {
                return false;
            };
            let moved = sessions.remove(from);
            let to = position(sessions, before).unwrap_or(sessions.len());
            sessions.insert(to, moved);
            from != to
        }
        _ => false,
    }
}

/// What takes it back, from the lists as they are before it. `None` for what the person undoes by doing it again.
pub fn undo(cmd: &Command, projects: &ProjectsReply, sessions: &[SessionInfo]) -> Option<Command> {
    match cmd {
        Command::EditSidebar {
            edit: LayoutOp::MoveProject { project, .. },
        } => {
            let layout = projects.layout.clone().unwrap_or_default();
            let sections = layout.sections(&projects.projects);
            let home = sections.iter().find(|s| s.projects.contains(project))?;
            let at = home.projects.iter().position(|p| p == project)?;
            Some(Command::EditSidebar {
                edit: LayoutOp::MoveProject {
                    project: project.clone(),
                    to: home.slot,
                    before: home.projects.get(at + 1).cloned(),
                },
            })
        }
        Command::MoveSession { session_id, .. } => {
            let next = sessions.get(position(sessions, session_id)? + 1);
            Some(Command::MoveSession {
                session_id: session_id.clone(),
                before: next.map(|s| s.session_id.clone()).unwrap_or_default(),
            })
        }
        _ => None,
    }
}

/// The key of the row it is about, which shows that it is on its way.
pub fn row(cmd: &Command) -> Option<String> {
    match cmd {
        Command::EditSidebar { edit } => edit.project().map(crate::tree::project_key),
        Command::MoveSession { session_id, .. } => Some(crate::tree::session_key(session_id)),
        _ => None,
    }
}

fn position(sessions: &[SessionInfo], id: &str) -> Option<usize> {
    sessions.iter().position(|s| s.session_id == id)
}
