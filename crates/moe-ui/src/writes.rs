//! The one way a command that changes something leaves this window (ADR 0138 item 6): what it changes on screen at once, what takes it back,
//! and what is said about it. The [`model`](crate::model) keeps what is on its way as a layer over what the Host confirmed, so a refusal takes
//! the change back by dropping the layer. A new write is an arm in each function here and its two messages.

use std::collections::HashMap;

use moe_proto::{
    Command, Lane, LayoutOp, ProjectsReply, ProtoError, QueuedAction, SessionInfo, Slot,
};

use crate::cards::Card;
use crate::model::Patience;
use crate::tree::archived;

/// A command that left and was not answered yet.
#[derive(Clone, Debug)]
pub struct Pending {
    pub(crate) id: u64,
    pub command: Command,
    /// The name of its messages ([`what`]), taken when it left.
    pub what: &'static str,
    pub(crate) undo: Option<Command>,
    pub(crate) since: f64,
    pub patience: Patience,
    /// How many uploads have to arrive before it leaves, and whether it did.
    pub(crate) waits: usize,
    pub(crate) left: bool,
    /// Of a message, where its conversation ended when it was written and how many of the same words waited there: with one more of them there,
    /// it is on the screen (`Model::leaving`).
    pub(crate) from: usize,
    pub(crate) before: usize,
}

/// Something the person is told about a write.
#[derive(Debug)]
pub struct Notice {
    pub id: u64,
    /// The [`Pending::id`] it had; 0 for what was not a write.
    pub(crate) write: u64,
    /// The write it is about, for its messages ([`what`]).
    pub what: &'static str,
    pub end: End,
    /// Of how many it was done, and to how many it was asked for.
    pub(crate) count: Option<(usize, usize)>,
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
    /// Nothing was asked: the last run of the app ended by itself at this time.
    Fell(String),
    /// Nothing was asked: a program made this view.
    Served {
        view: u16,
        title: String,
    },
    /// Nothing was asked: a page of the browser saved a file, or did not get to.
    Downloaded {
        name: String,
        done: bool,
    },
}

const UNARCHIVE: &str = "write-unarchive";
pub(crate) const SERVED: &str = "view-served";
pub(crate) const ADD_PROJECT: &str = "write-add-project";
pub(crate) const NEW_PROJECT: &str = "write-new-project";
/// These are done by this computer: no command says them.
pub(crate) const OPEN_FILE: &str = "write-file-open";
pub(crate) const SAVE_FILE: &str = "write-file-save";
pub(crate) const COPY_PICTURE: &str = "write-picture-copy";
/// What a page of the browser downloads, and the files it asks for.
pub(crate) const DOWNLOAD: &str = "web-download";
pub(crate) const WEB_FILES: &str = "web-files";
pub(crate) const EDIT_PROJECT: &str = "write-edit-project";
pub(crate) const ATTACH: &str = "write-attach";
pub(crate) const ACCOUNT: &str = "write-own";
/// How a start may end without a worker.
pub(crate) const CARD_HELD: &str = "write-card-held";
pub(crate) const CARD_QUEUED: &str = "write-card-queued";

