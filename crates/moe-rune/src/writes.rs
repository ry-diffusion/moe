//! The one way a command that changes something leaves this window (ADR 0138 item 6): what it changes on screen at once, what takes it back,
//! and what is said about it. The [`model`](crate::model) keeps what is on its way as a layer over what the Host confirmed, so a refusal takes
//! the change back by dropping the layer. A new write is an arm in each function here and its two messages.

use moe_proto::{Command, LayoutOp, ProjectsReply, ProtoError, SessionInfo};

use crate::model::Patience;
use crate::tree::archived;

/// A command that left and was not answered yet.
#[derive(Debug)]
pub struct Pending {
    pub(crate) id: u64,
    pub command: Command,
    /// The name of its messages ([`what`]), taken when it left.
    pub what: &'static str,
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
    /// It was done, and this takes it back, when something does.
    Done {
        undo: Option<Command>,
    },
    Refused(ProtoError),
    /// There was no connection, so it never left.
    NotSent,
    /// The connection fell before the answer: it may have been done or not. It is never sent again by itself.
    Unknown,
}

const UNARCHIVE: &str = "write-unarchive";

/// The name of its messages: `<name>-done`, `<name>-failed` and `<name>-doing`. `sessions` are the ones from before it: the same command
/// archives and brings back.
pub fn what(cmd: &Command, sessions: &[SessionInfo]) -> &'static str {
    match cmd {
        Command::NewSession { .. } => "write-new",
        Command::ForkSession { .. } => "write-fork",
        Command::ExportSession { .. } => "write-copy",
        Command::RenameSession { .. } => "write-rename",
        Command::Archive { .. } => {
            let ids = about(cmd);
            let mut these = sessions.iter().filter(|s| ids.contains(&s.session_id));
            // As the Host decides it: the ones that are left out go, and they come back only when all of them are out.
            if these.all(archived) {
                UNARCHIVE
            } else {
                "write-archive"
            }
        }
        Command::DeleteSessions { .. } => "write-delete",
        Command::PromoteOrchestrator { .. } => "write-promote",
        Command::Stop { .. } => "write-stop",
        Command::OpenFolder { .. } => "write-open-folder",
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
    "write-new",
    "write-fork",
    "write-copy",
    "write-rename",
    "write-archive",
    UNARCHIVE,
    "write-delete",
    "write-promote",
    "write-stop",
    "write-open-folder",
    "write-move-session",
    "write-move-project",
    "write-fold",
    "write-github",
    "write-other",
];

/// The sessions it names.
pub fn about(cmd: &Command) -> Vec<String> {
    match cmd {
        Command::Archive {
            session_id,
            session_ids,
        } => std::iter::once(session_id)
            .chain(session_ids)
            .cloned()
            .collect(),
        Command::DeleteSessions { session_ids } => session_ids.clone(),
        Command::MoveSession { session_id, .. }
        | Command::ForkSession { session_id }
        | Command::ExportSession { session_id }
        | Command::RenameSession { session_id, .. }
        | Command::PromoteOrchestrator { session_id, .. }
        | Command::Stop { session_id, .. }
        | Command::OpenFolder { session_id, .. } => vec![session_id.clone()],
        _ => Vec::new(),
    }
}

/// Whether the person is told that it was done, though nothing takes it back: what is on screen does not show it.
pub fn is_told(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::ExportSession { .. }
            | Command::DeleteSessions { .. }
            | Command::PromoteOrchestrator { .. }
            | Command::Stop { .. }
    )
}

/// Whether nothing was changed by it when its answer is lost, so there is nothing to look for in the lists.
pub fn leaves_no_trace(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::ExportSession { .. } | Command::OpenFolder { .. }
    )
}

/// Does to the lists what the Host will do, and doing it twice is the same as once: the Host may say it before it answers. `what` is the one
/// from when it left. True when something changed.
pub fn apply(
    cmd: &Command,
    what: &str,
    projects: &mut ProjectsReply,
    sessions: &mut Vec<SessionInfo>,
) -> bool {
    match cmd {
        Command::RenameSession { session_id, title } => {
            let session = position(sessions, session_id).map(|at| &mut sessions[at]);
            session.is_some_and(|s| std::mem::replace(&mut s.title, title.clone()) != *title)
        }
        Command::Archive { .. } => {
            let (ids, to) = (about(cmd), what != UNARCHIVE);
            let mut changed = false;
            for s in sessions.iter_mut().filter(|s| ids.contains(&s.session_id)) {
                changed |= archived(s) != to;
                s.place.get_or_insert_default().archived = to;
            }
            changed
        }
        Command::DeleteSessions { session_ids } => {
            let before = sessions.len();
            sessions.retain(|s| !session_ids.contains(&s.session_id));
            sessions.len() != before
        }
        Command::PromoteOrchestrator {
            session_id,
            replace,
        } => {
            let Some(at) = position(sessions, session_id) else {
                return false;
            };
            if let Some(old) = orchestrator(&sessions[at], sessions).filter(|_| *replace) {
                let old = position(sessions, &old.session_id.clone()).unwrap_or(at);
                sessions[old].place.get_or_insert_default().archived = true;
            }
            let role = &mut sessions[at].place.get_or_insert_default().role;
            std::mem::replace(role, ORCHESTRATOR.into()) != ORCHESTRATOR
        }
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
        Command::RenameSession { session_id, .. } => Some(Command::RenameSession {
            session_id: session_id.clone(),
            title: sessions[position(sessions, session_id)?].title.clone(),
        }),
        // Only the ones it changes: the others were already as it leaves them.
        // shortcut: the command turns over what it finds, so it is wrong when somebody else changed all of them within the few seconds the
        // notice is there. A command that says which way ends this.
        Command::Archive { .. } => {
            let (ids, back) = (about(cmd), what(cmd, sessions) == UNARCHIVE);
            let these = sessions.iter().filter(|s| ids.contains(&s.session_id));
            let changed = these.filter(|s| archived(s) == back);
            archive(changed.map(|s| s.session_id.clone()).collect())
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

/// Whether it is about the row with this key, which then shows that it is on its way.
pub fn is_about(cmd: &Command, row: &str) -> bool {
    match cmd {
        Command::EditSidebar { edit } => {
            let key = edit.project().map(crate::tree::project_key);
            key.as_deref() == Some(row)
        }
        Command::NewSession { cwd, .. } => crate::tree::project_key(cwd) == row,
        _ => {
            let id = row.strip_prefix(crate::tree::SESSION);
            id.is_some_and(|id| about(cmd).iter().any(|a| a == id))
        }
    }
}

/// Archives these, or brings them back when all of them are archived. The Host looks for every id there is, so the first one goes in the
/// field of its own, never empty.
pub fn archive(ids: Vec<String>) -> Option<Command> {
    let mut ids = ids.into_iter();
    Some(Command::Archive {
        session_id: ids.next()?,
        session_ids: ids.collect(),
    })
}

const ORCHESTRATOR: &str = "coordinator";

/// The orchestrator that the project of this session has already, as the Host looks for it.
pub fn orchestrator<'a>(of: &SessionInfo, all: &'a [SessionInfo]) -> Option<&'a SessionInfo> {
    all.iter().find(|s| {
        let role = s.place.as_ref().is_some_and(|p| p.role == ORCHESTRATOR);
        role && s.cwd == of.cwd && !archived(s) && s.session_id != of.session_id
    })
}

fn position(sessions: &[SessionInfo], id: &str) -> Option<usize> {
    sessions.iter().position(|s| s.session_id == id)
}
