//! The typed answer to every command (ADR 0058). [`Reply`] mirrors [`crate::Command`]: one variant per
//! answer shape, each a named struct, so the caller never sees a JSON value. On the wire a reply is
//! `{"id":..,"kind":"send","data":{..}}` inside the `result` event; the payload shapes are the ones the
//! host built with `json!` before, so nothing a reader of them relied on moved.

use serde::{Deserialize, Serialize};

use crate::board::{
    Adrs, BoardSettings, CardChanges, CardLog, CardReviews, CardStart, CardTalk, CouncilDecisions, DesignFiles, DesignFrames, DesignOpened, Diary, GithubPreview,
    GithubStatus, MachineWorkersList, Migrating, ProjectFiles, ProjectRules, SavedSteps, SavedViews, SourceFile, Symbols, TestLog, Watchers, Worktrees,
};
use crate::code_map::{CodeMap, SymbolUses};
use crate::devices::{Connections, DeviceHistory, PairingCode, Peers, RemoteAccess};
use crate::group::{Group, ProjectCreated, ProjectPlan, ProjectSetup};
use crate::machines::{MachineSetup, MachineTest, Machines, PluginCreated, Plugins};
use crate::moving::{MoveAsked, MoveDropped, MoveHeld, MoveLook, MovePackage, MovePiece, MoveProof, MoveReceipt, Moves};
use crate::panels::{BlastRadius, Changes, Design, DesignComments, DesignImage, DesignLayers, DiskSizes, FileDiff, MachineUse, PluginActed, PluginUi, PluginView, ProcessEnded, ProjectTasksReply, PullRequestPage, SideChat, TaskStarted, TermScreen, TermTabs};
use crate::prefs::{Accounts, Preferences, RuleFileText, RuleFiles};
use crate::{CardView, Composer, Draft, Engines, FoundItems, Item, Lane, Mentions, Places, ProtoError, SessionInfo, SettingsValues, TaskOutput, TasksReply};

