//! The session, project and notice commands of stage 2 of the Rune app (card #1124): what a client could not ask the Host before.
//!
//! One path for the window's process and the daemon: `serve_hub` hands these to [`Host::serve_client_command`], never to the shell. Each
//! ends in the function the current app ends in (`rename_session`, `add_project`, `LayoutOp::apply`, ...), so nothing here is a second
//! rule; what is new is the answer: done, or a typed refusal with a [`Reason`] a screen can put in its own words. Who may send which
//! command is the daemon's `policy` (ADR 0064).

use std::path::{Path, PathBuf};

use moe_core::code::CodeRefusal;
use moe_core::notice::{APP, Notification};
use moe_core::sidebar_layout::{LayoutOp, LayoutRefusal};
use moe_proto::{BranchesReply, Command, ErrorCode, Notice, ProtoError, Reason, Reply, RequestId, SessionStarted};

use crate::agent_event::UiEffect;
use crate::host::Host;
use crate::hub::Hub;
use crate::orchestra::project_key;
use crate::projects::{NewProjectAction, SwitchError, Worktree, list_worktrees, local_branches, switch_branch};

/// How many notices the Host remembers; the ones still open are never dropped.
const NOTICES_KEPT: usize = 50;

pub(crate) type Answer = Result<Reply, ProtoError>;

pub(crate) fn refuse(code: ErrorCode, reason: Reason, message: impl Into<String>) -> ProtoError {
    ProtoError::because(code, reason, message)
}

/// The commands this module answers.
pub(crate) fn is_client_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::ListBranches { .. }
            | Command::RenameSession { .. }
            | Command::ForkSession { .. }
            | Command::DeleteSessions { .. }
            | Command::MoveSession { .. }
            | Command::PromoteOrchestrator { .. }
            | Command::OpenFolder { .. }
            | Command::AddProject { .. }
            | Command::NewProject { .. }
            | Command::StartOrchestrator { .. }
            | Command::EditProject { .. }
            | Command::RemoveProject { .. }
            | Command::SwitchBranch { .. }
            | Command::EditSidebar { .. }
            | Command::DismissNotice { .. }
            | Command::ActNotice { .. }
    )
}

/// What git says about the command's folder, asked off the actor's thread.
#[derive(Default)]
struct Git {
    branch: Option<String>,
    branches: Vec<(String, bool)>,
    switched: Option<Result<Vec<Worktree>, SwitchError>>,
}

impl Git {
    fn ask(cmd: &Command, dir: &Path) -> Self {
        match cmd {
            Command::ListBranches { .. } => Self { branches: local_branches(dir), ..Self::default() },
            Command::SwitchBranch { branch, .. } => Self { switched: Some(switch_local(dir, branch)), ..Self::default() },
            _ => Self { branch: crate::session::git_branch(dir), ..Self::default() },
        }
    }
}

/// Only a branch git lists goes on its command line: a client's text is never an option.
fn switch_local(dir: &Path, branch: &str) -> Result<Vec<Worktree>, SwitchError> {
    if !local_branches(dir).iter().any(|(b, _)| b == branch) {
        return Err(SwitchError::NoSuchBranch);
    }
    switch_branch(dir, branch).map(|()| list_worktrees(dir))
}

impl Host {
    /// Answers `cmd` through the mailbox, so the sessions are republished and the followers told after it. Git runs first, off this thread.
    pub(crate) fn serve_client_command(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: Command) {
        let folder = self.git_folder(&cmd);
        let Some(me) = self.mailbox.clone() else {
            let git = folder.map_or_default(|dir| Git::ask(&cmd, &dir));
            return self.answer_client(hub, cid, id, &cmd, git);
        };
        let hub = hub.clone();
        let Some(dir) = folder else {
            return me.post_named("client_command", move |h| h.answer_client(&hub, cid, id, &cmd, Git::default()));
        };
        self.runtime
            .spawn(async move {
                let (cmd, git) = smol::unblock(move || {
                    let git = Git::ask(&cmd, &dir);
                    (cmd, git)
                })
                .await;
                me.post_named("client_command", move |h| h.answer_client(&hub, cid, id, &cmd, git));
            })
            .detach();
    }

    fn answer_client(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: &Command, git: Git) {
        let r = self.client_command(cmd, git);
        if let Err(e) = &r {
            tracing::info!(%id, kind = cmd.kind(), code = ?e.code, reason = ?e.reason, message = %e.message, "client command refused");
        }
        hub.reply(cid, id, r, u64::try_from(moe_db::now()).unwrap_or(0) * 1000);
    }

