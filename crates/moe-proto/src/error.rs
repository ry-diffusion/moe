use serde::{Deserialize, Serialize};

/// Typed error codes, the `code` of [`crate::Event::Error`] and of a refused handshake.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The handshake's `protocol` is outside the daemon's range.
    UnsupportedProtocol,
    /// Malformed frame or arguments.
    BadRequest,
    /// A command `type` the daemon does not know.
    UnknownCommand,
    /// No valid credentials.
    Unauthorized,
    /// Authenticated, but the device's scope or the role gate refuses it.
    Forbidden,
    NotFound,
    /// The target is in a state that refuses it (card in another lane, stale lease).
    Conflict,
    RateLimited,
    /// A limit such as WIP or a full queue.
    Busy,
    Internal,
    /// A command the daemon knows but does not serve yet (the dispatch still lives in the desktop shell, cards #540/#541). Added in v1 as
    /// an additive code: an older client reads it as `unknown`.
    NotAvailable,
    /// A code from a newer daemon.
    #[serde(other)]
    Unknown,
}

/// Why a write was refused, as a code a screen turns into its own words (card #1124). [`ErrorCode`] says what kind of refusal it is; this
/// says which rule. Optional and additive in v1: an older daemon sends none, an older client ignores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    SessionNotFound,
    ProjectNotFound,
    GroupNotFound,
    BranchNotFound,
    /// The notice is gone, or has no such button.
    NoticeGone,
    /// The command named no session.
    NothingSelected,
    EmptyName,
    NameTaken,
    /// A project's code is 2 to 5 letters from A to Z.
    CodeInvalid,
    /// Another project has this code.
    CodeTaken,
    /// The folder does not exist, is not a folder or is not an absolute path.
    FolderMissing,
    /// The icon is not a file on this computer.
    IconMissing,
    /// No such app on this computer to open a folder with.
    AppMissing,
    /// The folder is a worker's worktree, which is never a project of its own.
    WorkerWorktree,
    /// Only a chat becomes the orchestrator.
    NotAChat,
    /// The project already has an orchestrator; the command can say to replace it.
    OrchestratorExists,
    /// Git refused; its words are in `message`.
    GitRefused,
    /// The operating system could not do it; its words are in `message`.
    SystemFailed,
    /// The design's file is not what the editor opened: it is not written over.
    DesignChanged,
    /// The FigCraft installed here is newer than the editor: a save over the file could drop what only it knows.
    AppNewer,
    /// The design editor is not downloaded, or its server is missing.
    EditorMissing,
    /// The design editor's socket does not go through another computer yet.
    NotThroughAnother,
    /// Nobody gets here by a link: this computer is in no account.
    NoAccount,
    /// Only a running window can do it, and there is none.
    NeedsWindow,
    CardNotFound,
    /// The card's column does not allow it.
    CardWrongLane,
    /// The card is a member of a bundle: the bundle is what moves, starts and lands.
    CardInBundle,
    /// The dependencies name a card that does not exist, the card itself or a circle.
    DependencyInvalid,
    /// A rule of the bundles refused it; its words are in `message`.
    BundleRefused,
    /// The consequences report is not ready yet; Moe is computing it.
    ReportPending,
    /// Only the orchestrator may record it.
    OrchestratorOnly,
    /// No such engine.
    EngineUnknown,
    /// The command changes nothing: it named no field, card or frame, or the session is there already.
    NothingToChange,
    /// The card has no linked frames.
    NoDesign,
    /// The design tool is not open, or did not answer.
    DesignUnavailable,
    /// The text is not a pull request.
    PullRequestInvalid,
    /// No such event to watch a pull request for.
    TriggerUnknown,
    WatcherNotFound,
    /// There are too many of them already.
    TooMany,
    /// Another rule of the board; its words are in `message`.
    Refused,
    /// An open card has to finish first.
    CardBlocked,
    /// The card has a worker already.
    CardHasWorker,
    CardNoWorker,
    /// Every worker slot is taken, in the project or in the machine.
    LimitReached,
    /// The number is out of the range the setting takes.
    LimitInvalid,
    DiskLow,
    /// The project has no base branch yet.
    NoBaseBranch,
    /// The project does not use the start queue.
    QueueOff,
    RoleUnknown,
    /// A model is of an engine: it needs one.
    ModelNeedsEngine,
    /// Another card is being integrated; they go one at a time.
    IntegrateBusy,
    /// The card has no branch to merge.
    NoBranch,
    /// A sensitive card waits for the orchestrator to read its diff.
    NeedsRead,
    /// The last round of its review did not approve it.
    ReviewMissing,
    /// A comment of its review is not closed.
    CommentsOpen,
    /// The tests of its last round did not pass.
    TestsMissing,
    /// Its branch conflicts with the base.
    MergeConflict,
    /// The project's checkout is on another branch or has changes that are not committed.
    CheckoutNotReady,
    DecisionNotFound,
    AlreadyOverturned,
    /// The rules file does not parse; what is wrong is in `message`.
    RulesInvalid,
    AdrNotFound,
    /// The item is not a message of the user, or is gone.
    MessageNotFound,
    /// The agent is working: wait for the turn to end.
    TurnRunning,
    /// The agent rests, but would take with it what it left in the background: one name a line, in `message`.
    WorkInBackground,
    /// The message has no saved copy of the files.
    CheckpointMissing,
    /// The files could not all go back; the conversation was not touched. Git's words are in `message`.
    FilesNotRestored,
    ArtifactNotFound,
    /// Only an HTML or SVG artifact opens in a browser.
    ArtifactNotOpenable,
    TaskNotFound,
    /// The task ended already, or is one of Moe's own checks.
    TaskNotCancellable,
    /// The message left the queue, or another action on it is still under way.
    QueuedGone,
    /// The agent kept the queued message.
    AgentRefused,
    /// The agent ran already: another engine is a migration.
    AlreadyStarted,
    AccountNotFound,
    ModelNotFound,
    EffortNotFound,
    ModeNotFound,
    EmptyRule,
    /// The memory has this rule already.
    RuleExists,
    /// The path is not inside the folder of a session, or a link leads out of it.
    OutsideSession,
    MachineNotFound,
    NotAsleep,
    /// There is no suggestion there, or it was sent already.
    SuggestionGone,
    /// `AnswerPlan`: the plan is answered, or a newer version took its place.
    PlanGone,

    /// The repository is not written `owner/repo`.
    RepositoryInvalid,
    /// Not a GitHub login.
    PersonInvalid,
    /// The file with the user's private words is missing, so nothing may be published.
    PrivateListMissing,
    /// GitHub did not answer, or refused; what it said is in `message`.
    GithubFailed,
    /// A person does this card: no worker starts on it.
    CardWithPerson,
    /// It is a draft: only the person's yes starts it (card MOE-1588).
    CardDraft,
    /// It is made of parts, and each of them is what starts.
    CardHasParts,
    /// No such Terminal tab: it was closed, or its task ended.
    TabNotFound,
    /// The shell of the tab ended.
    TabEnded,
    /// The project has no task of this name.
    TaskUnknown,
    /// Tasks are turned off in the settings.
    TasksOff,
    /// The task runs only with the user's yes.
    TaskNeedsApproval,
    /// The tasks file does not parse; what is wrong is in `message`.
    TasksInvalid,
    /// The folder is not in a git repository.
    NotARepository,
    /// The file has no changes, or is not in the checkout.
    FileUnchanged,
    /// No file is staged.
    NothingStaged,
    EmptyMessage,
    /// A commit on a base branch needs the user's yes for that branch.
    ConfirmBase,
    /// The branch was never pushed.
    NotPushed,
    /// The repository is not on a site Moe can open pull requests on.
    SiteUnknown,
    /// The blast radius is turned off in the settings.
    BlastOff,
    /// The process ended already, or its pid is another program's now.
    ProcessGone,
    /// The process is not one of Moe's to end, or ends in another way (its session, its tab).
    ProcessNotOurs,
    /// The card has no checkout on this computer.
    WorktreeMissing,
    /// The card is not done yet.
    CardNotDone,
    /// The checkout has changes that are not committed.
    WorktreeDirty,
    /// The document is not one of those open in the design tool.
    DocumentNotFound,
    /// The plugin is off, or it stopped after an error.
    PluginStopped,
    /// What was pressed is not on the screen any more.
    PluginActionGone,
    /// No plugin draws this screen now.
    ViewNotFound,
    /// The agent of the session is not running.
    AgentStopped,
    /// The side chat is still answering.
    SideChatBusy,
    /// Not one of the values the setting takes.
    ValueInvalid,
    /// The engine has one account only.
    OneAccountOnly,
    BotNotFound,
    /// A bot's name has no spaces and no "@".
    NameInvalid,
    /// There is no such permission rule.
    PermissionNotFound,
    /// Not one of the files the list gives.
    FileNotListed,
    /// The map of the project has no such symbol now, or there is no map.
    SymbolGone,
    /// Somebody changed the file after it was opened.
    FileChanged,
    /// The file is too big to edit here.
    FileTooLarge,
    /// This Moe cannot turn it on: it has no window to ask in, or this version does not have it.
    RemoteUnavailable,
    /// Remote access needs a paired device.
    NoDevicePaired,
    /// The person at the host's computer did not confirm.
    NotConfirmed,
    /// Not the address of a page, a host or a machine.
    AddressInvalid,
    ConnectionNotFound,
    /// The other Moe does not know this device's token any more: pair again.
    TokenRefused,
    /// Nobody answered at the address.
    Unreachable,
    /// The file has something Moe cannot read: it is left as it is.
    FileUnreadable,
    /// The machine does not take this computer's key.
    LoginRefused,
    /// The machine's key was never accepted on this computer.
    HostKeyNew,
    /// The machine's key is not the one this computer knows.
    HostKeyChanged,
    /// The machine answered, but has no bash.
    ShellMissing,
    PluginNotFound,
    /// The session is not a group chat.
    NotAGroup,
    EmptyIdea,
    /// There is something at the folder already: nothing is written over it.
    FolderExists,
    /// Another agent at work in the folder may change one of these files; who and which is in `message`.
    FilesTaken,
    /// Moving conversations to another computer is off (card MOE-1610).
    MoveOff,
    /// The same move is at work: it is asked again when that ends.
    MoveBusy,
    /// Another window leads the move, or this one did not say that it does.
    MoveLed,
    /// The conversation is going to another computer, or went.
    MoveAlready,
    /// Only a conversation of the person's own goes.
    MoveStays,
    /// Something of the conversation is at work.
    MoveWaits,
    /// The engine is on another account there: the person says how it goes.
    MoveOtherAccount,
    /// One of the two computers does not say the account of the engine: the same question.
    MoveUnknownAccount,
    /// The folder of the conversation is not one that goes; git's words are in `message`.
    MoveFolder,
    MoveOtherRepository,
    /// The package is for another computer.
    MoveNotForHere,
    /// The package is not as it should be: it is carried again.
    MovePackageBad,
    MoveNoRoom,
    /// The engine has a file of this conversation there already: it may still go with its summary.
    MoveEngineFile,
    /// The receipt or the proof is not of this move.
    MoveProof,
    /// The move is past that step, or not there yet.
    MoveWrongState,
    /// A reason from a newer daemon.
    #[serde(other)]
    Unknown,
}