/// What a command answers with. `kind` is the answer's shape, not the command's name: `send` and `steer`
/// both answer [`Reply::Delivered`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum Reply {
    Projects(ProjectsReply),
    Sessions(SessionsReply),
    Session(SessionReply),
    TranscriptPage(TranscriptPage),
    SessionDigest(SessionDigest),
    SearchHits(SearchHits),
    BoardSnapshot(BoardSnapshotReply),
    Card(Box<CardView>),
    DirListing(DirListing),
    Blob(BlobData),
    SessionStarted(SessionStarted),
    Delivered(Delivered),
    Message(MessageReply),
    Answered(Answered),
    Archived(Archived),
    BlobStored(BlobStored),
    Moved(Moved),
    CardNote(CardNote),
    Settings(SettingsValues),
    Overturned(Overturned),
    TermOpened(TermOpened),
    StreamOpened(StreamOpened),
    Views(ViewsReply),
    Devices(DevicesReply),
    Markdown(Markdown),
    Branches(BranchesReply),
    Notices(NoticesReply),
    CardLog(CardLog),
    CardTalk(CardTalk),
    CardReviews(CardReviews),
    CardChanges(CardChanges),
    TestLog(TestLog),
    DesignFrames(DesignFrames),
    DesignFiles(DesignFiles),
    DesignOpened(DesignOpened),
    Watchers(Watchers),
    BoardSettings(BoardSettings),
    CardStart(CardStart),
    CouncilDecisions(CouncilDecisions),
    ProjectRules(ProjectRules),
    Adrs(Adrs),
    Diary(Diary),
    ProjectFiles(ProjectFiles),
    Symbols(Symbols),
    CodeMap(CodeMap),
    SymbolUses(SymbolUses),
    Worktrees(Worktrees),
    SourceFile(SourceFile),
    SavedViews(SavedViews),
    SavedSteps(SavedSteps),
    Migrating(Migrating),
    GithubStatus(GithubStatus),
    GithubPreview(GithubPreview),
    MachineWorkers(MachineWorkersList),
    Engines(Engines),
    /// The command had nothing to report (it was done).
    Ack,
    /// The answer to `Ping`.
    Pong,
    Composer(Composer),
    FoundItems(FoundItems),
    Mentions(Mentions),
    SessionTasks(TasksReply),
    TaskOutput(TaskOutput),
    Places(Places),
    Draft(Draft),
    TermTabs(TermTabs),
    TermScreen(TermScreen),
    ProjectTasks(ProjectTasksReply),
    TaskStarted(TaskStarted),
    Changes(Changes),
    FileDiff(FileDiff),
    PullRequestPage(PullRequestPage),
    BlastRadius(BlastRadius),
    MachineUse(MachineUse),
    DiskSizes(DiskSizes),
    ProcessEnded(ProcessEnded),
    Design(Design),
    DesignImage(DesignImage),
    DesignLayers(DesignLayers),
    DesignComments(DesignComments),
    PluginUi(PluginUi),
    PluginView(PluginView),
    PluginActed(PluginActed),
    SideChat(SideChat),
    Preferences(Preferences),
    Accounts(Accounts),
    RuleFiles(RuleFiles),
    RuleFile(RuleFileText),
    RemoteAccess(RemoteAccess),
    PairingCode(PairingCode),
    DeviceHistory(DeviceHistory),
    Connections(Connections),
    Peers(Peers),
    Machines(Machines),
    MachineTest(MachineTest),
    MachineSetup(MachineSetup),
    Plugins(Plugins),
    PluginCreated(PluginCreated),
    Group(Group),
    ProjectPlan(ProjectPlan),
    ProjectCreated(ProjectCreated),
    ProjectSetup(ProjectSetup),
    Moves(Moves),
    MoveAsked(MoveAsked),
    MoveLook(MoveLook),
    MovePackage(MovePackage),
    MovePiece(MovePiece),
    MoveHeld(MoveHeld),
    MoveReceipt(MoveReceipt),
    MoveProof(MoveProof),
    MoveDropped(MoveDropped),
    /// An answer shape from a newer daemon, or a `result` from before replies were typed.
    #[serde(other)]
    Unknown,
}

