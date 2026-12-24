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
    /// Only a running window can do it, and there is none.
    NeedsWindow,
    /// The item is not a message of the user, or is gone.
    MessageNotFound,
    /// The agent is working: wait for the turn to end.
    TurnRunning,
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
    WatchNotFound,
    /// The message left the queue, or another action on it is still under way.
    QueuedGone,
    /// The agent kept the queued message.
    AgentRefused,
    /// The agent ran already: another engine is a migration.
    AlreadyStarted,
    AgentNotFound,
    AccountNotFound,
    ModelNotFound,
    EffortNotFound,
    ModeNotFound,
    /// The session is on that engine, account and model already.
    NothingToChange,
    EmptyRule,
    /// The memory has this rule already.
    RuleExists,
    /// The path is not inside the folder of a session, or a link leads out of it.
    OutsideSession,
    MachineNotFound,
    NotAsleep,
    /// There is no suggestion there, or it was sent already.
    SuggestionGone,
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
