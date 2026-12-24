//! What a device may do (ADR 0049 sections 7.11 and 7.12, amended by ADR 0064: a paired device is `control` unless it was paired `--read`).
//!
//! The match on [`Command`] has no wildcard: a new command does not compile until someone decides what it needs.

use moe_proto::Command;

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
        | Command::AcknowledgeConsequences { .. }
        | Command::CouncilOverturn { .. }
        | Command::TermOpen { .. }
        | Command::TermInput { .. }
        | Command::TermResize { .. }
        | Command::TermClose { .. }
        | Command::ForwardPort { .. }
        | Command::UnforwardPort { .. }
        | Command::RevokeDevice { .. }
        | Command::GrantScope { .. }
        // Card #1150: the conversation and the composer, reads too: they show folders, logs, accounts and machines a `--read` device never saw.
        | Command::ListDir { .. }
        | Command::GetComposer { .. }
        | Command::FindInSession { .. }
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
        | Command::ClearSession { .. }
        | Command::SendSuggestion { .. }
        | Command::WakeSession { .. }
        | Command::MigrateSession { .. } => Need::Control,
        // Settings writes (ADR 0049 section 7.12). `restart_app`, `integrate` and plugin management are not in the protocol at all.
        Command::SetAutopilot { .. } | Command::SetGate { .. } | Command::SetFsd { .. } | Command::SetCouncilPick { .. } => Need::LocalOnly,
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
        | Command::ClearSession { session_id }
        | Command::RememberRule { session_id, .. }
        | Command::SendSuggestion { session_id, .. }
        | Command::WakeSession { session_id }
        | Command::MigrateSession { session_id, .. } => Some(format!("session:{session_id}")),
        Command::CancelTask { task, .. } | Command::ReadTaskOutput { task, .. } => Some(format!("task:{task}")),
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
        | Command::ListBranches { project } => Some(format!("project:{project}")),
        Command::DismissNotice { owner, id } | Command::ActNotice { owner, id, .. } => Some(format!("notice:{owner}/{id}")),
        Command::GetCard { card, .. } | Command::MoveCard { card, .. } | Command::DecideCard { card, .. } | Command::AcknowledgeConsequences { card, .. } => Some(format!("card:{card}")),
        Command::OpenStream { kind: Some(kind), .. } => Some(format!("stream:{kind}")),
        Command::OpenStream { port, .. } | Command::ForwardPort { port } | Command::UnforwardPort { port } => Some(format!("port:{port}")),
        Command::CloseStream { stream } | Command::StreamCredit { stream, .. } => Some(format!("stream:{stream}")),
        Command::TermInput { tab, .. } | Command::TermResize { tab, .. } | Command::TermClose { tab } => Some(format!("tab:{tab}")),
        Command::RevokeDevice { device_id } | Command::GrantScope { device_id, .. } => Some(format!("device:{device_id}")),
        Command::NewSession { cwd, .. } => Some(format!("cwd:{cwd}")),
        Command::TermOpen { cwd, .. } => cwd.as_ref().map(|c| format!("cwd:{c}")),
        Command::CouncilOverturn { decision } => Some(format!("decision:{decision}")),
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
        for t in [Command::TermOpen { cwd: None, title: None }, Command::ForwardPort { port: 3000 }, Command::OpenStream { port: 1, kind: None }] {
            assert!(refusal(Scope::Read, &t).is_some(), "terminals and ports need control: {t:?}");
        }
    }

    #[test]
    fn the_target_never_holds_message_text() {
        let send = Command::Send { session_id: "s1".into(), message: "SECRET TEXT".into(), priority: None, images: vec![], files: vec![], uploads: vec![] };
        assert_eq!(target_of(&send).as_deref(), Some("session:s1"));
    }
}