impl Reply {
    /// Every `kind` string, in declaration order. Golden fixtures cover each one.
    pub const KINDS: &'static [&'static str] = &[
        "projects",
        "sessions",
        "session",
        "transcript_page",
        "session_digest",
        "search_hits",
        "board_snapshot",
        "card",
        "dir_listing",
        "blob",
        "session_started",
        "delivered",
        "message",
        "answered",
        "archived",
        "blob_stored",
        "moved",
        "card_note",
        "settings",
        "overturned",
        "term_opened",
        "stream_opened",
        "views",
        "devices",
        "markdown",
        "branches",
        "notices",
        "card_log",
        "card_reviews",
        "card_changes",
        "test_log",
        "card_talk",
        "design_frames",
        "design_files",
        "design_opened",
        "watchers",
        "board_settings",
        "card_start",
        "council_decisions",
        "project_rules",
        "adrs",
        "diary",
        "project_files",
        "symbols",
        "code_map",
        "symbol_uses",
        "worktrees",
        "source_file",
        "saved_views",
        "saved_steps",
        "migrating",
        "github_status",
        "github_preview",
        "machine_workers",
        "engines",
        "ack",
        "pong",
        "composer",
        "found_items",
        "mentions",
        "session_tasks",
        "task_output",
        "places",
        "draft",
        "term_tabs",
        "term_screen",
        "project_tasks",
        "task_started",
        "changes",
        "file_diff",
        "pull_request_page",
        "blast_radius",
        "machine_use",
        "disk_sizes",
        "process_ended",
        "design",
        "design_image",
        "design_layers",
        "design_comments",
        "plugin_ui",
        "plugin_view",
        "plugin_acted",
        "side_chat",
        "preferences",
        "accounts",
        "rule_files",
        "rule_file",
        "remote_access",
        "pairing_code",
        "device_history",
        "connections",
        "peers",
        "machines",
        "machine_test",
        "machine_setup",
        "plugins",
        "plugin_created",
        "group",
        "project_plan",
        "project_created",
        "project_setup",
        "moves",
        "move_asked",
        "move_look",
        "move_package",
        "move_piece",
        "move_held",
        "move_receipt",
        "move_proof",
        "move_dropped",
        "unknown",
    ];

    /// The wire `kind`. No wildcard: a new variant fails to compile until it is named here and in [`Self::KINDS`].
    pub fn kind(&self) -> &'static str {
        match self {
            Reply::Projects(_) => "projects",
            Reply::Sessions(_) => "sessions",
            Reply::Session(_) => "session",
            Reply::TranscriptPage(_) => "transcript_page",
            Reply::SessionDigest(_) => "session_digest",
            Reply::SearchHits(_) => "search_hits",
            Reply::BoardSnapshot(_) => "board_snapshot",
            Reply::Card(_) => "card",
            Reply::DirListing(_) => "dir_listing",
            Reply::Blob(_) => "blob",
            Reply::SessionStarted(_) => "session_started",
            Reply::Delivered(_) => "delivered",
            Reply::Message(_) => "message",
            Reply::Answered(_) => "answered",
            Reply::Archived(_) => "archived",
            Reply::BlobStored(_) => "blob_stored",
            Reply::Moved(_) => "moved",
            Reply::CardNote(_) => "card_note",
            Reply::Settings(_) => "settings",
            Reply::Overturned(_) => "overturned",
            Reply::TermOpened(_) => "term_opened",
            Reply::StreamOpened(_) => "stream_opened",
            Reply::Views(_) => "views",
            Reply::Devices(_) => "devices",
            Reply::Markdown(_) => "markdown",
            Reply::Branches(_) => "branches",
            Reply::Notices(_) => "notices",
            Reply::CardLog(_) => "card_log",
            Reply::CardTalk(_) => "card_talk",
            Reply::CardReviews(_) => "card_reviews",
            Reply::CardChanges(_) => "card_changes",
            Reply::TestLog(_) => "test_log",
            Reply::DesignFrames(_) => "design_frames",
            Reply::DesignFiles(_) => "design_files",
            Reply::DesignOpened(_) => "design_opened",
            Reply::Watchers(_) => "watchers",
            Reply::BoardSettings(_) => "board_settings",
            Reply::CardStart(_) => "card_start",
            Reply::CouncilDecisions(_) => "council_decisions",
            Reply::ProjectRules(_) => "project_rules",
            Reply::Adrs(_) => "adrs",
            Reply::Diary(_) => "diary",
            Reply::ProjectFiles(_) => "project_files",
            Reply::Symbols(_) => "symbols",
            Reply::CodeMap(_) => "code_map",
            Reply::SymbolUses(_) => "symbol_uses",
            Reply::Worktrees(_) => "worktrees",
            Reply::SourceFile(_) => "source_file",
            Reply::SavedViews(_) => "saved_views",
            Reply::SavedSteps(_) => "saved_steps",
            Reply::Migrating(_) => "migrating",
            Reply::GithubStatus(_) => "github_status",
            Reply::GithubPreview(_) => "github_preview",
            Reply::MachineWorkers(_) => "machine_workers",
            Reply::Engines(_) => "engines",
            Reply::Ack => "ack",
            Reply::Pong => "pong",
            Reply::Composer(_) => "composer",
            Reply::FoundItems(_) => "found_items",
            Reply::Mentions(_) => "mentions",
            Reply::SessionTasks(_) => "session_tasks",
            Reply::TaskOutput(_) => "task_output",
            Reply::Places(_) => "places",
            Reply::Draft(_) => "draft",
            Reply::TermTabs(_) => "term_tabs",
            Reply::TermScreen(_) => "term_screen",
            Reply::ProjectTasks(_) => "project_tasks",
            Reply::TaskStarted(_) => "task_started",
            Reply::Changes(_) => "changes",
            Reply::FileDiff(_) => "file_diff",
            Reply::PullRequestPage(_) => "pull_request_page",
            Reply::BlastRadius(_) => "blast_radius",
            Reply::MachineUse(_) => "machine_use",
            Reply::DiskSizes(_) => "disk_sizes",
            Reply::ProcessEnded(_) => "process_ended",
            Reply::Design(_) => "design",
            Reply::DesignImage(_) => "design_image",
            Reply::DesignLayers(_) => "design_layers",
            Reply::DesignComments(_) => "design_comments",
            Reply::PluginUi(_) => "plugin_ui",
            Reply::PluginView(_) => "plugin_view",
            Reply::PluginActed(_) => "plugin_acted",
            Reply::SideChat(_) => "side_chat",
            Reply::Preferences(_) => "preferences",
            Reply::Accounts(_) => "accounts",
            Reply::RuleFiles(_) => "rule_files",
            Reply::RuleFile(_) => "rule_file",
            Reply::RemoteAccess(_) => "remote_access",
            Reply::PairingCode(_) => "pairing_code",
            Reply::DeviceHistory(_) => "device_history",
            Reply::Connections(_) => "connections",
            Reply::Peers(_) => "peers",
            Reply::Machines(_) => "machines",
            Reply::MachineTest(_) => "machine_test",
            Reply::MachineSetup(_) => "machine_setup",
            Reply::Plugins(_) => "plugins",
            Reply::PluginCreated(_) => "plugin_created",
            Reply::Group(_) => "group",
            Reply::ProjectPlan(_) => "project_plan",
            Reply::ProjectCreated(_) => "project_created",
            Reply::ProjectSetup(_) => "project_setup",
            Reply::Moves(_) => "moves",
            Reply::MoveAsked(_) => "move_asked",
            Reply::MoveLook(_) => "move_look",
            Reply::MovePackage(_) => "move_package",
            Reply::MovePiece(_) => "move_piece",
            Reply::MoveHeld(_) => "move_held",
            Reply::MoveReceipt(_) => "move_receipt",
            Reply::MoveProof(_) => "move_proof",
            Reply::MoveDropped(_) => "move_dropped",
            Reply::Unknown => "unknown",
        }
    }

    /// Converts to the payload the caller expects, or says what came instead (a typed error, not text to parse).
    pub fn into_response<R: Response>(self) -> Result<R, ProtoError> {
        let kind = self.kind();
        R::from_reply(self).ok_or_else(|| ProtoError::new(crate::ErrorCode::Internal, format!("expected a {} reply, got {kind}", R::KIND)))
    }
}