/// The name of its messages: `<name>-done`, `<name>-failed` and `<name>-doing`. `sessions` are the ones from before it: the same command
/// archives and brings back.
pub fn what(cmd: &Command, sessions: &[SessionInfo]) -> &'static str {
    match cmd {
        Command::NewSession { .. } => "write-new",
        Command::ForkSession { .. } | Command::ForkSessionAt { .. } => "write-fork",
        Command::RewindSession { .. } => "write-rewind",
        Command::RetryMessage { .. } => "write-retry",
        Command::EditMessage { .. } => "write-edit",
        Command::OpenArtifact { .. } => "write-artifact",
        Command::CancelTask { .. } => "write-task-cancel",
        Command::CancelWatch { .. } => "write-watch-cancel",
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
        Command::Stop {
            end: Some(true), ..
        } => "write-orchestrator-off",
        Command::Stop { .. } => "write-stop",
        Command::OpenFolder { .. } => "write-open-folder",
        Command::MoveSession { .. } => "write-move-session",
        Command::EditSidebar {
            edit: LayoutOp::MoveProject { .. },
        } => "write-move-project",
        Command::EditSidebar {
            edit: LayoutOp::CreateGroup(_),
        } => "write-group-new",
        Command::EditSidebar {
            edit: LayoutOp::RenameGroup(..),
        } => "write-group-rename",
        Command::EditSidebar {
            edit: LayoutOp::DeleteGroup(_),
        } => "write-group-delete",
        Command::EditSidebar {
            edit: LayoutOp::MoveGroup(..),
        } => "write-group-move",
        Command::EditSidebar { .. } => "write-fold",
        Command::AddProject { .. } => ADD_PROJECT,
        Command::NewProject { .. } => NEW_PROJECT,
        Command::StartOrchestrator { .. } => "write-orchestrator",
        Command::EditProject { .. } => EDIT_PROJECT,
        Command::RemoveProject { .. } => "write-remove-project",
        Command::SwitchBranch { .. } => "write-branch",
        Command::DismissNotice { .. } | Command::ActNotice { .. } => "write-notice",
        Command::SetGithubBoard { .. } => "write-github",
        Command::SendSuggestion { .. } => "write-suggestion",
        Command::AnswerPlan { .. } | Command::AnswerDraft { .. } => "write-plan",
        Command::Send { .. } => "write-send",
        Command::StartChat { .. } => "write-start-chat",
        Command::CreateProject { .. } => "write-create-project",
        Command::AnswerPermission { .. } => "write-answer",
        Command::Cancel { .. } => "write-cancel",
        Command::SetSessionModel {
            script: Some(_), ..
        } => "write-script",
        Command::SetSessionModel { .. } => "write-model",
        Command::SetPermMode { .. } => "write-mode",
        Command::SetContract { .. } => "write-contract",
        Command::SaveSourceFile { .. } => "write-source",
        Command::MigrateSession { .. } => "write-migrate",
        Command::SetTaskPlace { .. } => "write-places",
        Command::RunProjectHere { .. } => "write-run-here",
        Command::WakeSession { .. } => "write-wake",
        Command::ClearSession { .. } => "write-clear",
        Command::RememberRule { .. } => "write-remember",
        Command::ActOnQueued {
            action: QueuedAction::Edit,
            ..
        } => "write-queue-edit",
        Command::ActOnQueued {
            action: QueuedAction::Remove,
            ..
        } => "write-queue-remove",
        Command::ActOnQueued { .. } => "write-queue-now",
        Command::MoveCard { .. } => "write-card-move",
        Command::StartCard { .. } => "write-card-start",
        Command::QueueCard { .. } => "write-card-queue",
        Command::StopCard { .. } => "write-card-stop",
        Command::EditCard { .. } => "write-card-edit",
        Command::DecideCard { .. } => "write-card-decide",
        Command::CommentCard { .. } => "write-card-comment",
        Command::RetryComment { .. } => "write-card-talk-retry",
        Command::MarkCardMember { .. } => "write-card-mark",
        Command::RefuseCard { .. } => "write-card-refuse",
        Command::AcknowledgeConsequences { .. } => "write-card-accept",
        Command::IntegrateCard { .. } => "write-card-integrate",
        Command::SetCardPublic { .. } => "write-card-public",
        Command::LinkDesign { .. } => "write-card-design",
        Command::MarkDesignSeen { .. } => "write-card-design-seen",
        Command::CreateBundle { .. } => "write-bundle-new",
        Command::EditBundle { .. } => "write-bundle-edit",
        Command::EditParts { .. } => "write-card-steps",
        Command::TermOpen { .. } => "write-term-open",
        Command::OpenTaskTerminal { .. } => "write-term-task",
        Command::TermInput { .. } => "write-term-input",
        Command::TermResize { .. } => "write-term-size",
        Command::TermClose { .. } => "write-term-close",
        Command::RunTask { .. } => "write-task-run",
        Command::SetProjectTasks { .. } => "write-tasks-file",
        Command::StageChanges { .. } => "write-stage",
        Command::CommitChanges { .. } => "write-commit",
        Command::PushChanges { .. } => "write-git-push",
        Command::ReviewChanges { .. } => "write-review",
        Command::GetPullRequestPage { .. } => "write-pr",
        Command::InstallDesignEditor => "write-design-install",
        Command::OpenDesignFile { .. } => "write-design-open",
        Command::SaveDesignFile { .. } => "write-design-save",
        Command::SetBlastRadius { .. } => "write-blast",
        Command::SetCodeMap { .. } => "write-code-map",
        Command::EndProcess { .. } => "write-process-end",
        Command::RemoveWorktree { .. } => "write-worktree",
        Command::RemoveSavedView { .. } => "write-view",
        Command::SendSideChat { .. } => "write-side",
        Command::AddDesignComment { .. } => "write-comment",
        Command::ReplyDesignComment { .. } => "write-comment-reply",
        Command::ResolveDesignComment { .. } => "write-comment-resolve",
        Command::PreviewDesign { .. } => "write-prototype",
        Command::RunPluginAction { .. } | Command::PressAgentBand { .. } => "write-plugin-act",
        Command::ForwardPort { .. } => "write-port",
        Command::UnforwardPort { .. } => "write-port-close",
        Command::SetStartQueue { .. } => "write-start-queue",
        Command::SetWorkerLimit { .. } | Command::SetMachineWorkerLimit { .. } => "write-limit",
        Command::SetTeamPick { .. }
        | Command::SetCouncilPick { .. }
        | Command::SetMemberSkill { .. }
        | Command::SetMemberAsk { .. } => "write-team",
        Command::SetAutopilot { .. } => "write-autopilot",
        Command::SetGate { .. } => "write-gate",
        Command::SetFsd { .. } => "write-council",
        Command::SetBaseBranch { .. } => "write-base",
        Command::SetProjectRules { .. } => "write-rules",
        Command::WatchPr { .. } => "write-watch",
        Command::PauseWatcher { .. } => "write-watch-pause",
        Command::RemoveWatcher { .. } => "write-watch-remove",
        Command::CouncilOverturn { .. } => "write-overturn",
        Command::MigrateSessions { .. } => "write-migrate-all",
        _ => crate::settings::what(cmd).unwrap_or("write-other"),
    }
}

