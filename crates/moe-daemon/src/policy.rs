//! What a device may do (ADR 0049 sections 7.11 and 7.12, amended by ADR 0064: a paired device is `control` unless it was paired `--read`).
//!
//! The match on [`Command`] has no wildcard: a new command does not compile until someone decides what it needs.

use moe_proto::{Command, ConnectionEdit, MachineEdit};

/// A device's scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Read,
    Control,
}

impl Scope {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "read" => Some(Self::Read),
            "control" => Some(Self::Control),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Control => "control",
        }
    }
}

/// What a command needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Read,
    Control,
    /// Never remote, with any scope: it changes the host's own configuration.
    LocalOnly,
}

pub fn need(c: &Command) -> Need {
    match c {
        // A stream's own scope is the one its kind asks for (`streams::Kinds::need`), checked at open and on every frame; a port forward
        // (no kind) is control. Closing and crediting act on a stream the device has open, which the kind's scope already guards.
        Command::OpenStream { kind: Some(_), .. } | Command::CloseStream { .. } | Command::StreamCredit { .. } => Need::Read,
        Command::OpenStream { kind: None, .. } => Need::Control,
        Command::ListProjects
        | Command::ListSessions { .. }
        | Command::GetSession { .. }
        | Command::GetTranscriptPage { .. }
        | Command::GetSessionDigest { .. }
        | Command::SearchSessions { .. }
        | Command::BoardSnapshot { .. }
        | Command::GetCard { .. }
        | Command::ExportSession { .. }
        | Command::ListBranches { .. }
        | Command::ListNotices
        | Command::ListDevices
        // Card #1125.
        | Command::GetCardLog { .. }
        // Card MOE-1590.
        | Command::GetCardTalk { .. }
        | Command::GetCardReviews { .. }
        | Command::ListDesignFrames { .. }
        | Command::ListDesignFiles { .. }
        | Command::OpenDesignFile { .. }
        | Command::ListWatchers { .. }
        | Command::GetBoardSettings { .. }
        | Command::ListCouncilDecisions { .. }
        | Command::GetProjectRules { .. }
        | Command::ListAdrs { .. }
        | Command::GetAdr { .. }
        | Command::GetDiary { .. }
        // Card MOE-1263: what git ignores is neither listed nor read.
        | Command::ListProjectFiles { .. }
        | Command::GetProjectFile { .. }
            | Command::GetSourceFile { .. }
        | Command::FindSymbols { .. }
        // Card MOE-1444: names, and where they are, of the files a reader opens.
        | Command::GetCodeMap { .. }
        | Command::GetSymbol { .. }
        | Command::ListWorktrees { .. }
        // They are in the conversations, which a reader reads too.
        | Command::ListSavedViews { .. }
        | Command::GetSavedView { .. }
        | Command::GetGithubBoard { .. }
        // Card MOE-1175.
        | Command::ListMachineWorkers
        // Card MOE-1293: the names of the Moes that offer themselves here; opening one takes the scope the device has.
        | Command::ListPeers
        // ADR 0197: looking at the views.
        | Command::ListViews
        // Card MOE-1219: names of engines and models only.
        | Command::ListEngines
        | Command::Ping => Need::Read,
        Command::NewSession { .. }
        | Command::Send { .. }
        | Command::Steer { .. }
        | Command::Cancel { .. }
        | Command::AnswerPermission { .. }
        | Command::Stop { .. }
        | Command::Archive { .. }
        // Card #1124: work on the sessions and projects the user already listed.
        | Command::RenameSession { .. }
        | Command::ForkSession { .. }
        | Command::PromoteOrchestrator { .. }
        | Command::StartOrchestrator { .. }
        | Command::SwitchBranch { .. }
        | Command::DismissNotice { .. }
        | Command::ActNotice { .. }
        // Blobs are bytes that came from a session or a device: both directions are control (card #724, ADR 0064 amendment).
        | Command::UploadBlob { .. }
        | Command::UploadFile { .. }
        | Command::UploadChunk { .. }
        | Command::UploadFinish { .. }
        | Command::GetBlob { .. }
        | Command::MoveCard { .. }
        | Command::DecideCard { .. }
        | Command::CommentCard { .. }
        // Card MOE-1592: the code of a branch and what its tests wrote, as the changes of a session; and the person's no to an issue.
        | Command::GetCardChanges { .. }
        | Command::GetCardDiff { .. }
        | Command::GetTestLog { .. }
        | Command::RefuseCard { .. }
        | Command::RetryComment { .. }
        | Command::MarkCardMember { .. }
        | Command::AcknowledgeConsequences { .. }
        | Command::CouncilOverturn { .. }
        // Card #1125: work on the board of the projects the user already listed.
        | Command::EditCard { .. }
        | Command::CreateBundle { .. }
        | Command::EditBundle { .. }
        | Command::LinkDesign { .. }
        | Command::InstallDesignEditor
        | Command::SaveDesignFile { .. }
        | Command::MarkDesignSeen { .. }
        | Command::WatchPr { .. }
        | Command::PauseWatcher { .. }
        | Command::RemoveWatcher { .. }
        | Command::StartCard { .. }
        | Command::QueueCard { .. }
        | Command::StopCard { .. }
        | Command::TermOpen { .. }
        | Command::TermInput { .. }
        | Command::TermResize { .. }
        | Command::TermClose { .. }
        | Command::ForwardPort { .. }
        | Command::OpenView { .. }
        | Command::CloseView { .. }
        | Command::ActOnView { .. }
        | Command::ShareView { .. }
        | Command::PassTurn { .. }
        | Command::UnforwardPort { .. }
        | Command::RevokeDevice { .. }
        | Command::GrantScope { .. }
        // Card #1150: the conversation and the composer, reads too: they show folders, logs, accounts and machines a `--read` device never saw.
        | Command::ListDir { .. }
        | Command::GetComposer { .. }
        | Command::FindInSession { .. }
        | Command::FindMentions { .. }
        // Card MOE-1224: the same, in a group chat; a new conversation is in a listed project or in the chats.
        | Command::GetGroup { .. }
        | Command::MarkHubSeen { .. }
        | Command::ReplyInGroup { .. }
        | Command::StartChat { .. }
        | Command::ListTasks { .. }
        | Command::ReadTaskOutput { .. }
        | Command::ListPlaces { .. }
        | Command::SymbolMap { .. }
        | Command::ForkSessionAt { .. }
        | Command::RewindSession { .. }
        | Command::RetryMessage { .. }
        | Command::EditMessage { .. }
        | Command::CancelTask { .. }
        | Command::CancelWatch { .. }
        | Command::ActOnQueued { .. }
        | Command::SetSessionModel { .. }
        | Command::SetPermMode { .. }
        // Card MOE-1509: who may tell an agent to change a file may change it.
        | Command::SaveSourceFile { .. }
        | Command::SetContract { .. }
        // Card MOE-1609: who may start a conversation here may say that it is here they start. It comes from a window on another computer.
        | Command::RunProjectHere { .. }
        | Command::ClearSession { .. }
        | Command::SendSuggestion { .. }
        | Command::AnswerPlan { .. }
        // Card MOE-1589: the same answer, on the page of the issue.
        | Command::AnswerDraft { .. }
        | Command::EditParts { .. }
        | Command::WakeSession { .. }
        | Command::MigrateSession { .. }
        // Card MOE-1105: the side panels, reads too, for the same reason: they show screens, commands, files and processes.
        | Command::ListTermTabs { .. }
        | Command::ReadTerm { .. }
        | Command::OpenTaskTerminal { .. }
        | Command::ListProjectTasks { .. }
        | Command::RunTask { .. }
        | Command::GetChanges { .. }
        | Command::GetFileDiff { .. }
        | Command::StageChanges { .. }
        | Command::CommitChanges { .. }
        | Command::PushChanges { .. }
        | Command::GetPullRequestPage { .. }
        | Command::ReviewChanges { .. }
        | Command::GetBlastRadius { .. }
        | Command::GetMachineUse
        | Command::MeasureDisk
        | Command::EndProcess { .. }
        | Command::RemoveWorktree { .. }
        | Command::RemoveSavedView { .. }
        // Card MOE-1444: a pinned program and what it writes of a listed project; who has no way to the computer turns it on too.
        | Command::SetCodeMap { .. }
        | Command::GetDesign { .. }
        | Command::RenderDesign { .. }
        | Command::GetDesignLayers { .. }
        | Command::PickDesignLayer { .. }
        | Command::AddDesignComment { .. }
        | Command::ReplyDesignComment { .. }
        | Command::ResolveDesignComment { .. }
        | Command::GetSideChat { .. }
        | Command::SendSideChat { .. }
        // Card MOE-1224: reading the settings shows accounts, folders and the rules' text.
        | Command::GetPreferences
        | Command::ListAccounts
        | Command::ListRuleFiles
        | Command::GetRuleFile { .. }
        // Card MOE-1224: they name the devices, the addresses and the other computers.
        | Command::GetRemoteAccess
        | Command::ListDeviceHistory { .. }
        | Command::ListConnections
        | Command::ListMachines
        | Command::ListPlugins
        // Card MOE-1610 (ADR 0238): every step of a move, the looks too: they show accounts, folders and commits, and the package has all of a
        // conversation. Who is not the one that began it is refused the package by the Host.
        | Command::ListMoves
        | Command::AskMove { .. }
        | Command::LookMove { .. }
        | Command::LeadMove { .. }
        | Command::LeaveMove { .. }
        | Command::PackMove { .. }
        | Command::ReadMove { .. }
        | Command::PutMove { .. }
        | Command::ReceiveMove { .. }
        | Command::CloseMove { .. }
        | Command::OpenMove { .. }
        | Command::SettleMove { .. }
        | Command::GiveUpMove { .. }
        | Command::DropMove { .. } => Need::Control,
        // Card MOE-1224: writing them (ADR 0049 section 7.12).
        Command::SetPreference { .. } | Command::EditAccounts { .. } | Command::EditBots { .. } | Command::EditPermissions { .. } | Command::SetRuleFile { .. } => Need::LocalOnly,
        // Card MOE-1224: opening the door, and who may come in. A device still takes another off, or itself, with `RevokeDevice` (ADR 0064).
        Command::SetRemoteAccess { .. } | Command::PairDevice { .. } | Command::StopPairing | Command::RevokeAllDevices | Command::SetWebAccess { .. } | Command::EditConnections { .. } | Command::TestConnection { .. } | Command::OfferThrough { .. } => Need::LocalOnly,
        // Card MOE-1224: a machine of the list gets the user's code, and a plugin runs with what it was given (ADR 0049 section 7.12).
        Command::EditMachines { .. } | Command::SetMachineSlots { .. } | Command::TestMachine { .. } | Command::GetMachineSetup { .. } => Need::LocalOnly,
        Command::SetPluginEnabled { .. } | Command::OpenPluginsFolder | Command::CreatePlugin { .. } => Need::LocalOnly,
        // Card MOE-1224: it writes a folder the caller names, and looks for programs on this computer.
        Command::PlanProject { .. } | Command::CreateProject { .. } | Command::GetProjectSetup { .. } => Need::LocalOnly,
        // Card MOE-1105: the prototype opens on the host's own screen, and what plugins draw is not for other devices yet (ADR 0049 section 2).
        Command::PreviewDesign { .. } | Command::GetPluginUi { .. } | Command::GetPluginView { .. } | Command::RunPluginAction { .. } | Command::PressAgentBand { .. } => Need::LocalOnly,
        // Card MOE-1105: the commands a project runs are its settings.
        Command::SetProjectTasks { .. } | Command::SetBlastRadius { .. } => Need::LocalOnly,
        // Settings writes (ADR 0049 section 7.12). `restart_app` and plugin management are not in the protocol at all.
        Command::SetAutopilot { .. } | Command::SetGate { .. } | Command::SetFsd { .. } | Command::SetCouncilPick { .. } | Command::SetMemberSkill { .. } | Command::SetMemberAsk { .. } => Need::LocalOnly,
        // Card #1125: the same, for the queue, the limits and the team.
        Command::SetStartQueue { .. } | Command::SetWorkerLimit { .. } | Command::SetGlobalWorkerLimit { .. } | Command::SetMachineWorkerLimit { .. } | Command::SetTeamPick { .. } => Need::LocalOnly,
        // Card #1125: what lands on the base branch, and the commands its gates run, are decided at the host itself.
        Command::IntegrateCard { .. } | Command::SetProjectRules { .. } | Command::SetBaseBranch { .. } => Need::LocalOnly,
        // Card #1125: it changes the engine new workers get, as `SetTeamPick` does.
        Command::MigrateSessions { .. } => Need::LocalOnly,
        // Card MOE-1160 (ADR 0146): what of the board leaves this computer, and with this computer's GitHub account.
        Command::SetGithubBoard { .. } | Command::PreviewGithubBoard { .. } | Command::SetCardPublic { .. } => Need::LocalOnly,
        // Card #1124: the project list, its names, icons, groups and order are settings; a new project is a folder outside the ones listed.
        Command::AddProject { .. } | Command::NewProject { .. } | Command::EditProject { .. } | Command::RemoveProject { .. } | Command::EditSidebar { .. } | Command::MoveSession { .. } => Need::LocalOnly,
        // Card #1124: deleting is for good, and a folder opens on the host's own screen.
        Command::DeleteSessions { .. } | Command::OpenFolder { .. } => Need::LocalOnly,
        // Card #1150: where a project's tasks run and its memory are settings; an artifact opens on the host's own screen.
        Command::SetTaskPlace { .. } | Command::RememberRule { .. } | Command::OpenArtifact { .. } => Need::LocalOnly,
    }
}