/// A payload type that is one variant of [`Reply`]: what `call::<R>` returns for the commands that answer it.
pub trait Response: Sized {
    /// The `kind` of the variant, for the mismatch message.
    const KIND: &'static str;
    fn from_reply(reply: Reply) -> Option<Self>;
}

macro_rules! responses {
    ($($variant:ident($ty:ty) = $kind:literal),* $(,)?) => {$(
        impl Response for $ty {
            const KIND: &'static str = $kind;
            fn from_reply(reply: Reply) -> Option<Self> {
                match reply {
                    Reply::$variant(v) => Some(v),
                    _ => None,
                }
            }
        }
        impl From<$ty> for Reply {
            fn from(v: $ty) -> Reply {
                Reply::$variant(v)
            }
        }
    )*};
}

responses! {
    Projects(ProjectsReply) = "projects",
    Sessions(SessionsReply) = "sessions",
    Session(SessionReply) = "session",
    TranscriptPage(TranscriptPage) = "transcript_page",
    SessionDigest(SessionDigest) = "session_digest",
    SearchHits(SearchHits) = "search_hits",
    BoardSnapshot(BoardSnapshotReply) = "board_snapshot",
    DirListing(DirListing) = "dir_listing",
    Blob(BlobData) = "blob",
    SessionStarted(SessionStarted) = "session_started",
    Delivered(Delivered) = "delivered",
    Message(MessageReply) = "message",
    Answered(Answered) = "answered",
    Archived(Archived) = "archived",
    BlobStored(BlobStored) = "blob_stored",
    Moved(Moved) = "moved",
    CardNote(CardNote) = "card_note",
    Settings(SettingsValues) = "settings",
    Overturned(Overturned) = "overturned",
    TermOpened(TermOpened) = "term_opened",
    StreamOpened(StreamOpened) = "stream_opened",
    Views(ViewsReply) = "views",
    Devices(DevicesReply) = "devices",
    Markdown(Markdown) = "markdown",
    Branches(BranchesReply) = "branches",
    Notices(NoticesReply) = "notices",
    CardLog(CardLog) = "card_log",
    CardTalk(CardTalk) = "card_talk",
    CardReviews(CardReviews) = "card_reviews",
    CardChanges(CardChanges) = "card_changes",
    TestLog(TestLog) = "test_log",
    DesignFrames(DesignFrames) = "design_frames",
    DesignFiles(DesignFiles) = "design_files",
    DesignOpened(DesignOpened) = "design_opened",
    Watchers(Watchers) = "watchers",
    BoardSettings(BoardSettings) = "board_settings",
    CardStart(CardStart) = "card_start",
    CouncilDecisions(CouncilDecisions) = "council_decisions",
    ProjectRules(ProjectRules) = "project_rules",
    Adrs(Adrs) = "adrs",
    Diary(Diary) = "diary",
    ProjectFiles(ProjectFiles) = "project_files",
    Symbols(Symbols) = "symbols",
    CodeMap(CodeMap) = "code_map",
    SymbolUses(SymbolUses) = "symbol_uses",
    Worktrees(Worktrees) = "worktrees",
    SourceFile(SourceFile) = "source_file",
    SavedViews(SavedViews) = "saved_views",
    SavedSteps(SavedSteps) = "saved_steps",
    Migrating(Migrating) = "migrating",
    MachineWorkers(MachineWorkersList) = "machine_workers",
    Engines(Engines) = "engines",
    Composer(Composer) = "composer",
    FoundItems(FoundItems) = "found_items",
    Mentions(Mentions) = "mentions",
    SessionTasks(TasksReply) = "session_tasks",
    TaskOutput(TaskOutput) = "task_output",
    Places(Places) = "places",
    Draft(Draft) = "draft",
    GithubStatus(GithubStatus) = "github_status",
    GithubPreview(GithubPreview) = "github_preview",
    TermTabs(TermTabs) = "term_tabs",
    TermScreen(TermScreen) = "term_screen",
    ProjectTasks(ProjectTasksReply) = "project_tasks",
    TaskStarted(TaskStarted) = "task_started",
    Changes(Changes) = "changes",
    FileDiff(FileDiff) = "file_diff",
    PullRequestPage(PullRequestPage) = "pull_request_page",
    BlastRadius(BlastRadius) = "blast_radius",
    MachineUse(MachineUse) = "machine_use",
    DiskSizes(DiskSizes) = "disk_sizes",
    ProcessEnded(ProcessEnded) = "process_ended",
    Design(Design) = "design",
    DesignImage(DesignImage) = "design_image",
    DesignLayers(DesignLayers) = "design_layers",
    DesignComments(DesignComments) = "design_comments",
    PluginUi(PluginUi) = "plugin_ui",
    PluginView(PluginView) = "plugin_view",
    PluginActed(PluginActed) = "plugin_acted",
    SideChat(SideChat) = "side_chat",
    Preferences(Preferences) = "preferences",
    Accounts(Accounts) = "accounts",
    RuleFiles(RuleFiles) = "rule_files",
    RuleFile(RuleFileText) = "rule_file",
    RemoteAccess(RemoteAccess) = "remote_access",
    PairingCode(PairingCode) = "pairing_code",
    DeviceHistory(DeviceHistory) = "device_history",
    Connections(Connections) = "connections",
    Peers(Peers) = "peers",
    Machines(Machines) = "machines",
    MachineTest(MachineTest) = "machine_test",
    MachineSetup(MachineSetup) = "machine_setup",
    Plugins(Plugins) = "plugins",
    PluginCreated(PluginCreated) = "plugin_created",
    Group(Group) = "group",
    ProjectPlan(ProjectPlan) = "project_plan",
    ProjectCreated(ProjectCreated) = "project_created",
    ProjectSetup(ProjectSetup) = "project_setup",
    Moves(Moves) = "moves",
    MoveAsked(MoveAsked) = "move_asked",
    MoveLook(MoveLook) = "move_look",
    MovePackage(MovePackage) = "move_package",
    MovePiece(MovePiece) = "move_piece",
    MoveHeld(MoveHeld) = "move_held",
    MoveReceipt(MoveReceipt) = "move_receipt",
    MoveProof(MoveProof) = "move_proof",
    MoveDropped(MoveDropped) = "move_dropped",
}