/// Every name [`what`] gives.
pub const WHATS: &[&str] = &[
    "write-new",
    "write-fork",
    "write-rewind",
    "write-retry",
    "write-edit",
    "write-artifact",
    "write-task-cancel",
    "write-watch-cancel",
    OPEN_FILE,
    SAVE_FILE,
    COPY_PICTURE,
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
    "write-group-new",
    "write-group-rename",
    "write-group-delete",
    "write-group-move",
    ADD_PROJECT,
    NEW_PROJECT,
    "write-orchestrator",
    "write-orchestrator-off",
    EDIT_PROJECT,
    "write-remove-project",
    "write-branch",
    "write-notice",
    "write-github",
    "write-suggestion",
    "write-plan",
    "write-send",
    "write-start-chat",
    "write-create-project",
    ATTACH,
    "write-answer",
    "write-cancel",
    "write-model",
    "write-mode",
    "write-contract",
    "write-source",
    "write-migrate",
    "write-places",
    "write-wake",
    "write-clear",
    "write-remember",
    "write-queue-edit",
    "write-queue-remove",
    "write-queue-now",
    "write-card-move",
    "write-card-start",
    CARD_HELD,
    CARD_QUEUED,
    "write-card-queue",
    "write-card-stop",
    "write-card-edit",
    "write-card-decide",
    "write-card-comment",
    "write-card-talk-retry",
    "write-card-mark",
    "write-card-accept",
    "write-card-integrate",
    "write-card-public",
    "write-card-design",
    "write-card-design-seen",
    "write-bundle-new",
    "write-bundle-edit",
    "write-term-open",
    "write-term-task",
    "write-term-input",
    "write-term-size",
    "write-term-close",
    "write-task-run",
    "write-tasks-file",
    "write-stage",
    "write-commit",
    "write-git-push",
    "write-review",
    "write-pr",
    "write-design-install",
    "write-design-open",
    "write-design-save",
    "write-blast",
    "write-process-end",
    "write-worktree",
    "write-side",
    "write-comment",
    "write-comment-reply",
    "write-comment-resolve",
    "write-prototype",
    "write-plugin-act",
    "write-port",
    "write-port-close",
    "write-start-queue",
    "write-limit",
    "write-team",
    "write-autopilot",
    "write-gate",
    "write-council",
    "write-base",
    "write-rules",
    "write-watch",
    "write-watch-pause",
    "write-watch-remove",
    "write-overturn",
    "write-migrate-all",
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
        | Command::ForkSessionAt { session_id, .. }
        | Command::RewindSession { session_id, .. }
        | Command::RetryMessage { session_id, .. }
        | Command::EditMessage { session_id, .. }
        | Command::OpenArtifact { session_id, .. }
        | Command::CancelTask { session_id, .. }
        | Command::CancelWatch { session_id, .. }
        | Command::ExportSession { session_id }
        | Command::RenameSession { session_id, .. }
        | Command::PromoteOrchestrator { session_id, .. }
        | Command::Stop { session_id, .. }
        | Command::SendSuggestion { session_id, .. }
        | Command::AnswerPlan { session_id, .. }
        | Command::ActOnQueued { session_id, .. }
        | Command::Send { session_id, .. }
        | Command::AnswerPermission { session_id, .. }
        | Command::Cancel { session_id }
        | Command::SetSessionModel { session_id, .. }
        | Command::SetPermMode { session_id, .. }
        | Command::SetContract { session_id, .. }
        | Command::MigrateSession { session_id, .. }
        | Command::WakeSession { session_id }
        | Command::ClearSession { session_id }
        | Command::RememberRule { session_id, .. }
        | Command::OpenTaskTerminal { session_id, .. }
        | Command::RunTask { session_id, .. }
        | Command::StageChanges { session_id, .. }
        | Command::CommitChanges { session_id, .. }
        | Command::PushChanges { session_id }
        | Command::GetPullRequestPage { session_id }
        | Command::ReviewChanges { session_id, .. }
        | Command::SendSideChat { session_id, .. }
        | Command::PressAgentBand { session_id, .. }
        | Command::OpenFolder { session_id, .. } => vec![session_id.clone()],
        _ => Vec::new(),
    }
}