/// Why a command is refused for this scope, or `None` when it may go on.
pub fn refusal(scope: Scope, c: &Command) -> Option<String> {
    match (need(c), scope) {
        (Need::LocalOnly, _) => Some(format!("{} is available only on the host itself", c.kind())),
        (Need::Control, Scope::Read) => Some(format!("{} needs the control scope; this device is read-only", c.kind())),
        _ => None,
    }
}

/// A piece of a package after the first (card MOE-1610): the line of the first stands for all of them in the history, which would have nothing else.
pub fn goes_on(c: &Command) -> bool {
    matches!(c, Command::ReadMove { offset, .. } | Command::PutMove { offset, .. } if *offset > 0)
}

/// The directory a command asks for, when it names one a remote client may not pick freely (ADR 0049 section 7.12: free-form `cwd`).
pub fn cwd_of(c: &Command) -> Option<&str> {
    match c {
        Command::NewSession { cwd, .. } => Some(cwd),
        Command::TermOpen { cwd: Some(cwd), .. } => Some(cwd),
        _ => None,
    }
}

/// Where the command acts, for the audit log: a session key, a card, a port, a terminal tab. Never message text.
pub fn target_of(c: &Command) -> Option<String> {
    match c {
        Command::GetSession { session_id, .. }
        | Command::GetTranscriptPage { session_id, .. }
        | Command::GetSessionDigest { session_id }
        | Command::Send { session_id, .. }
        | Command::Steer { session_id, .. }
        | Command::Cancel { session_id }
        | Command::AnswerPermission { session_id, .. }
        | Command::Stop { session_id, .. }
        | Command::Archive { session_id, .. }
        | Command::ExportSession { session_id }
        | Command::RenameSession { session_id, .. }
        | Command::ForkSession { session_id }
        | Command::MoveSession { session_id, .. }
        | Command::PromoteOrchestrator { session_id, .. }
        | Command::OpenFolder { session_id, .. }
        | Command::GetComposer { session_id }
        | Command::FindInSession { session_id, .. }
        | Command::FindMentions { session_id, .. }
        | Command::GetGroup { session_id }
        | Command::MarkHubSeen { session_id, .. }
        | Command::ReplyInGroup { session_id, .. }
        | Command::ListTasks { session_id }
        | Command::SymbolMap { session_id }
        | Command::ForkSessionAt { session_id, .. }
        | Command::RewindSession { session_id, .. }
        | Command::RetryMessage { session_id, .. }
        | Command::EditMessage { session_id, .. }
        | Command::OpenArtifact { session_id, .. }
        | Command::CancelWatch { session_id, .. }
        | Command::ActOnQueued { session_id, .. }
        | Command::SetSessionModel { session_id, .. }
        | Command::SetPermMode { session_id, .. }
        | Command::SetContract { session_id, .. }
        | Command::ClearSession { session_id }
        | Command::RememberRule { session_id, .. }
        | Command::SendSuggestion { session_id, .. }
        | Command::AnswerPlan { session_id, .. }
        | Command::WakeSession { session_id }
        | Command::MigrateSession { session_id, .. }
        | Command::TermOpen { session_id: Some(session_id), .. }
        | Command::ListTermTabs { session_id }
        | Command::RunTask { session_id, .. }
        | Command::GetChanges { session_id }
        | Command::GetFileDiff { session_id, .. }
        | Command::StageChanges { session_id, .. }
        | Command::CommitChanges { session_id, .. }
        | Command::PushChanges { session_id }
        | Command::GetPullRequestPage { session_id }
        | Command::ReviewChanges { session_id, .. }
        | Command::GetSideChat { session_id }
        | Command::SendSideChat { session_id, .. }
        | Command::PressAgentBand { session_id, .. }
        | Command::AskMove { session_id }
        | Command::LeaveMove { session_id, .. }
        | Command::GetBlastRadius { session_id } => Some(format!("session:{session_id}")),
        Command::CancelTask { task, .. } | Command::ReadTaskOutput { task, .. } | Command::OpenTaskTerminal { task, .. } => Some(format!("task:{task}")),
        Command::ListDir { path } => Some(format!("cwd:{path}")),
        Command::DeleteSessions { session_ids } => Some(format!("session:{}", session_ids.join(","))),
        Command::AddProject { path: project }
        | Command::NewProject { path: project }
        | Command::StartOrchestrator { project }
        | Command::EditProject { project, .. }
        | Command::RemoveProject { project }
        | Command::SwitchBranch { project, .. }
        | Command::ListPlaces { project }
        | Command::SetTaskPlace { project, .. }
        | Command::RunProjectHere { project, .. }
        | Command::ListBranches { project }
        | Command::CreateBundle { project, .. }
        | Command::ListDesignFrames { project }
        | Command::ListDesignFiles { project }
        | Command::ListWatchers { project }
        | Command::WatchPr { project, .. }
        | Command::GetBoardSettings { project }
        | Command::SetStartQueue { project, .. }
        | Command::SetWorkerLimit { project, .. }
        | Command::SetTeamPick { project, .. }
        | Command::ListCouncilDecisions { project }
        | Command::GetProjectRules { project }
        | Command::SetProjectRules { project, .. }
        | Command::ListAdrs { project }
        | Command::GetAdr { project, .. }
        | Command::GetDiary { project }
        | Command::ListProjectFiles { project, .. }
        | Command::GetProjectFile { project, .. }
        | Command::GetSourceFile { project, .. }
        | Command::SaveSourceFile { project, .. }
        | Command::FindSymbols { project, .. }
        | Command::GetCodeMap { project, .. }
        | Command::GetSymbol { project, .. }
        | Command::SetCodeMap { project, .. }
        | Command::ListWorktrees { project }
        | Command::ListSavedViews { project }
        | Command::GetSavedView { project, .. }
        | Command::RemoveSavedView { project, .. }
        | Command::SetBaseBranch { project, .. }
        | Command::MigrateSessions { project, .. }
        | Command::GetGithubBoard { project }
        | Command::SetGithubBoard { project, .. }
        | Command::PreviewGithubBoard { project }
        | Command::ListProjectTasks { project }
        | Command::GetDesign { project, .. }
        | Command::RenderDesign { project, .. }
        | Command::GetDesignLayers { project, .. }
        | Command::PickDesignLayer { project, .. }
        | Command::AddDesignComment { project, .. }
        | Command::ReplyDesignComment { project, .. }
        | Command::ResolveDesignComment { project, .. }
        | Command::PreviewDesign { project, .. }
        | Command::SetProjectTasks { project, .. } => Some(format!("project:{project}")),
        Command::OpenDesignFile { project, path, .. } | Command::SaveDesignFile { project, path, .. } => Some(format!("project:{project} file:{}", path.chars().take(200).collect::<String>())),
        Command::SetMachineWorkerLimit { machine, .. } => Some(format!("machine:{machine}")),
        Command::DismissNotice { owner, id } | Command::ActNotice { owner, id, .. } => Some(format!("notice:{owner}/{id}")),
        Command::GetCard { card, .. }
        | Command::MoveCard { card, .. }
        | Command::DecideCard { card, .. }
        | Command::AcknowledgeConsequences { card, .. }
        | Command::AnswerDraft { card, .. }
        | Command::EditParts { card, .. }
        | Command::GetCardLog { card }
        | Command::GetCardTalk { card }
        | Command::GetCardReviews { card }
        | Command::GetCardChanges { card }
        | Command::GetCardDiff { card, .. }
        | Command::GetTestLog { card, .. }
        | Command::RefuseCard { card, .. }
        | Command::CommentCard { card, .. }
        | Command::RetryComment { card, .. }
        | Command::MarkCardMember { card, .. }
        | Command::EditCard { card, .. }
        | Command::EditBundle { bundle: card, .. }
        | Command::LinkDesign { card, .. }
        | Command::MarkDesignSeen { card }
        | Command::StartCard { card }
        | Command::QueueCard { card, .. }
        | Command::StopCard { card, .. }
        | Command::IntegrateCard { card }
        | Command::SetCardPublic { card, .. }
        | Command::RemoveWorktree { card } => Some(format!("card:{card}")),
        Command::OpenStream { kind: Some(kind), .. } => Some(format!("stream:{kind}")),
        Command::OpenStream { port, .. } | Command::ForwardPort { port } | Command::UnforwardPort { port } => Some(format!("port:{port}")),
        Command::CloseStream { stream } | Command::StreamCredit { stream, .. } => Some(format!("stream:{stream}")),
        Command::CloseView { view } | Command::ActOnView { view, .. } | Command::ShareView { view, .. } | Command::PassTurn { view, .. } => Some(format!("view:{view}")),
        Command::TermInput { tab, .. } | Command::TermResize { tab, .. } | Command::TermClose { tab } | Command::ReadTerm { tab, .. } => Some(format!("tab:{tab}")),
        Command::RevokeDevice { device_id } | Command::GrantScope { device_id, .. } => Some(format!("device:{device_id}")),
        Command::NewSession { cwd, .. } => Some(format!("cwd:{cwd}")),
        Command::TermOpen { cwd, .. } => cwd.as_ref().map(|c| format!("cwd:{c}")),
        Command::CouncilOverturn { decision } => Some(format!("decision:{decision}")),
        Command::GetPluginView { plugin, .. } | Command::RunPluginAction { plugin, .. } => Some(format!("plugin:{plugin}")),
        Command::GetRuleFile { path } | Command::SetRuleFile { path, .. } => Some(format!("file:{path}")),
        Command::StartChat { project: Some(project), .. } | Command::GetProjectSetup { project } | Command::SetMemberSkill { project, .. } | Command::SetMemberAsk { project, .. } => Some(format!("project:{project}")),
        Command::CreateProject { parent, name, .. } => Some(format!("project:{parent}/{name}")),
        Command::PairDevice { scope, .. } => Some(format!("scope:{scope}")),
        Command::SetRemoteAccess { on } => Some(format!("on:{on}")),
        Command::EditConnections { edit: ConnectionEdit::Save { address, .. } | ConnectionEdit::Remove { address } } | Command::TestConnection { address } => Some(format!("connection:{address}")),
        Command::EditMachines { edit: MachineEdit::Add { machine } | MachineEdit::Edit { to: machine, .. } | MachineEdit::Remove { machine } } => Some(format!("machine:{}", machine.name)),
        Command::SetMachineSlots { machine, .. } | Command::TestMachine { machine } | Command::GetMachineSetup { machine } => Some(format!("machine:{machine}")),
        Command::SetPluginEnabled { name, .. } | Command::CreatePlugin { name } => Some(format!("plugin:{name}")),
        Command::EndProcess { pid, .. } => Some(format!("process:{pid}")),
        Command::PauseWatcher { id, .. } | Command::RemoveWatcher { id } => Some(format!("watcher:{id}")),
        Command::LeadMove { id, .. }
        | Command::PackMove { id }
        | Command::ReadMove { id, .. }
        | Command::PutMove { id, .. }
        | Command::ReceiveMove { id, .. }
        | Command::OpenMove { id, .. }
        | Command::SettleMove { id }
        | Command::GiveUpMove { id }
        | Command::DropMove { id, .. } => Some(format!("move:{}", id.chars().take(40).collect::<String>())),
        Command::CloseMove { receipt } => Some(format!("move:{}", receipt.id.chars().take(40).collect::<String>())),
        Command::UploadChunk { upload_id, .. } | Command::UploadFinish { upload_id, .. } => Some(format!("upload:{upload_id}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_only_commands_are_refused_for_every_scope_and_control_ones_for_read() {
        let set = Command::SetGate { on: true };
        assert!(refusal(Scope::Control, &set).is_some() && refusal(Scope::Read, &set).is_some());
        let send = Command::Send { session_id: "s".into(), message: "m".into(), priority: None, images: vec![], files: vec![], uploads: vec![] };
        assert!(refusal(Scope::Control, &send).is_none());
        assert!(refusal(Scope::Read, &send).unwrap().contains("control scope"));
        assert!(refusal(Scope::Read, &Command::Ping).is_none() && refusal(Scope::Read, &Command::ListSessions { all: None, status: None, project: None, session_id: None }).is_none());
        for t in [Command::UploadBlob { mime: "image/png".into(), data: "aGk=".into() }, Command::UploadFile { name: "a".into(), mime: "x/y".into(), data: "aGk=".into() }, Command::UploadChunk { upload_id: "u".into(), index: 0, data: "aGk=".into() }, Command::UploadFinish { upload_id: "u".into(), name: "a".into(), mime: "x/y".into(), chunks: 1, size: 2, sha256: "0".repeat(64), image: false }, Command::GetBlob { sha256: "0".repeat(64), session_id: None, path: None }, Command::GetBlob { sha256: String::new(), session_id: Some("k".into()), path: Some("a.3mf".into()) }] {
            assert!(refusal(Scope::Read, &t).is_some() && refusal(Scope::Control, &t).is_none(), "blobs in both directions need control: {t:?}");
        }
        for t in [Command::TermOpen { session_id: None, cwd: None, title: None }, Command::ForwardPort { port: 3000 }, Command::OpenStream { port: 1, kind: None }] {
            assert!(refusal(Scope::Read, &t).is_some(), "terminals and ports need control: {t:?}");
        }
    }

    /// Card #1125, one line per command: what each scope may do on the board, and what the audit log names.
    #[test]
    fn the_board_commands_are_read_control_or_only_for_the_host_itself() {
        let project = || "/work/demo".to_string();
        let read = [
            (Command::GetCardLog { card: 7 }, "card:7"),
            (Command::GetCardTalk { card: 7 }, "card:7"),
            (Command::GetCardReviews { card: 7 }, "card:7"),
            (Command::ListDesignFrames { project: project() }, "project:/work/demo"),
            (Command::ListWatchers { project: project() }, "project:/work/demo"),
            (Command::GetBoardSettings { project: project() }, "project:/work/demo"),
            (Command::ListCouncilDecisions { project: project() }, "project:/work/demo"),
            (Command::GetProjectRules { project: project() }, "project:/work/demo"),
            (Command::ListAdrs { project: project() }, "project:/work/demo"),
            (Command::GetAdr { project: project(), number: 7 }, "project:/work/demo"),
            (Command::GetDiary { project: project() }, "project:/work/demo"),
            (Command::ListProjectFiles { project: project(), copy: None }, "project:/work/demo"),
            (Command::GetSourceFile { project: project(), copy: Some("card-7".into()), path: "src/a.rs".into() }, "project:/work/demo"),
            (Command::GetProjectFile { project: project(), path: "docs/plan.md".into() }, "project:/work/demo"),
            (Command::FindSymbols { project: project(), query: "price".into() }, "project:/work/demo"),
            (Command::GetCodeMap { project: project(), query: "price".into(), kind: None }, "project:/work/demo"),
            (Command::GetSymbol { project: project(), id: "function:1".into() }, "project:/work/demo"),
            (Command::ListWorktrees { project: project() }, "project:/work/demo"),
            (Command::ListSavedViews { project: project() }, "project:/work/demo"),
            (Command::GetSavedView { project: project(), id: 7 }, "project:/work/demo"),
            (Command::GetGithubBoard { project: project() }, "project:/work/demo"),
        ];
        let control = [
            (Command::EditCard { card: 7, title: None, spec: Some("SECRET".into()), urgent: None, depends_on: None, model: None, agent: None }, "card:7"),
            (Command::CreateBundle { project: project(), title: "t".into(), spec: String::new(), cards: vec![7] }, "project:/work/demo"),
            (Command::EditBundle { bundle: 9, add: vec![7], remove: vec![], note: None }, "card:9"),
            (Command::LinkDesign { card: 7, design: vec![] }, "card:7"),
            (Command::MarkDesignSeen { card: 7 }, "card:7"),
            (Command::WatchPr { project: project(), url: "owner/repo#7".into(), triggers: vec![] }, "project:/work/demo"),
            (Command::PauseWatcher { id: "w".into(), paused: true }, "watcher:w"),
            (Command::RemoveWatcher { id: "w".into() }, "watcher:w"),
            (Command::StartCard { card: 7 }, "card:7"),
            (Command::QueueCard { card: 7, position: None }, "card:7"),
            (Command::StopCard { card: 7, reason: Some("SECRET".into()) }, "card:7"),
            (Command::SetCodeMap { project: project(), on: true }, "project:/work/demo"),
            (Command::SaveSourceFile { project: project(), copy: None, path: "src/a.rs".into(), opened: "a".into(), text: "b".into() }, "project:/work/demo"),
        ];
        let host = [
            (Command::SetStartQueue { project: project(), on: true }, "project:/work/demo"),
            (Command::SetWorkerLimit { project: project(), limit: 3 }, "project:/work/demo"),
            (Command::SetTeamPick { project: project(), role: "worker".into(), agent: None, model: None, grade: None }, "project:/work/demo"),
            (Command::SetMachineWorkerLimit { machine: "devbox".into(), limit: 6 }, "machine:devbox"),
            (Command::IntegrateCard { card: 7 }, "card:7"),
            (Command::SetProjectRules { project: project(), text: "SECRET".into() }, "project:/work/demo"),
            (Command::SetBaseBranch { project: project(), branch: "SECRET".into() }, "project:/work/demo"),
            (Command::MigrateSessions { project: project(), scope: moe_proto::MigrateScope::All, agent: "claude".into(), model: None }, "project:/work/demo"),
            (Command::SetGithubBoard { project: project(), board: moe_proto::GithubBoard { repo: "SECRET".into(), ..Default::default() } }, "project:/work/demo"),
            (Command::PreviewGithubBoard { project: project() }, "project:/work/demo"),
            (Command::SetCardPublic { card: 7, public: true }, "card:7"),
        ];
        assert_eq!(need(&Command::SetGlobalWorkerLimit { limit: 4 }), Need::LocalOnly);
        assert_eq!(need(&Command::ListMachineWorkers), Need::Read);
        assert_eq!(need(&Command::ListEngines), Need::Read);
        for (needs, list) in [(Need::Read, &read[..]), (Need::Control, &control[..]), (Need::LocalOnly, &host[..])] {
            for (c, target) in list {
                assert_eq!((need(c), target_of(c).as_deref()), (needs, Some(*target)), "{c:?}");
                assert_eq!((refusal(Scope::Read, c).is_none(), refusal(Scope::Control, c).is_none()), (needs == Need::Read, needs != Need::LocalOnly), "{c:?}");
            }
        }
    }

    #[test]
    fn the_target_never_holds_message_text() {
        let send = Command::Send { session_id: "s1".into(), message: "SECRET TEXT".into(), priority: None, images: vec![], files: vec![], uploads: vec![] };
        assert_eq!(target_of(&send).as_deref(), Some("session:s1"));
    }
}