impl Response for CardView {
    const KIND: &'static str = "card";
    fn from_reply(reply: Reply) -> Option<Self> {
        match reply {
            Reply::Card(c) => Some(*c),
            _ => None,
        }
    }
}

impl From<CardView> for Reply {
    fn from(c: CardView) -> Reply {
        Reply::Card(Box::new(c))
    }
}

/// The reply of a command that only needs to say it is done (`Reply::Ack`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Done;

impl Response for Done {
    const KIND: &'static str = "ack";
    fn from_reply(reply: Reply) -> Option<Self> {
        matches!(reply, Reply::Ack).then_some(Done)
    }
}

/// The reply of `Ping`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pong;

impl Response for Pong {
    const KIND: &'static str = "pong";
    fn from_reply(reply: Reply) -> Option<Self> {
        matches!(reply, Reply::Pong).then_some(Pong)
    }
}

/// `ListProjects`: the project roots.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectsReply {
    pub projects: Vec<String>,
    /// How the sidebar groups and orders them (card #735). Left out when nobody organised the list, so older clients read the same text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<moe_core::sidebar_layout::SidebarLayout>,
    /// The names the user gave, by project (card #1124); a project without one shows its folder's name.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub names: std::collections::BTreeMap<String, String>,
    /// The letters of each project's card codes, by project (card #1123).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub codes: std::collections::BTreeMap<String, String>,
    /// The person's first name, as the foot of the sidebar shows it (card MOE-1179). Additive in v1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    /// The logo of each project that has one, by project: the SHA-256 that `GetBlob` answers for (card MOE-1179). Additive in v1.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub icons: std::collections::BTreeMap<String, String>,
    /// Whose account the Host's computer is in (card MOE-1381). Left out: in none. Additive in v1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountOf>,
    /// The repository of each project that has one, by project: "github.com/owner/name", the same on every computer, with no user and no token in
    /// it (card MOE-1609). Additive in v1.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub repositories: std::collections::BTreeMap<String, String>,
    /// When the person chose that the new conversations of a project start on this computer, by project, in Unix seconds (card MOE-1609). The newest
    /// among the computers with the same repository holds. Additive in v1.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub chosen: std::collections::BTreeMap<String, i64>,
}