/// Whether the person is told that it was done, though nothing takes it back: what is on screen does not show it.
pub fn is_told(cmd: &Command) -> bool {
    let of_settings = crate::settings::is_told(cmd);
    of_settings
        || matches!(
            cmd,
            Command::ExportSession { .. }
            | Command::DeleteSessions { .. }
            | Command::PromoteOrchestrator { .. }
            | Command::Stop { .. }
            | Command::RewindSession { .. }
            | Command::AddProject { .. }
            | Command::RemoveProject { .. }
            | Command::SwitchBranch { .. }
            | Command::RememberRule { .. }
            | Command::StopCard { .. }
            | Command::DecideCard { .. }
            | Command::CommentCard { .. }
            | Command::RetryComment { .. }
            | Command::MarkCardMember { .. }
            | Command::RefuseCard { .. }
            | Command::AcknowledgeConsequences { .. }
            // Its lane tells how it ends, some minutes later.
            | Command::IntegrateCard { .. }
            | Command::LinkDesign { .. }
            | Command::MarkDesignSeen { .. }
            | Command::CreateBundle { .. }
            | Command::SetBaseBranch { .. }
            | Command::SetProjectRules { .. }
            | Command::WatchPr { .. }
            | Command::CouncilOverturn { .. }
            // It goes on for a while after the Host took it.
            | Command::MigrateSession { .. }
            | Command::RunTask { .. }
            | Command::SetProjectTasks { .. }
            | Command::CommitChanges { .. }
            | Command::PushChanges { .. }
            | Command::ReviewChanges { .. }
            | Command::RemoveWorktree { .. }
            | Command::RemoveSavedView { .. }
            | Command::PreviewDesign { .. }
            | Command::InstallDesignEditor
            | Command::SaveDesignFile { .. }
            // The current interface says nothing of it, even when it fails.
            | Command::RunPluginAction { .. }
            | Command::MigrateSessions { .. }
            | Command::EditSidebar {
                edit: LayoutOp::DeleteGroup(_)
            }
        )
}