    /// The folder whose git facts the command needs; `None` when it needs none or will be refused.
    fn git_folder(&self, cmd: &Command) -> Option<PathBuf> {
        match cmd {
            Command::ListBranches { project } | Command::SwitchBranch { project, .. } | Command::StartOrchestrator { project } => self.listed(project).ok(),
            Command::NewProject { path } => folder(path).ok(),
            Command::ForkSession { session_id } => self.sid(session_id).ok().and_then(|id| self.session(id)).map(|s| s.cwd.clone()),
            _ => None,
        }
    }

    fn client_command(&mut self, cmd: &Command, git: Git) -> Answer {
        match cmd {
            Command::ListBranches { project } => {
                self.listed(project)?;
                let current = git.branches.iter().find(|(_, cur)| *cur).map(|(b, _)| b.clone());
                Ok(BranchesReply { current, branches: git.branches.into_iter().map(|(b, _)| b).collect() }.into())
            }
            Command::SwitchBranch { project, .. } => self.client_switched(project, git.switched),
            Command::RenameSession { session_id, title } => {
                let id = self.sid(session_id)?;
                if !self.rename_session(id, title.trim()) {
                    return Err(refuse(ErrorCode::BadRequest, Reason::EmptyName, "the title is empty"));
                }
                Ok(Reply::Ack)
            }
            Command::ForkSession { session_id } => {
                let from = self.sid(session_id)?;
                let id = self.fork_session(from, None, git.branch).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::SessionNotFound, "no such session"))?;
                Ok(self.started(id))
            }
            Command::DeleteSessions { session_ids } => self.client_delete(session_ids),
            Command::MoveSession { session_id, before } => {
                let moved = self.sid(session_id)?;
                // No session has this id, and one that is not there is the end.
                let before = if before.is_empty() { u64::MAX } else { self.sid(before)? };
                self.move_session(moved, before);
                Ok(Reply::Ack)
            }
            Command::PromoteOrchestrator { session_id, replace } => {
                let id = self.sid(session_id)?;
                self.promote_to_coordinator(id, *replace)?;
                Ok(Reply::Ack)
            }
            Command::OpenFolder { session_id, app } => self.client_open_folder(session_id, app.as_deref()),
            Command::AddProject { path } => {
                let p = folder(path)?;
                if crate::orchestra::is_worker_worktree(&p) {
                    return Err(worker_worktree());
                }
                self.client_add_project(p);
                Ok(Reply::Ack)
            }
            Command::NewProject { path } => {
                let (p, action) = self.plan_new_project(folder(path)?);
                match action {
                    NewProjectAction::Refuse => return Err(worker_worktree()),
                    NewProjectAction::AddAndStartOrchestrator => self.client_add_project(p.clone()),
                    NewProjectAction::StartOrchestrator => {}
                }
                let id = self.start_coordinator(&p, git.branch)?;
                Ok(self.started(id))
            }
            Command::StartOrchestrator { project } => {
                let p = self.listed(project)?;
                let id = self.start_coordinator(&p, git.branch)?;
                Ok(self.started(id))
            }
            Command::EditProject { project, name, icon, code } => self.client_edit_project(project, name.as_deref(), icon.as_deref(), code.as_deref()),
            Command::RemoveProject { project } => {
                let p = self.listed(project)?;
                self.remove_project(&p);
                self.save_projects();
                Ok(Reply::Ack)
            }
            Command::EditSidebar { edit } => self.client_edit_sidebar(edit),
            Command::DismissNotice { owner, id } => {
                let i = self.open_notice(owner, id)?;
                self.notices[i].open = false;
                self.park_ui_effect(UiEffect::DismissNotice { owner: owner.clone(), id: id.clone() });
                Ok(Reply::Ack)
            }
            Command::ActNotice { owner, id, action } => self.client_act_notice(owner, id, action),
            other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a client command", other.kind()))),
        }
    }

    pub(crate) fn sid(&self, key: &str) -> Result<u64, ProtoError> {
        self.resolve_session(key, None).map_err(|e| refuse(ErrorCode::NotFound, Reason::SessionNotFound, e))
    }

    /// A project by its folder, exactly as `ListProjects` gives it: a client reaches no folder the user did not list.
    pub(crate) fn listed(&self, project: &str) -> Result<PathBuf, ProtoError> {
        self.projects.iter().find(|p| p.as_path() == Path::new(project)).cloned().ok_or_else(|| refuse(ErrorCode::NotFound, Reason::ProjectNotFound, "no such project"))
    }

    pub(crate) fn started(&self, id: u64) -> Reply {
        SessionStarted { session_id: self.session(id).map_or_default(|s| s.key.clone()), status: "started".into() }.into()
    }

    /// The user picked these rows, so only full keys count (no alias, no title) and one unknown key deletes nothing.
    fn client_delete(&mut self, keys: &[String]) -> Answer {
        if keys.is_empty() {
            return Err(refuse(ErrorCode::BadRequest, Reason::NothingSelected, "no session was named"));
        }
        let ids: Option<Vec<u64>> = keys.iter().map(|k| self.sessions.iter().find(|s| s.key == *k).map(|s| s.id)).collect();
        let ids = ids.ok_or_else(|| refuse(ErrorCode::NotFound, Reason::SessionNotFound, "one of the sessions does not exist; none was deleted"))?;
        self.delete_sessions(ids);
        Ok(Reply::Ack)
    }

    fn client_open_folder(&self, key: &str, app: Option<&str>) -> Answer {
        let id = self.sid(key)?;
        let dir = self.session(id).map_or_default(|s| s.cwd.clone());
        if !dir.is_dir() {
            return Err(refuse(ErrorCode::NotFound, Reason::FolderMissing, "the session's folder is gone"));
        }
        // On Linux the app's name becomes a program to run: only the ones the menu offers.
        if app.is_some_and(|a| a != "Terminal" && !crate::platform::installed_editors().contains(&a)) {
            return Err(refuse(ErrorCode::NotFound, Reason::AppMissing, "no such app on this computer"));
        }
        // Tests never open a window on the machine that runs them.
        if !cfg!(any(test, feature = "test-support")) {
            crate::platform::open_in_app(&dir, app).map_err(|e| refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string()))?;
        }
        Ok(Reply::Ack)
    }

    /// Adds the folder when it is new, saves, and lets a window look for its icon and worktrees.
    pub(crate) fn client_add_project(&mut self, p: PathBuf) {
        if self.add_project(p.clone()) {
            self.save_projects();
            self.park_ui_effect(UiEffect::ProjectAdded(p));
        }
    }

    fn client_edit_project(&mut self, project: &str, name: Option<&str>, icon: Option<&str>, code: Option<&str>) -> Answer {
        let p = self.listed(project)?;
        let icon = icon.map(|i| (!i.is_empty()).then(|| PathBuf::from(i)));
        // Checked before anything changes: the edit is whole or not at all.
        if let Some(Some(file)) = &icon
            && !(file.is_absolute() && file.is_file())
        {
            return Err(refuse(ErrorCode::NotFound, Reason::IconMissing, "the icon is not a file on this computer"));
        }
        if let Some(code) = code {
            let key = project_key(&p);
            let code = code.to_string();
            match crate::store::with("project code", move |db| Ok(db.set_project_code(&key, &code))) {
                Some(Ok(code)) => tracing::info!(project = %p.display(), code, "project code changed"),
                Some(Err(e)) => {
                    let (kind, reason) = match &e {
                        moe_db::DbError::Code(CodeRefusal::Invalid) => (ErrorCode::BadRequest, Some(Reason::CodeInvalid)),
                        moe_db::DbError::Code(CodeRefusal::Taken(_)) => (ErrorCode::Conflict, Some(Reason::CodeTaken)),
                        _ => (ErrorCode::Internal, None),
                    };
                    return Err(ProtoError { reason, ..ProtoError::new(kind, e.to_string()) });
                }
                None => return Err(ProtoError::new(ErrorCode::Internal, "the database is not available")),
            }
            // The cards in memory carry the letters.
            self.board_dirty();
        }
        if let Some(name) = name {
            self.rename_project(&p, name.trim());
        }
        if let Some(icon) = icon {
            self.set_project_icon(&p, icon);
        }
        self.save_projects();
        Ok(Reply::Ack)
    }

    fn client_edit_sidebar(&mut self, edit: &LayoutOp) -> Answer {
        if let Some(p) = edit.project() {
            self.listed(p)?;
        }
        match edit.refusal(&self.sidebar_layout) {
            Some(LayoutRefusal::EmptyName) => return Err(refuse(ErrorCode::BadRequest, Reason::EmptyName, "the group's name is empty")),
            Some(LayoutRefusal::NameTaken) => return Err(refuse(ErrorCode::Conflict, Reason::NameTaken, "there is a group with this name")),
            Some(LayoutRefusal::NoSuchGroup) => return Err(refuse(ErrorCode::NotFound, Reason::GroupNotFound, "no such group")),
            None => {}
        }
        let listed: Vec<String> = self.projects.iter().map(|p| p.display().to_string()).collect();
        if edit.apply_among(&mut self.sidebar_layout, &listed) {
            tracing::info!(?edit, "sidebar layout edited");
            self.save_projects();
        }
        Ok(Reply::Ack)
    }

    fn client_switched(&mut self, project: &str, switched: Option<Result<Vec<Worktree>, SwitchError>>) -> Answer {
        let p = self.listed(project)?;
        match switched {
            Some(Ok(worktrees)) => {
                self.worktrees_found(p.clone(), worktrees);
                self.park_ui_effect(UiEffect::RefreshGit(p));
                Ok(Reply::Ack)
            }
            Some(Err(SwitchError::NoSuchBranch)) => Err(refuse(ErrorCode::NotFound, Reason::BranchNotFound, "no such local branch")),
            Some(Err(e @ SwitchError::Refused(_))) => Err(refuse(ErrorCode::Conflict, Reason::GitRefused, e.to_string())),
            Some(Err(e @ SwitchError::NotRunnable(_))) => Err(refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string())),
            // The project was listed between the question to git and now.
            None => Err(refuse(ErrorCode::Conflict, Reason::ProjectNotFound, "the project was not listed yet; try again")),
        }
    }

    // ---- notices ----

    /// What the window shows now, as it shows it: the Host keeps the list the clients read, with the last ones that left.
    pub fn notices_shown(&mut self, shown: Vec<(String, String, Notification)>) {
        for n in &mut self.notices {
            n.open &= shown.iter().any(|(owner, id, _)| n.owner == *owner && n.id == *id);
        }
        for (owner, id, notice) in shown {
            match self.notices.iter_mut().find(|n| n.open && n.owner == owner && n.id == id) {
                Some(n) if n.notice == notice => {}
                Some(n) => (n.notice, n.at) = (notice, moe_db::now()),
                None => self.notices.insert(0, Notice { owner, id, notice, at: moe_db::now(), open: true }),
            }
        }
        while self.notices.len() > NOTICES_KEPT
            && let Some(i) = self.notices.iter().rposition(|n| !n.open)
        {
            self.notices.remove(i);
        }
    }

    fn open_notice(&self, owner: &str, id: &str) -> Result<usize, ProtoError> {
        self.notices.iter().position(|n| n.open && n.owner == owner && n.id == id).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::NoticeGone, "the notice is gone"))
    }

    /// Only a button the open notice really has: a client cannot make up an action.
    fn client_act_notice(&mut self, owner: &str, id: &str, action: &str) -> Answer {
        let i = self.open_notice(owner, id)?;
        if !self.notices[i].notice.buttons.iter().any(|b| b.action == action) {
            return Err(refuse(ErrorCode::NotFound, Reason::NoticeGone, "the notice has no such button"));
        }
        if owner != APP {
            self.plugin_action(owner, action.to_string());
            return Ok(Reply::Ack);
        }
        if self.headless {
            return Err(refuse(ErrorCode::NotAvailable, Reason::NeedsWindow, "only the app can do this, and it is not open"));
        }
        // Closed now, so a second press before the window answers does nothing twice.
        self.notices[i].open = false;
        self.park_ui_effect(UiEffect::ActNotice { id: id.to_string(), action: action.to_string() });
        Ok(Reply::Ack)
    }
}

/// An absolute path of a folder that exists.
fn folder(path: &str) -> Result<PathBuf, ProtoError> {
    let p = PathBuf::from(path);
    if p.is_absolute() && p.is_dir() { Ok(p) } else { Err(refuse(ErrorCode::NotFound, Reason::FolderMissing, "no such folder on this computer")) }
}

pub(crate) fn worker_worktree() -> ProtoError {
    refuse(ErrorCode::Conflict, Reason::WorkerWorktree, "this folder is a worker's worktree, not a project")
}