/// The person of an account of the central server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountOf {
    pub name: String,
    /// The server, `https://host`: the page of the account is there.
    pub at: String,
    /// The SHA-256 that `GetBlob` answers for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
}

/// `ListSessions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionsReply {
    /// "3 of 9 sessions shown ..." when the list was cut.
    pub note: Option<String>,
    pub sessions: Vec<SessionInfo>,
}

/// A transcript item with its index in the transcript.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IndexedItem {
    pub index: usize,
    #[serde(deserialize_with = "moe_core::lenient_item")]
    pub item: Item,
}

/// `GetSession`: the session, and the items after `since_item` when asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionReply {
    pub session: SessionInfo,
    pub items: Vec<IndexedItem>,
    /// False while the host still loads the stored transcript.
    pub loaded: bool,
}

/// `GetTranscriptPage`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TranscriptPage {
    pub items: Vec<IndexedItem>,
    pub total: usize,
    /// Older items exist before the first one returned.
    pub has_more: bool,
    pub loaded: bool,
    /// The artifacts the items of this page are cards of (card MOE-1179). This and what follows are additive in v1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<moe_core::Artifact>,
    /// Width and height of the pictures of this page, by SHA-256, so room is made for one before it comes.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub image_sizes: std::collections::BTreeMap<String, (u32, u32)>,
    /// The indexes of the person's messages in this page that have a copy of the files to go back to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checkpoints: Vec<usize>,
}