/// Whether nothing was changed by it when its answer is lost, so there is nothing to look for in the lists.
pub fn leaves_no_trace(cmd: &Command) -> bool {
    let only_looks = crate::settings::only_looks(cmd);
    only_looks
        || matches!(
            cmd,
            Command::ExportSession { .. }
                | Command::OpenFolder { .. }
                | Command::OpenArtifact { .. }
                | Command::EditMessage { .. }
                | Command::TermInput { .. }
                | Command::TermResize { .. }
                | Command::StageChanges { .. }
                | Command::GetPullRequestPage { .. }
                | Command::PreviewDesign { .. }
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
        Command::Stop {
            session_id,
            end: Some(true),
            ..
        } => {
            let session = position(sessions, session_id).map(|at| &mut sessions[at]);
            session.is_some_and(|s| {
                !std::mem::replace(&mut s.place.get_or_insert_default().archived, true)
            })
        }
        Command::AddProject { path } | Command::NewProject { path } => {
            let new = !projects.projects.contains(path);
            if new {
                projects.projects.push(path.clone());
            }
            new
        }
        Command::RunProjectHere { project, at } => {
            projects.chosen.insert(project.clone(), *at) != Some(*at)
        }
        Command::EditProject {
            project,
            name,
            code,
            ..
        } => {
            let was = (projects.names.clone(), projects.codes.clone());
            match name.as_deref().map(str::trim) {
                Some("") => drop(projects.names.remove(project)),
                Some(name) => drop(projects.names.insert(project.clone(), name.into())),
                None => {}
            }
            if let Some(code) = code {
                projects.codes.insert(project.clone(), code.clone());
            }
            was != (projects.names.clone(), projects.codes.clone())
        }
        Command::RemoveProject { project } => {
            let before = projects.projects.len();
            projects.projects.retain(|p| p != project);
            if let Some(layout) = &mut projects.layout {
                layout.forget(project);
            }
            projects.projects.len() != before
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

/// The card it changes.
pub fn card_of(cmd: &Command) -> Option<i64> {
    match cmd {
        Command::MoveCard { card, .. }
        | Command::EditCard { card, .. }
        | Command::DecideCard { card, .. }
        | Command::CommentCard { card, .. }
        | Command::RetryComment { card, .. }
        | Command::MarkCardMember { card, .. }
        | Command::RefuseCard { card, .. }
        | Command::AcknowledgeConsequences { card, .. }
        | Command::AnswerDraft { card, .. }
        | Command::EditParts { card, .. }
        | Command::StartCard { card }
        | Command::QueueCard { card, .. }
        | Command::StopCard { card, .. }
        | Command::IntegrateCard { card }
        | Command::SetCardPublic { card, .. }
        | Command::LinkDesign { card, .. }
        | Command::MarkDesignSeen { card } => Some(*card),
        Command::EditBundle { bundle, .. } => Some(*bundle),
        _ => None,
    }
}

/// Where a part is among the others of its issue: in the order the person gave them, and then by its number.
pub(crate) fn part_place(c: &Card) -> (bool, Option<i64>, i64) {
    (c.part_pos.is_none(), c.part_pos, c.id)
}

/// Does to the cards what the Host will do, as [`apply`] does to the lists.
pub fn apply_card(cmd: &Command, cards: &mut HashMap<i64, Card>) {
    if let Command::EditBundle {
        bundle,
        add,
        remove,
        ..
    } = cmd
    {
        for (ids, pack) in [(add, Some(*bundle)), (remove, None)] {
            for id in ids {
                if let Some(c) = cards.get_mut(id) {
                    c.pack_id = pack;
                }
            }
        }
        return;
    }
    if let Command::QueueCard { card, position } = cmd {
        return put_in_line(cards, *card, *position);
    }
    if let Command::EditParts { card, parts } = cmd {
        for c in cards.values_mut().filter(|c| c.part_of == Some(*card)) {
            (c.part_of, c.part_pos) = (None, None);
        }
        for (at, id) in (1..).zip(parts) {
            if let Some(c) = cards.get_mut(id) {
                (c.part_of, c.part_pos) = (Some(*card), Some(at));
            }
        }
        return;
    }
    let Some(c) = card_of(cmd).and_then(|id| cards.get_mut(&id)) else {
        return;
    };
    match cmd {
        Command::MoveCard {
            lane,
            note,
            depends_on,
            ..
        } => {
            go(c, *lane);
            if let Some(note) = note {
                c.note.clone_from(note);
            }
            if let Some(on) = depends_on {
                c.depends_on.clone_from(on);
            }
        }
        Command::StopCard { .. } => go(c, Lane::Inbox),
        Command::EditCard {
            title,
            spec,
            urgent,
            depends_on,
            model,
            agent,
            ..
        } => {
            // An empty one is none.
            let some = |s: &String| Some(s.clone()).filter(|s| !s.is_empty());
            c.title = title.clone().unwrap_or(std::mem::take(&mut c.title));
            c.spec = spec.clone().unwrap_or(std::mem::take(&mut c.spec));
            c.urgent = urgent.unwrap_or(c.urgent);
            if let Some(on) = depends_on {
                c.depends_on.clone_from(on);
            }
            if let Some(model) = model {
                c.model = some(model);
            }
            if let Some(agent) = agent {
                c.agent = some(agent);
            }
        }
        Command::SetCardPublic { public, .. } => c.public_spec = *public,
        _ => {}
    }
}

/// Back in the first lane or put aside, its worker lets go of it (`moe_db::ends_lease_on_move`).
pub fn lets_go(to: Lane) -> bool {
    matches!(to, Lane::Inbox | Lane::Paused)
}

fn go(c: &mut Card, to: Lane) {
    if c.lane != to && lets_go(to) {
        c.worker = None;
    }
    c.lane = to;
    if to != Lane::Inbox {
        c.queue_place = None;
    }
}

/// The cards in line of the project of this one, the first to start first.
pub fn in_line(cards: &HashMap<i64, Card>, project: &str) -> Vec<i64> {
    let placed = |c: &&Card| c.project == project && c.lane == Lane::Inbox && c.pack_id.is_none();
    let mut line: Vec<_> = cards
        .values()
        .filter(placed)
        .filter_map(|c| Some((c.queue_place?, c.id)))
        .collect();
    line.sort_unstable();
    line.into_iter().map(|(_, id)| id).collect()
}

fn put_in_line(cards: &mut HashMap<i64, Card>, card: i64, position: Option<u32>) {
    let Some(project) = cards.get(&card).map(|c| c.project.clone()) else {
        return;
    };
    let mut line = in_line(cards, &project);
    line.retain(|id| *id != card);
    let at = position.map_or(line.len(), |p| p.saturating_sub(1) as usize);
    line.insert(at.min(line.len()), card);
    for (place, id) in (1..).zip(line) {
        if let Some(c) = cards.get_mut(&id) {
            c.queue_place = Some(place);
        }
    }
}

/// What takes it back, from the cards as they are before it. `full` is the open card with all of its words: the others have only their start.
pub fn undo_card(
    cmd: &Command,
    cards: &HashMap<i64, Card>,
    full: Option<&Card>,
) -> Option<Command> {
    let id = card_of(cmd)?;
    let c = cards.get(&id)?;
    match cmd {
        // Only between lanes where nothing starts by itself: a check that ran and a worker that left do not come back with the card.
        Command::MoveCard { lane, .. } => {
            let still = |l| matches!(l, Lane::Inbox | Lane::Paused | Lane::NeedsYou | Lane::Ready);
            let back = c.worker.is_none() && still(c.lane) && still(*lane);
            back.then(|| move_card(id, c.lane))
        }
        Command::EditCard {
            title,
            spec,
            urgent,
            depends_on,
            model,
            agent,
            ..
        } => {
            let full = full.filter(|f| f.id == id);
            if spec.is_some() && full.is_none() {
                return None;
            }
            Some(Command::EditCard {
                card: id,
                title: title.as_ref().map(|_| c.title.clone()),
                spec: spec.as_ref().and(full).map(|f| f.spec.clone()),
                urgent: urgent.map(|_| c.urgent),
                depends_on: depends_on.as_ref().map(|_| c.depends_on.clone()),
                model: model.as_ref().map(|_| c.model.clone().unwrap_or_default()),
                agent: agent.as_ref().map(|_| c.agent.clone().unwrap_or_default()),
            })
        }
        Command::QueueCard { .. } => Some(Command::QueueCard {
            card: id,
            position: Some(c.queue_place?),
        }),
        Command::EditParts { .. } => {
            let parts = cards.values().filter(|c| c.part_of == Some(id));
            let mut all: Vec<_> = parts.map(part_place).collect();
            all.sort_unstable();
            let parts = all.into_iter().map(|(_, _, id)| id).collect();
            Some(Command::EditParts { card: id, parts })
        }
        Command::SetCardPublic { .. } => Some(Command::SetCardPublic {
            card: id,
            public: c.public_spec,
        }),
        Command::EditBundle {
            bundle,
            add,
            remove,
            ..
        } => Some(Command::EditBundle {
            bundle: *bundle,
            add: remove.clone(),
            remove: add.clone(),
            note: None,
        }),
        _ => None,
    }
}

pub fn urgent(card: i64, urgent: bool) -> Command {
    Command::EditCard {
        card,
        title: None,
        spec: None,
        urgent: Some(urgent),
        depends_on: None,
        model: None,
        agent: None,
    }
}

pub fn move_card(card: i64, lane: Lane) -> Command {
    Command::MoveCard {
        card,
        lane,
        note: None,
        depends_on: None,
        project: None,
    }
}

/// Whether it says a group by its place, so it is wrong once the groups are in other places.
pub fn is_by_place(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::EditSidebar {
            edit: LayoutOp::RenameGroup(..)
                | LayoutOp::DeleteGroup(_)
                | LayoutOp::MoveGroup(..)
                | LayoutOp::ToggleFold(Slot::Group(_))
                | LayoutOp::MoveProject {
                    to: Slot::Group(_),
                    ..
                }
        }
    )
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
        Command::EditSidebar {
            edit: LayoutOp::CreateGroup(_),
        } => {
            let last = projects.layout.as_ref().map_or(0, |l| l.groups.len());
            Some(Command::EditSidebar {
                edit: LayoutOp::DeleteGroup(last),
            })
        }
        Command::EditSidebar {
            edit: LayoutOp::RenameGroup(i, _),
        } => {
            let was = projects.layout.as_ref()?.groups.get(*i)?.name.clone();
            Some(Command::EditSidebar {
                edit: LayoutOp::RenameGroup(*i, was),
            })
        }
        Command::EditSidebar {
            edit: LayoutOp::MoveGroup(i, by),
        } => Some(Command::EditSidebar {
            edit: LayoutOp::MoveGroup(i.checked_add_signed(*by)?, -by),
        }),
        // The Host does not say which picture there was, so with a new one nothing is offered that would take back only a part. The same for a
        // project that had no code.
        Command::EditProject {
            project,
            name,
            icon: None,
            code,
        } => {
            let was = projects.codes.get(project).cloned();
            if code.is_some() && was.is_none() {
                return None;
            }
            let name = name.as_ref();
            Some(Command::EditProject {
                project: project.clone(),
                name: name.map(|_| projects.names.get(project).cloned().unwrap_or_default()),
                icon: None,
                code: was.filter(|_| code.is_some()),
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
            let key = match edit {
                LayoutOp::RenameGroup(i, _) => {
                    Some(crate::tree::section_key(Some(Slot::Group(*i))))
                }
                _ => edit.project().map(crate::tree::project_key),
            };
            key.as_deref() == Some(row)
        }
        Command::NewSession { cwd: project, .. }
        | Command::AddProject { path: project }
        | Command::NewProject { path: project }
        | Command::StartOrchestrator { project }
        | Command::EditProject { project, .. }
        | Command::RemoveProject { project }
        | Command::SwitchBranch { project, .. } => crate::tree::project_key(project) == row,
        // What is said to an agent shows in its conversation.
        Command::Send { .. }
        | Command::Cancel { .. }
        | Command::AnswerPermission { .. }
        | Command::SetSessionModel { .. }
        | Command::SetPermMode { .. }
        | Command::SetContract { .. }
        | Command::SetTaskPlace { .. }
        | Command::RunProjectHere { .. }
        | Command::WakeSession { .. } => false,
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

/// Whether it is the orchestrator of the project in its folder.
pub fn orchestrates(s: &SessionInfo) -> bool {
    !archived(s) && s.place.as_ref().is_some_and(|p| p.role == ORCHESTRATOR)
}

/// The orchestrator that the project of this session has already, as the Host looks for it.
pub fn orchestrator<'a>(of: &SessionInfo, all: &'a [SessionInfo]) -> Option<&'a SessionInfo> {
    all.iter()
        .find(|s| orchestrates(s) && s.cwd == of.cwd && s.session_id != of.session_id)
}

fn position(sessions: &[SessionInfo], id: &str) -> Option<usize> {
    sessions.iter().position(|s| s.session_id == id)
}