/// Why a command was refused: the typed error every call returns (ADR 0058). The client branches on
/// `code` and shows `message`; it never parses the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtoError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
}

impl ProtoError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), reason: None }
    }

    /// A refusal the screen can put in its own words.
    pub fn because(code: ErrorCode, reason: Reason, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), reason: Some(reason) }
    }
}

impl std::fmt::Display for ProtoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for ProtoError {}

impl From<(ErrorCode, String)> for ProtoError {
    fn from((code, message): (ErrorCode, String)) -> Self {
        Self { code, message, reason: None }
    }
}

/// The id a client gives a command; the `result` or `error` it provokes carries it back. A counter, not free text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RequestId(pub u64);

impl std::fmt::Display for RequestId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// On the wire an id stays the string v1 clients already send, `"c-<n>"`: the counter is typed in Rust, the envelope
/// is unchanged. It is read back from `"c-<n>"`, `"<prefix>-<n>"` (ids of older in-process clients) or a bare number.
impl Serialize for RequestId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&format_args!("c-{}", self.0))
    }
}

impl<'de> Deserialize<'de> for RequestId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Num(u64),
            Text(String),
        }
        match Wire::deserialize(d)? {
            Wire::Num(n) => Ok(RequestId(n)),
            Wire::Text(t) => t.rsplit('-').next().and_then(|n| n.parse().ok()).map(RequestId).ok_or_else(|| serde::de::Error::custom(format!("request id {t:?} is not <prefix>-<number>"))),
        }
    }
}