/// One subagent tool call of a transcript, with its index in the whole transcript.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IndexedTool {
    pub index: usize,
    pub tool: moe_core::Tool,
}

/// What the diffs of a transcript changed in one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewFile {
    /// Relative to the session's folder when it is inside it.
    pub path: String,
    pub added: usize,
    pub removed: usize,
}

/// `GetSessionDigest`: what the inspector derives from the whole transcript.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionDigest {
    /// How many items the transcript had when this was computed.
    pub total: usize,
    /// The `Agent: ...` tool calls, oldest first.
    pub agent_tools: Vec<IndexedTool>,
    /// The files the diffs touched, in the order they first appear.
    pub review_files: Vec<ReviewFile>,
    /// The connectors (MCP servers) the agent said it has, and how each one is. Additive in v1 (card MOE-1220), as is what follows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connectors: Vec<moe_core::McpServer>,
    /// The last version of each artifact, the newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<ArtifactAt>,
}

/// An artifact of a transcript and where it is there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactAt {
    pub index: usize,
    pub title: String,
    /// markdown, chart, svg, diff, code, html, mermaid.
    pub kind: String,
}

/// One session the sidebar search matched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    pub session_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
    pub archived: bool,
    /// How many items matched.
    pub match_count: usize,
}

/// `SearchSessions`: the matches, in the host's session order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHits {
    pub hits: Vec<SearchHit>,
}

/// `BoardSnapshot`: the cards and the board version they were taken at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardSnapshotReply {
    pub version: u64,
    pub cards: Vec<CardView>,
}

/// One entry of a directory under a project root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirEntry {
    pub name: String,
    pub dir: bool,
}

/// `ListDir`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirListing {
    pub entries: Vec<DirEntry>,
}

/// `GetBlob`: the bytes as standard base64 until the binary frames of the daemon (#488).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobData {
    pub mime: String,
    pub data: String,
}

/// `NewSession`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStarted {
    pub session_id: String,
    pub status: String,
}

/// `Send` and `Steer`: how the message was delivered (`sent`, `queued`, ...) and what the host tells the caller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivered {
    pub delivery: String,
    pub message: String,
}

/// `Cancel` and `Stop`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageReply {
    pub message: String,
}

/// `AnswerPermission`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
    pub answered: bool,
}

/// `Archive`: whether the session is archived now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archived {
    pub archived: bool,
}

/// `UploadBlob`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobStored {
    pub sha256: String,
}

/// `MoveCard`: the lane the card is in after the move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub card: i64,
    pub lane: Lane,
    pub message: String,
}

/// `DecideCard` and `AcknowledgeConsequences`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardNote {
    pub card: i64,
    pub message: String,
}

/// `CouncilOverturn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overturned {
    pub decision: i64,
    pub overturned: bool,
}

/// `TermOpen`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermOpened {
    pub tab: String,
}

/// `ListViews`, and every command that changes a view.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewsReply {
    pub views: Vec<ViewInfo>,
}

/// Who drives a view now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewDriver {
    #[default]
    Nobody,
    Agent,
    Person,
}

/// What makes the picture of a view (MOE-1596).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewKind {
    /// A page of the browser engine: it has an address, and goes back and forward.
    #[default]
    Page,
    /// An app that draws itself.
    App,
    /// The screen of a phone, a real one or a simulated one.
    Device,
}

impl ViewKind {
    pub fn is_page(&self) -> bool {
        *self == Self::Page
    }
}

/// A view: one page (ADR 0197), or the screen of an app or of a device.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewInfo {
    pub view: u16,
    pub url: String,
    pub title: String,
    /// The session it was opened for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The view whose page asked for this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u16>,
    #[serde(default)]
    pub driver: ViewDriver,
    #[serde(default, skip_serializing_if = "ViewKind::is_page")]
    pub kind: ViewKind,
    #[serde(default, skip_serializing_if = "crate::ViewShape::is_computer")]
    pub shape: crate::ViewShape,
    /// The size it was given, when it does not follow the room of who looks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<(u16, u16)>,
    /// The project it is of, when it is of no session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The design of that project it shows, as a path inside it: what `SaveDesignFile` takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<String>,
    /// The session whose agent drew in the design last: who looks at its conversation sees it drawn there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawn: Option<String>,
    /// A program serves it: nobody asked for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub served: bool,
    /// It cannot be opened: the computer has no browser engine.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocked: bool,
    /// Why it did not open the last time somebody looked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
    /// Others are let in by a link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<ViewShare>,
}

/// A view that others see and touch by a link.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShare {
    /// Whoever has it is let in, so a device that may only look is told of the share and not of its link.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub link: String,
    /// When it stops being good, in seconds since 1970.
    pub until: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guests: Vec<ViewGuest>,
    #[serde(default, skip_serializing_if = "ViewMode::is_together")]
    pub mode: ViewMode,
    /// Whether a guest may reach the computer with nothing between (card MOE-1406). `None`: a Host that does not know the way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct: Option<bool>,
    /// While it is presented: whose turn it is, 0 for the person whose view it is, and who waits for one, the first first.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line: Vec<u8>,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // for serde
fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// How the ones who came by the link of a view are in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    /// All see one screen, and all touch it.
    #[default]
    Together,
    /// All see one screen, and who has the turn touches it.
    Turns,
    /// Each opens the app itself, in their own browser, and goes where they want in it.
    Each,
}

impl ViewMode {
    #[allow(clippy::trivially_copy_pass_by_ref)] // for serde
    pub fn is_together(&self) -> bool {
        *self == Self::Together
    }
}

/// Someone who came in by the link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewGuest {
    /// Their number in the view, which is also their colour.
    pub n: u8,
    /// As they wrote it.
    pub name: String,
}

/// `OpenStream`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamOpened {
    pub stream: u32,
    /// The credit the daemon grants the client at once (bytes the client may send before the daemon's first `StreamCredit`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<u32>,
}

/// A paired device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub device_id: String,
    pub scope: String,
    /// This and what follows are only told to who controls the host (card MOE-1224).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_address: Option<String>,
}

/// `ListDevices`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicesReply {
    pub devices: Vec<DeviceInfo>,
}

/// `ExportSession`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Markdown {
    pub markdown: String,
}

/// `ListBranches`: the current one first, then by last commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchesReply {
    /// `None` when no branch is checked out.
    pub current: Option<String>,
    pub branches: Vec<String>,
}

/// One notice of the app (`owner` is [`moe_core::notice::APP`]) or of a plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    pub owner: String,
    pub id: String,
    pub notice: moe_core::notice::Notification,
    /// Unix seconds of when it was shown or last changed.
    pub at: i64,
    /// Still on screen; false once it was dismissed or its time was up.
    pub open: bool,
}

/// `ListNotices`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoticesReply {
    pub notices: Vec<Notice>,
}
