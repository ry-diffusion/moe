use serde::{Deserialize, Serialize};

use moe_core::permrules::PermRule;

use crate::devices::{ConnectionEdit, WebAccess};
use crate::machines::MachineEdit;
use crate::prefs::{AccountEdit, BotEdit, Preference};
use crate::{Answers, Delivery, DesignRef, GithubBoard, ImageRef, Lane, LineComment, MigrateScope, QueuedAction, Remember, SessionStatus, ViewMode};

/// What a person does to a view besides touching it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewAct {
    Back,
    Forward,
    Reload,
    Go(String),
    /// Gives the hand back to the agent.
    Give,
    /// Shows the page as another device would.
    Shape(ViewShape),
    /// The page is this large, in its own points, whatever the room of who looks (card MOE-1413). `None`: as large as that room.
    Size(Option<(u16, u16)>),
}

/// The device a view is seen as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewShape {
    /// As large as the room of who looks.
    #[default]
    Computer,
    /// The page of a phone, held upright.
    Phone,
}

impl ViewShape {
    pub(crate) fn is_computer(&self) -> bool {
        *self == Self::Computer
    }
}

/// Client to daemon. On the wire it is the `type` and `data` of a [`crate::CommandFrame`].
///
/// Session and board commands use the argument names of the sessions MCP tools: `session_id`
/// is a session key, `message` and `priority` are `send_message`'s. Optional fields are
/// omitted when unset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    // Reads.
    ListProjects,
    /// MCP `list_sessions`.
    ListSessions {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        all: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<SessionStatus>,
        /// Folder name or full path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
    },
    /// MCP `get_session`, plus the transcript items after `since_item`.
    GetSession {
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since_item: Option<usize>,
    },
    GetTranscriptPage {
        session_id: String,
        /// Items before this index; `None` for the newest page.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<usize>,
        limit: usize,
    },
    /// What a view derives from a whole transcript (the subagent tool calls, the files the diffs touched), computed by the host over every
    /// item so a client that holds only a page of the transcript shows the same thing (card #612).
    GetSessionDigest { session_id: String },
    /// The sidebar search: sessions by title, branch, folder and message content, over every session the host holds (card #612).
    SearchSessions {
        query: String,
        /// Only the archived sessions.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        archived_only: bool,
        limit: usize,
    },
    /// MCP `board_list`.
    BoardSnapshot {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card: Option<i64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lanes: Vec<Lane>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        all: Option<bool>,
    },
    /// One card in full (MCP `board_list` with `card`).
    GetCard {
        card: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
    },
    /// A blob by its SHA-256, or (card #727, ADR 0102) a file a session presented, by `session_id` and `path`; the host re-checks the path on
    /// every request. Exactly one of the two forms: `sha256` alone, or `session_id` and `path` with no `sha256`.
    GetBlob {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        sha256: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// A directory under a project root.
    ListDir { path: String },
    /// The whole conversation as Markdown (card #1124).
    ExportSession { session_id: String },
    /// The local branches of a listed project.
    ListBranches { project: String },
    /// The app's own notices and the plugins', newest first: the open ones and the last ones that left.
    ListNotices,

    // Session writes.
    NewSession {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        cwd: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        perm_mode: Option<String>,
    },
    /// MCP `send_message`.
    Send {
        session_id: String,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        priority: Option<Delivery>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<ImageRef>,
        /// Files and folders by path (card #493); the agent gets a `resource_link`, never the content.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<moe_core::FileRef>,
        /// Files uploaded by `UploadFile`, named by SHA-256 (card #728, ADR 0103); the host saves them and the agent gets the host-made path.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        uploads: Vec<String>,
    },
    /// Join the running turn: `send` with `priority: next`, kept as its own command because
    /// the UI has a steer action.
    Steer { session_id: String, message: String },
    /// Cancel the current turn, like the stop button.
    Cancel { session_id: String },
    /// Answers a permission request with exactly one of: `option_id` (an allow/reject button),
    /// `answers` (an `AskUserQuestion` form: question to chosen label) or `remember` (a rule
    /// for this project from the request's tool and argument, which also answers it).
    AnswerPermission {
        session_id: String,
        /// Index of the permission item in the transcript.
        index: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answers: Option<Answers>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remember: Option<Remember>,
    },
    /// MCP `stop_session`.
    Stop {
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// With `end`: where the worker's card goes, `inbox` (default) or `needs_you`, in the step that drops its lease (card #615).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lane: Option<Lane>,
    },
    /// Archives the session, or unarchives it when it already is. With `session_ids` the whole set
    /// (`session_id` and those) shares one target: archive, unless every one already is archived.
    Archive {
        session_id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        session_ids: Vec<String>,
    },
    RenameSession { session_id: String, title: String },
    /// A new session with the conversation so far as its context. Answered with `SessionStarted`.
    ForkSession { session_id: String },
    /// Deletes sessions for good, with their attachments. All or nothing: an unknown key deletes none. Takes full keys only, no alias.
    DeleteSessions { session_ids: Vec<String> },
    /// Puts a session right before another in the list, or at its end when `before` is empty.
    MoveSession { session_id: String, before: String },
    /// Makes a chat its project's orchestrator. When there is one already this is a `conflict`, unless `replace` stops and archives it.
    PromoteOrchestrator {
        session_id: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        replace: bool,
    },
    /// Opens the session's folder on the host's own screen: in the file manager, or in `app` ("Terminal" or an installed editor).
    OpenFolder {
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<String>,
    },

    // Projects and the sidebar (card #1124). A project is its folder, as `ListProjects` gives it.
    /// Lists an existing folder as a project. Done when it already is one.
    AddProject { path: String },
    /// Lists the folder when it is new and opens its orchestrator. Answered with `SessionStarted`.
    NewProject { path: String },
    /// The project's orchestrator: the one it has, or a new one. Answered with `SessionStarted`.
    StartOrchestrator { project: String },
    /// Sets what is given; an empty text goes back to the folder's name or the icon found in it.
    EditProject {
        project: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// A picture on the host, by absolute path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        /// The letters of its cards' codes, 2 to 5 (card #1123). The cards keep their numbers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
    /// Takes the project off the list; its folder and sessions stay.
    RemoveProject { project: String },
    /// Checks out a local branch in the project's main checkout. Git refuses when local changes would be lost.
    SwitchBranch { project: String, branch: String },
    /// One edit of the project groups and their order.
    EditSidebar { edit: moe_core::sidebar_layout::LayoutOp },

    // Notices (card #1124), named by `owner` and `id` as `ListNotices` gives them.
    DismissNotice { owner: String, id: String },
    /// Presses the button of an open notice that has this `action`.
    ActNotice { owner: String, id: String, action: String },

    UploadBlob {
        mime: String,
        /// Standard base64.
        data: String,
    },
    /// Any file for a later `Send` (card #728, ADR 0103). `name` is only a label: the host keeps its basename, never a path.
    UploadFile {
        name: String,
        mime: String,
        /// Standard base64.
        data: String,
    },
    /// One piece of an upload too big for a frame (card #730, ADR 0104). Pieces of one `upload_id` arrive as index 0, 1, 2, ...; nothing is kept
    /// on disk. Answered with `Ack`. A `control` command, served by the daemon's connection and never forwarded to the Host.
    UploadChunk {
        upload_id: String,
        index: u32,
        /// Standard base64 of this piece.
        data: String,
    },
    /// Closes a chunked upload: the host checks the number of pieces, the size and the SHA-256 of the whole, then stores it as `UploadFile`
    /// does (or `UploadBlob` when `image` is set). Answered with `BlobStored`.
    UploadFinish {
        upload_id: String,
        name: String,
        mime: String,
        /// Pieces sent.
        chunks: u32,
        /// Decoded bytes in all.
        size: u64,
        /// Lowercase hex SHA-256 of the whole.
        sha256: String,
        /// A picture for `Send.images` (like `UploadBlob`) instead of a file.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        image: bool,
    },

    // Board writes.
    /// MCP `board_move` (a remote caller never passes a lease `epoch`).
    MoveCard {
        card: i64,
        lane: Lane,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        depends_on: Option<Vec<i64>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
    },
    /// MCP `board_decide`.
    DecideCard {
        card: i64,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
    },
    AcknowledgeConsequences {
        card: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
    },

    // Settings writes (the Autopilot dialog, card #351). Keys and value formats are the ones older builds
    // already store, so a downgrade reads them unchanged.
    /// Autopilot on or off for a project (setting `autopilot:<project>`).
    SetAutopilot { project: String, on: bool },
    /// The consequences gate, global (setting `consequences_gate`).
    SetGate { on: bool },
    /// Full Self Developing, the council of agents, on or off for a project (setting `fsd:<project>`).
    SetFsd { project: String, on: bool },
    /// The engine and model of one council role. Both fields are set exactly as given: `agent: None` clears
    /// both (the "auto" item), `model: None` clears only the model. A model needs an agent.
    SetCouncilPick {
        project: String,
        role: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// MOE-1587. Given, it is the grade of the role (empty: none) and the saved `model` is left as it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grade: Option<String>,
    },
    /// Overturns a council decision: an atomic flag flip on the host's writer, answered only after it landed.
    /// Refused with `not_found` when there is no such decision and `conflict` when it was overturned already.
    CouncilOverturn { decision: i64 },

    // Terminal. The tabs are the Host's (card MOE-1105); the `term` stream kind of ADR 0081 is a shell of the connection alone.
    /// A new tab of the session with the user's shell. `cwd` is a folder inside the session's own, which is also the default.
    TermOpen {
        /// Without it the command is refused. Additive in v1.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    TermInput {
        tab: String,
        /// Base64 bytes.
        data: String,
    },
    TermResize { tab: String, cols: u16, rows: u16 },
    TermClose { tab: String },

    // Tunnels.
    /// Opens a multiplexed stream (ADR 0078). `kind` names what the stream carries and so the scope it needs; absent means a forwarded
    /// `port` (control). `port` is the target of that stream and ignored by kinds without one.
    OpenStream {
        port: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
    },
    /// Closes a stream this connection opened.
    CloseStream { stream: u32 },
    /// Flow control: the sender of the command may now receive `bytes` more of `stream`'s payload. Has no success reply.
    StreamCredit { stream: u32, bytes: u32 },
    ForwardPort { port: u16 },
    UnforwardPort { port: u16 },

    // Views (ADR 0197): the pages the Host's own engine has. Their pictures and the person's touches go over a `view` stream.
    ListViews,
    /// Opens a page of the Host's computer as a view, of a session when one is named.
    OpenView {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        #[serde(default, skip_serializing_if = "ViewShape::is_computer")]
        shape: ViewShape,
    },
    CloseView { view: u16 },
    ActOnView { view: u16, act: ViewAct },
    /// Others see this view and touch it, by a link that is good for a day (card MOE-1379), or no longer do.
    ShareView {
        view: u16,
        on: bool,
        /// How they are in it. Said again of a view that is shared, it changes under who is there, and the link stays (card MOE-1390).
        #[serde(default, skip_serializing_if = "ViewMode::is_together")]
        mode: ViewMode,
        /// Whether a guest may reach this computer with nothing between, and so see its address (card MOE-1406). Without it: as it was, and no
        /// for a share that starts, for who asks may not know what it shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        direct: Option<bool>,
    },
    /// Who touches a view that is presented: a guest by their number, 0 for the person whose it is, and without one the next in line.
    PassTurn { view: u16, to: Option<u8> },

    // Devices.
    ListDevices,
    RevokeDevice { device_id: String },
    GrantScope { device_id: String, scope: String },

    Ping,

    // The board of stage 5 of the Rune app (card #1125). A card is its id, a project its folder as `ListProjects` gives it.
    /// Everything a card's log says, oldest first: moves, notes, decisions, what its gates answered.
    GetCardLog { card: i64 },
    /// Changes what is given. The title and the spec change only while no worker has the card; an empty `model` or `agent` clears it.
    EditCard {
        card: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spec: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        urgent: Option<bool>,
        /// The whole new list of cards this one waits for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        depends_on: Option<Vec<i64>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// The engine the `model` is named for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
    },
    /// MCP `board_bundle`: a new bundle of inbox cards.
    CreateBundle {
        project: String,
        title: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        spec: String,
        cards: Vec<i64>,
    },
    /// MCP `board_bundle` with `bundle`: cards in, cards out.
    EditBundle {
        bundle: i64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        add: Vec<i64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        remove: Vec<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// The frames of the design documents open for the project, to pick from.
    ListDesignFrames { project: String },
    /// The `.figcraft` files of a project, and what the editor still lacks (ADR 0196). Answered by the daemon, as the three below.
    ListDesignFiles { project: String },
    /// Downloads FigCraft's published page and programs, at the person's word.
    InstallDesignEditor,
    /// A way into one design: where its page is and the socket it may open once. `edit` asks to change it; a device that only reads is
    /// answered with `edit: false`.
    OpenDesignFile {
        project: String,
        path: String,
        edit: bool,
        /// As a view of this Host's engine, which every client sees and touches: the answer says which.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        view: bool,
    },
    /// Writes what the editor has over the file, or beside it with `copy`.
    SaveDesignFile {
        project: String,
        path: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        copy: bool,
    },
    /// MCP `board_link_design`.
    LinkDesign { card: i64, design: Vec<DesignRef> },
    /// The change of the card's linked frames was handled: they count from today's revision on.
    MarkDesignSeen { card: i64 },
    /// The pull requests watched for a project, the ones that ended too.
    ListWatchers { project: String },
    /// Watches a pull request for the project's orchestrator. Done when it is watched already.
    WatchPr {
        project: String,
        /// A GitHub pull request URL or `owner/repo#7`.
        url: String,
        /// `checks_finished`, `checks_failed`, `review`, `closed`; none for the usual ones.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        triggers: Vec<String>,
    },
    PauseWatcher { id: String, paused: bool },
    RemoveWatcher { id: String },

    // The start queue and the team (card #1125).
    /// How the project's board runs: base branch, limits, switches and who works on it.
    GetBoardSettings { project: String },
    /// Starts a worker on the card now. With the project's queue on and the slots full it may take a place in line instead; the answer says which.
    StartCard { card: i64 },
    /// Puts an inbox card in the project's start queue: at `position` (1 starts first), or at the end.
    QueueCard {
        card: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<u32>,
    },
    /// Ends the card's worker and gives the card back to the inbox; Autopilot does not start it again by itself.
    StopCard {
        card: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// The project's start queue on or off (setting `queue:<project>`).
    SetStartQueue { project: String, on: bool },
    /// Workers at once in the project, 1 to 10 (setting `wip:<project>`).
    SetWorkerLimit { project: String, limit: u32 },
    /// The same worker limit for every machine, up to 64; 0 for no limit. For clients from before [`Self::SetMachineWorkerLimit`].
    SetGlobalWorkerLimit { limit: u32 },
    /// The engine and model of `orchestrator`, `worker` or `reviewer` in the project, both set exactly as given, as [`Self::SetCouncilPick`].
    SetTeamPick {
        project: String,
        role: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// MOE-1587. Given, it is the grade of the role (empty: none) and the saved `model` is left as it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grade: Option<String>,
    },

    // Integration and the project's rules (card #1125).
    /// Merges a ready card into the base branch, behind every check Autopilot makes. The answer says it started; the card's lane says how it ended.
    IntegrateCard { card: i64 },
    /// What the council decided in the project, newest first.
    ListCouncilDecisions { project: String },
    /// The project's `.moe/worktree.toml`: its gates and the rules of its integrations.
    GetProjectRules { project: String },
    /// Writes that file and commits it on the base branch. Refused when it does not parse, or when the checkout is not free for a commit.
    SetProjectRules { project: String, text: String },
    /// The architecture decisions written in the project's `docs/adr`.
    ListAdrs { project: String },
    /// One of them. Answered with `Markdown`.
    GetAdr { project: String, number: u32 },
    /// What happened in the project: what its cards went through, its decisions and its log book. Answered with `Diary`.
    GetDiary { project: String },
    /// The files of the project its repository knows (what git ignores is not there), as paths inside it.
    ListProjectFiles {
        project: String,
        /// Of this copy of `ListWorktrees`, by its name. `None`: of the project's own checkout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copy: Option<String>,
    },
    /// The text of one of them. Answered with `Markdown`, whatever the text is.
    GetProjectFile { project: String, path: String },
    /// The same for the page of the code: of any copy, with the lines that changed.
    GetSourceFile {
        project: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copy: Option<String>,
        path: String,
    },
    /// Writes one of those files, as the person left it. `opened` is what the file had when they began: with anything else in it now, the answer
    /// is the conflict `FileChanged` and nothing is written. Additive in v1 (MOE-1509).
    SaveSourceFile {
        project: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copy: Option<String>,
        path: String,
        opened: String,
        text: String,
    },
    /// The copies of the project where work goes on, each on a branch of its own.
    ListWorktrees { project: String },
    /// The Views its agents saved in their conversations, the newest first.
    ListSavedViews { project: String },
    /// The steps of one of them.
    GetSavedView { project: String, id: i64 },
    /// Takes it away for good. What the agent said of it in the conversation stays there.
    RemoveSavedView { project: String, id: i64 },
    /// Where something with these letters in its name is declared in the source of the project.
    FindSymbols { project: String, query: String },
    /// The map of its symbols: how it is, and the ones with these words, of this kind when one is said.
    GetCodeMap {
        project: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<crate::SymbolKind>,
    },
    /// One of them, with who uses it and what it uses. Answered with `SymbolUses`.
    GetSymbol { project: String, id: String },
    /// Makes the map, for which a program is downloaded once, or throws it away.
    SetCodeMap { project: String, on: bool },

    // The project as a whole (card #1125).
    /// The branch the project's work starts from and merges into: one git lists there.
    SetBaseBranch { project: String, branch: String },
    /// Moves the project's sessions to another engine and model, each in place. New workers follow it, unless only the orchestrator moves.
    MigrateSessions {
        project: String,
        scope: MigrateScope,
        /// `claude`, `codex`, `agy`.
        agent: String,
        /// `None`: the engine's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },

    // The machines that run the projects (card MOE-1175).
    /// Each machine with its worker limit and how many workers build on it now.
    ListMachineWorkers,
    /// Workers at once on one machine, over every project that runs there, up to 64; 0 for no limit (setting `machine_wip:<machine>`).
    /// `machine` is its name in the user's list, or `local` for the host's own computer.
    SetMachineWorkerLimit { machine: String, limit: u32 },
    /// The engines and the models this Host knows of each, for a choice made with no session open: the team, the council, a move of all the
    /// sessions of a project (card MOE-1219). No account is in it.
    ListEngines,

    // The conversation and the composer (card #1150).
    /// Everything the composer of a session shows: engine, model, mode, commands, suggestion, queue and waits.
    GetComposer { session_id: String },
    /// The search inside one conversation, over every item the host holds.
    FindInSession { session_id: String, query: String },
    /// What "@" may complete to in the session's composer when `query` follows it, the best first: in a group chat its participants, elsewhere the
    /// bots and the files and folders of the session's folder.
    FindMentions { session_id: String, query: String },
    /// The session's `run_task` runs and its card's checks, with the machine's queues.
    ListTasks { session_id: String },
    /// The end of the log of one of the session's tasks.
    ReadTaskOutput { session_id: String, task: String },
    /// Where the sessions of this host run and where the project's tasks may.
    ListPlaces { project: String },
    /// `/map`: the symbols of the session's folder. Answers `Markdown`.
    SymbolMap { session_id: String },
    /// A new session with the conversation up to and including item `index`.
    ForkSessionAt { session_id: String, index: usize },
    /// Back to before the user's message `index`, which returns for the composer. With `files`, the folder goes back first, and the
    /// conversation stays as it is unless every file did.
    RewindSession { session_id: String, index: usize, files: bool },
    /// Sends the user's message `index` again, as a new turn.
    RetryMessage { session_id: String, index: usize },
    /// The user's message `index` for the composer. Changes nothing in the conversation.
    EditMessage { session_id: String, index: usize },
    /// Opens an HTML or SVG artifact in the browser of the host's own screen; `version: None` is the newest.
    OpenArtifact {
        session_id: String,
        artifact: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<u32>,
    },
    CancelTask { session_id: String, task: String },
    /// Ends the session's wait for a pull request.
    CancelWatch { session_id: String, watch: String },
    ActOnQueued { session_id: String, message: u64, action: QueuedAction },
    /// Only what is given changes. `agent` only while the agent never ran (else `MigrateSession`).
    SetSessionModel {
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
        /// Whether `script` is the only tool of Claude, from the next message on; refused while it works. Additive in v1 (MOE-1472).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        script: Option<bool>,
        /// The person said yes to what stops with the agent (`WorkInBackground`). Additive in v1 (MOE-1475).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        stop: bool,
    },
    /// The permission mode of this session only; what already waits is answered by it.
    SetPermMode { session_id: String, mode: String },
    /// The files and folders an agent another one made may change, by the person, who is over the contract it had: none is no file, `.` is all
    /// of its folder. What it never does stays. Additive in v1 (MOE-1522).
    SetContract { session_id: String, files: Vec<String> },
    /// `/clear`: empties the conversation and stops the agent.
    ClearSession { session_id: String },
    /// `/remember`: a rule in the memory of the session's folder.
    RememberRule { session_id: String, rule: String },
    /// The machine the project's tasks run on; `None`: the host's own computer.
    SetTaskPlace {
        project: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    /// New conversations of this project start on this computer from now on, when other computers of the person have the same repository. `at`, in
    /// Unix seconds, is when they chose it, and the newest choice among the computers holds. Additive in v1 (MOE-1609).
    RunProjectHere { project: String, at: i64 },
    /// Sends the next step the orchestrator suggested in item `index`.
    SendSuggestion { session_id: String, index: usize },
    /// The person answers the plan in item `index` (MOE-1575): `go` accepts the consequences of its cards, and `message` is what its agent reads.
    AnswerPlan {
        session_id: String,
        index: usize,
        go: bool,
        message: String,
        /// What they chose in it, in the words of the options.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        picks: Vec<String>,
    },
    /// The person answers an issue in draft on its own page (MOE-1589). `read` is the text they read: a yes to another one is refused. `go` is
    /// the answer, as in `AnswerPlan`; without it the `message` is only said, to the conversation that shows the plan or to the orchestrator.
    AnswerDraft {
        card: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        read: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        go: Option<bool>,
        message: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        picks: Vec<String>,
    },
    /// The steps of an issue in draft as the person wants them: these, in this order (MOE-1611). One that is left out is a draft of its own, put off.
    EditParts { card: i64, parts: Vec<i64> },
    /// Wakes the session's agent before its limit resets.
    WakeSession { session_id: String },
    /// The same conversation on another engine, account or model; `account: None` is the engine's default one.
    MigrateSession {
        session_id: String,
        agent: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },

    // The board on GitHub (card MOE-1160, ADR 0146).
    /// What the project publishes and how the last round went.
    GetGithubBoard { project: String },
    /// Writes those choices whole. Another repository forgets the issues of the one before.
    SetGithubBoard { project: String, board: GithubBoard },
    /// The dry run: what a round would send, bring and hold with the choices as they are saved, on or off. It writes nothing on either side.
    PreviewGithubBoard { project: String },
    /// Says that the card's spec may be shown on GitHub, or not any more.
    SetCardPublic { card: i64, public: bool },

    // The side panels (card MOE-1105, stage 6 of the Rune app). Terminal and tasks.
    /// The Terminal tabs of a session, the agent's too.
    ListTermTabs { session_id: String },
    /// The screen of a tab. With `since`, waits up to `wait_ms` (5 seconds at most) for the screen to change.
    ReadTerm {
        tab: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wait_ms: Option<u32>,
    },
    /// A tab that follows one of the session's tasks: the one it has, or a new one. Answers `TermOpened`.
    OpenTaskTerminal { session_id: String, task: String },
    /// The tasks a project has, and the text of its `.moe/tasks.toml`.
    ListProjectTasks { project: String },
    /// MCP `run_task`, asked for by the user in this session.
    RunTask {
        session_id: String,
        name: String,
        /// Plain words, never shell.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        args: String,
        /// The machine: a name of `ListPlaces`, or `local`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<String>,
        /// The user said yes to a task that asks for it (a deploy).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        approved: bool,
    },
    /// Writes the project's `.moe/tasks.toml` and commits it on the base branch, as [`Self::SetProjectRules`] does.
    SetProjectTasks { project: String, text: String },

    // The changes of a session's checkout (card MOE-1105).
    GetChanges { session_id: String },
    /// `path` as `GetChanges` gives it.
    GetFileDiff { session_id: String, path: String },
    /// Puts files in the next commit, or takes them out of it; no path is all of them.
    StageChanges {
        session_id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        paths: Vec<String>,
        staged: bool,
    },
    /// Commits what is staged. On a base branch, `confirm` names the branch the user said yes to.
    CommitChanges {
        session_id: String,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confirm: Option<String>,
    },
    /// Pushes the branch, never by force.
    PushChanges { session_id: String },
    /// The page that opens a pull request for the pushed branch: the client opens it in the browser of whoever asked.
    GetPullRequestPage { session_id: String },
    /// Sends the comments to the session's agent as one message.
    ReviewChanges { session_id: String, comments: Vec<LineComment> },
    /// What else the changes touch: who calls what changed, and what is risky in it.
    GetBlastRadius { session_id: String },
    /// Turns that analysis on or off (a setting).
    SetBlastRadius { on: bool },

    // The task manager (card MOE-1105). `Stop` stops a session.
    GetMachineUse,
    /// Reads the disk: may take minutes.
    MeasureDisk,
    /// Ends a process of `GetMachineUse` that says `can_end`, with everything below it. Refused when the pid is another program's by now.
    EndProcess { pid: u32, name: String },
    /// Deletes the checkout of a done card. Refused while it has changes that are not committed.
    RemoveWorktree { card: i64 },

    // The Design pane (card MOE-1105). Only what is open in `FigCraft` on the host's computer, or the project's own file.
    /// The documents and what is in one of them: `doc` by its id, else the one in front.
    GetDesign {
        project: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        doc: Option<String>,
    },
    /// A picture of one frame, for the pane and for comparing.
    RenderDesign { project: String, doc: String, frame: i64, scale: f32 },
    GetDesignLayers { project: String, doc: String, frame: i64 },
    /// Selects a layer in the app and answers what it looks like, in a line.
    PickDesignLayer { project: String, doc: String, layer: i64 },
    /// As the user, pinned at a point of the page.
    AddDesignComment { project: String, doc: String, page: i64, frame: i64, x: f64, y: f64, text: String },
    ReplyDesignComment { project: String, doc: String, comment: i64, text: String },
    ResolveDesignComment { project: String, doc: String, comment: i64, resolved: bool },
    /// Opens the prototype on the host's own screen.
    PreviewDesign { project: String, doc: String },

    // What plugins draw (card MOE-1105).
    GetPluginUi {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
    },
    GetPluginView { plugin: String, id: String },
    /// A press on something the plugin draws now; answered when the plugin ended its work.
    RunPluginAction {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        plugin: String,
        action: String,
    },
    PressAgentBand { session_id: String, plugin: String, handle: u64 },

    // The side chat (card MOE-1105): a session of its own, read and answered like any other.
    GetSideChat { session_id: String },
    /// Starts it on the first message, with the conversation so far as its context.
    SendSideChat { session_id: String, message: String },

    // The settings (card MOE-1224, stage 7 of the Rune app).
    /// Every setting, the bots and the permission rules. A secret is only said to be set or not.
    GetPreferences,
    /// Writes one setting.
    SetPreference { preference: Preference },
    /// The engines on the host's computer, their accounts and what is left of each one's plan.
    ListAccounts,
    EditAccounts { edit: AccountEdit },
    EditBots { edit: BotEdit },
    /// Takes `remove` off the list and puts `add` in its place (at the end without it), in one step.
    EditPermissions {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remove: Option<PermRule>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        add: Option<PermRule>,
    },
    /// The files with the rules and the memory of the agents: the global ones and each project's.
    ListRuleFiles,
    /// `path` as `ListRuleFiles` gives it.
    GetRuleFile { path: String },
    /// `opened` is the text the edit started from; when the file has another one by now it is refused, unless `force`.
    SetRuleFile {
        path: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opened: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        force: bool,
    },

    // The devices and the connections (card MOE-1224). The daemon answers them, not the Host.
    /// Whether other devices reach this Moe, where, and who may open the web client.
    GetRemoteAccess,
    /// On asks the person at the host's computer to confirm. Off closes every connection.
    SetRemoteAccess { on: bool },
    /// Opens a pairing for one device, in place of the one that was open. `scope` is `read` or `control`.
    PairDevice {
        scope: String,
        /// The code is of the Moe of this machine, which opens this one for its devices (ADR 0192). Absent: of this Moe.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    StopPairing,
    /// Takes every device off and closes their connections.
    RevokeAllDevices,
    /// What the devices did, the newest first; 100 lines without `limit`, at most 500.
    ListDeviceHistory {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// Who may open the web client, whole.
    SetWebAccess { access: WebAccess },
    /// The other Moes this computer has a token for.
    ListConnections,
    EditConnections { edit: ConnectionEdit },
    /// Connects to one of them and hangs up; a token it refuses is forgotten.
    TestConnection { address: String },
    /// The Moes that can be opened through this one (ADR 0192).
    ListPeers,
    /// Lets the devices of the Moe at a machine of the list open this one through it, once the person at this computer confirms. Without
    /// `machine`, no more.
    OfferThrough {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },

    // The machines that run tasks, and the plugins (card MOE-1224). The daemon answers for the machines, the Host for the plugins.
    /// The user's list, how many tasks a project may have on each, and what this computer runs at once.
    ListMachines,
    EditMachines { edit: MachineEdit },
    /// How many tasks and checks of a project run at once on a machine, from 1 to `Machines.max_slots`.
    SetMachineSlots { project: String, machine: String, slots: u32 },
    /// Connects once to a machine of the list, asking for no password, and says what it has.
    TestMachine { machine: String },
    /// What is missing to have a Moe running there, with the commands. Nothing is installed.
    GetMachineSetup { machine: String },
    ListPlugins,
    /// Turning one on approves the permissions `ListPlugins` shows for it.
    SetPluginEnabled { name: String, on: bool },
    /// Opens the folder of the user's plugins on the host's screen.
    OpenPluginsFolder,
    /// The source of a new plugin, in that folder. It loads after it is built.
    CreatePlugin { name: String },

    // The group chat, and an app made from an idea (card MOE-1224).
    /// Who is in a group chat, and who is at work there.
    GetGroup { session_id: String },
    /// The person saw the Hub up to item `upto` (ADR 0198). Answered with `Ack`.
    MarkHubSeen { session_id: String, upto: usize },
    /// A message that answers item `index` of a group chat: it goes with a quote of it, and to the project that wrote it when it calls nobody.
    ReplyInGroup { session_id: String, index: usize, message: String },
    /// A new conversation that starts by calling someone, answered with `SessionStarted`: a bot, in a project's folder ("@Moe ..."), or,
    /// without a project, a group chat, whose message goes to who it calls.
    StartChat {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        message: String,
    },
    /// What Moe would make of an idea. Nothing is written. Without `parent`, the folder of the last one.
    PlanProject {
        idea: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    /// The person said yes to a plan: makes the folder `parent`/`name` with its repository and its cards, and starts its orchestrator. A
    /// folder that is there is refused.
    CreateProject { idea: String, parent: String, name: String },
    /// What is left for the person to do outside Moe, looked at now.
    GetProjectSetup { project: String },

    // What is said on an issue (card MOE-1590).
    /// The comments of a card, who of the council it is marked with and what is known of its impact.
    GetCardTalk { card: i64 },
    /// The rounds of the review of a card, and what it lacks to go in (card MOE-1591).
    GetCardReviews { card: i64 },
    /// The person writes on an issue. "@Conselho/UX" in the words calls that member.
    CommentCard {
        card: i64,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<i64>,
        /// The file it is about, from the top folder of the project, and its line in the branch. Additive in v1 (card MOE-1592).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<i64>,
        /// The words of that line as the person saw them, which the branch may no longer have there. Without it, they are read from its tip.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quote: Option<String>,
    },
    /// What the branch of a card changes (card MOE-1592), and one file of it as `git diff` writes it, which comes as `GetFileDiff` does.
    GetCardChanges { card: i64 },
    GetCardDiff { card: i64, path: String },
    /// What a test of a round of the review wrote.
    GetTestLog { card: i64, round: i64, test: String },
    /// The person says the way of an issue is wrong: it is a draft again, with the reason, and who made it stops.
    RefuseCard { card: i64, why: String },
    /// Tries again the answer of a member that could not, or, with no comment, the reading of the impact.
    RetryComment {
        card: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        comment: Option<i64>,
    },
    /// Marks an issue with a member of the council (`ux`), or takes the mark out.
    MarkCardMember { card: i64, member: String, on: bool },
    /// The skill a member of a project's council has loaded; empty is the one it starts with.
    SetMemberSkill { project: String, member: String, skill: String },
    /// Whether the agents of a project may ask its council.
    SetMemberAsk { project: String, on: bool },

    // A conversation that goes to another computer (card MOE-1610, ADR 0238). Each is one step of one of the two Hosts, asked for by the window
    // that leads. Additive in v1.
    /// The moves this Host has a side of. Refused while they are off and none has to be ended.
    ListMoves,
    /// What the person is told before the conversation goes. Nothing changes.
    AskMove { session_id: String },
    /// What a conversation of this repository and engine would find here. Nothing changes.
    LookMove {
        repository: String,
        agent: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
    /// This window leads the move from now on, or does not any more. One leads at a time, and the steps of a move that began are taken from no
    /// other. `window` is drawn by the window, so one whose connection fell is known when it comes back.
    LeadMove { id: String, window: String, on: bool },
    /// The conversation begins to leave: it is held, and packed for the Host that said `to`. Who asks leads it.
    LeaveMove {
        session_id: String,
        window: String,
        to: crate::MoveLook,
        /// The one of `to.projects` it goes on in.
        project: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        /// The answer of the person: all the engine remembers, or the summary.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        whole: Option<bool>,
    },
    /// Packs again what was being packed; of what is packed, the same answer.
    PackMove { id: String },
    /// A piece of the package from `offset`, while it is packed, for who began the move and no other.
    ReadMove { id: String, offset: u64 },
    /// A piece of a package of `size` bytes. What does not begin where the last one ended is not written; the answer says where that is. With no
    /// `data`, only the answer.
    PutMove { id: String, offset: u64, size: u64, data: crate::SecretText },
    /// The package is whole: the conversation is put in its places, and waits.
    ReceiveMove {
        id: String,
        size: u64,
        sha256: String,
        project: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        /// With its summary, though the file of the engine came.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        words: bool,
    },
    /// The origin stops for good, with the receipt of the destination.
    CloseMove { receipt: crate::MoveReceipt },
    /// The destination goes on with the conversation, with the proof that the origin closed.
    OpenMove { id: String, proof: crate::SecretText },
    /// The destination opened.
    SettleMove { id: String },
    /// The origin keeps the conversation.
    GiveUpMove { id: String },
    /// The destination lets go of what came, with the proof that the origin gave it up.
    DropMove { id: String, proof: crate::SecretText },
}

impl Command {
    /// Every `type` string, in declaration order. Golden fixtures must cover each one.
    pub const KINDS: &'static [&'static str] = &[
        "list_projects", "list_sessions", "get_session", "get_transcript_page", "get_session_digest", "search_sessions", "board_snapshot", "get_card", "get_blob", "list_dir", "export_session", "list_branches", "list_notices",
        "new_session", "send", "steer", "cancel", "answer_permission", "stop", "archive",
        "rename_session", "fork_session", "delete_sessions", "move_session", "promote_orchestrator", "open_folder",
        "add_project", "new_project", "start_orchestrator", "edit_project", "remove_project", "switch_branch", "edit_sidebar",
        "dismiss_notice", "act_notice",
        "upload_blob", "upload_file", "upload_chunk", "upload_finish",
        "move_card", "decide_card", "acknowledge_consequences",
        "set_autopilot", "set_gate", "set_fsd", "set_council_pick", "council_overturn",
        "term_open", "term_input", "term_resize", "term_close",
        "open_stream", "close_stream", "stream_credit", "forward_port", "unforward_port", "list_views", "open_view", "close_view", "act_on_view", "share_view", "pass_turn",
        "list_devices", "revoke_device", "grant_scope", "ping",
        "get_card_log", "edit_card", "create_bundle", "edit_bundle", "list_design_frames", "list_design_files", "install_design_editor", "open_design_file", "save_design_file", "link_design", "mark_design_seen", "list_watchers", "watch_pr", "pause_watcher", "remove_watcher",
        "get_board_settings", "start_card", "queue_card", "stop_card", "set_start_queue", "set_worker_limit", "set_global_worker_limit", "set_team_pick",
        "integrate_card", "list_council_decisions", "get_project_rules", "set_project_rules", "list_adrs", "get_adr", "get_diary", "list_project_files", "get_project_file", "get_source_file", "save_source_file", "find_symbols", "get_code_map", "get_symbol", "set_code_map", "list_worktrees", "list_saved_views", "get_saved_view", "remove_saved_view", "set_base_branch", "migrate_sessions",
        "list_machine_workers", "set_machine_worker_limit", "list_engines",
        "get_composer", "find_in_session", "find_mentions", "list_tasks", "read_task_output", "list_places", "symbol_map", "fork_session_at", "rewind_session", "retry_message", "edit_message", "open_artifact",
        "cancel_task", "cancel_watch", "act_on_queued", "set_session_model", "set_perm_mode", "set_contract", "clear_session", "remember_rule", "set_task_place", "run_project_here", "send_suggestion", "answer_plan", "answer_draft", "edit_parts", "wake_session", "migrate_session",
        "get_github_board",
        "set_github_board",
        "preview_github_board",
        "set_card_public",
        "list_term_tabs", "read_term", "open_task_terminal", "list_project_tasks", "run_task", "set_project_tasks",
        "get_changes", "get_file_diff", "stage_changes", "commit_changes", "push_changes", "get_pull_request_page", "review_changes", "get_blast_radius", "set_blast_radius",
        "get_machine_use", "measure_disk", "end_process", "remove_worktree",
        "get_design", "render_design", "get_design_layers", "pick_design_layer", "add_design_comment", "reply_design_comment", "resolve_design_comment", "preview_design", "get_plugin_ui", "get_plugin_view", "run_plugin_action", "press_agent_band", "get_side_chat", "send_side_chat",
        "get_preferences", "set_preference", "list_accounts", "edit_accounts", "edit_bots", "edit_permissions", "list_rule_files", "get_rule_file", "set_rule_file",
        "get_remote_access", "set_remote_access", "pair_device", "stop_pairing", "revoke_all_devices", "list_device_history", "set_web_access", "list_connections", "edit_connections", "test_connection", "list_peers", "offer_through",
        "list_machines", "edit_machines", "set_machine_slots", "test_machine", "get_machine_setup", "list_plugins", "set_plugin_enabled", "open_plugins_folder", "create_plugin",
        "get_group", "reply_in_group", "start_chat", "plan_project", "create_project", "get_project_setup",
        "get_card_talk", "get_card_reviews", "comment_card", "get_card_changes", "get_card_diff", "get_test_log", "refuse_card", "retry_comment", "mark_card_member", "set_member_skill", "set_member_ask",
        "list_moves", "ask_move", "look_move", "lead_move", "leave_move", "pack_move", "read_move", "put_move", "receive_move", "close_move", "open_move", "settle_move", "give_up_move", "drop_move",
    ];

    /// The wire `type` of this command (for logs and the audit trail). The match has no
    /// wildcard: a new variant fails to compile until it is named here and in [`Self::KINDS`].
    pub fn kind(&self) -> &'static str {
        match self {
            Command::ListProjects => "list_projects",
            Command::ListSessions { .. } => "list_sessions",
            Command::GetSession { .. } => "get_session",
            Command::GetTranscriptPage { .. } => "get_transcript_page",
            Command::GetSessionDigest { .. } => "get_session_digest",
            Command::SearchSessions { .. } => "search_sessions",
            Command::BoardSnapshot { .. } => "board_snapshot",
            Command::GetCard { .. } => "get_card",
            Command::GetBlob { .. } => "get_blob",
            Command::ListDir { .. } => "list_dir",
            Command::ExportSession { .. } => "export_session",
            Command::ListBranches { .. } => "list_branches",
            Command::ListNotices => "list_notices",
            Command::NewSession { .. } => "new_session",
            Command::Send { .. } => "send",
            Command::Steer { .. } => "steer",
            Command::Cancel { .. } => "cancel",
            Command::AnswerPermission { .. } => "answer_permission",
            Command::Stop { .. } => "stop",
            Command::Archive { .. } => "archive",
            Command::RenameSession { .. } => "rename_session",
            Command::ForkSession { .. } => "fork_session",
            Command::DeleteSessions { .. } => "delete_sessions",
            Command::MoveSession { .. } => "move_session",
            Command::PromoteOrchestrator { .. } => "promote_orchestrator",
            Command::OpenFolder { .. } => "open_folder",
            Command::AddProject { .. } => "add_project",
            Command::NewProject { .. } => "new_project",
            Command::StartOrchestrator { .. } => "start_orchestrator",
            Command::EditProject { .. } => "edit_project",
            Command::RemoveProject { .. } => "remove_project",
            Command::SwitchBranch { .. } => "switch_branch",
            Command::EditSidebar { .. } => "edit_sidebar",
            Command::DismissNotice { .. } => "dismiss_notice",
            Command::ActNotice { .. } => "act_notice",
            Command::UploadBlob { .. } => "upload_blob",
            Command::UploadFile { .. } => "upload_file",
            Command::UploadChunk { .. } => "upload_chunk",
            Command::UploadFinish { .. } => "upload_finish",
            Command::MoveCard { .. } => "move_card",
            Command::DecideCard { .. } => "decide_card",
            Command::AcknowledgeConsequences { .. } => "acknowledge_consequences",
            Command::SetAutopilot { .. } => "set_autopilot",
            Command::SetGate { .. } => "set_gate",
            Command::SetFsd { .. } => "set_fsd",
            Command::SetCouncilPick { .. } => "set_council_pick",
            Command::CouncilOverturn { .. } => "council_overturn",
            Command::TermOpen { .. } => "term_open",
            Command::TermInput { .. } => "term_input",
            Command::TermResize { .. } => "term_resize",
            Command::TermClose { .. } => "term_close",
            Command::OpenStream { .. } => "open_stream",
            Command::CloseStream { .. } => "close_stream",
            Command::StreamCredit { .. } => "stream_credit",
            Command::ForwardPort { .. } => "forward_port",
            Command::UnforwardPort { .. } => "unforward_port",
            Command::ListViews => "list_views",
            Command::OpenView { .. } => "open_view",
            Command::CloseView { .. } => "close_view",
            Command::ActOnView { .. } => "act_on_view",
            Command::ShareView { .. } => "share_view",
            Command::PassTurn { .. } => "pass_turn",
            Command::ListDevices => "list_devices",
            Command::RevokeDevice { .. } => "revoke_device",
            Command::GrantScope { .. } => "grant_scope",
            Command::Ping => "ping",
            Command::GetCardLog { .. } => "get_card_log",
            Command::EditCard { .. } => "edit_card",
            Command::CreateBundle { .. } => "create_bundle",
            Command::EditBundle { .. } => "edit_bundle",
            Command::ListDesignFrames { .. } => "list_design_frames",
            Command::ListDesignFiles { .. } => "list_design_files",
            Command::InstallDesignEditor => "install_design_editor",
            Command::OpenDesignFile { .. } => "open_design_file",
            Command::SaveDesignFile { .. } => "save_design_file",
            Command::LinkDesign { .. } => "link_design",
            Command::MarkDesignSeen { .. } => "mark_design_seen",
            Command::ListWatchers { .. } => "list_watchers",
            Command::WatchPr { .. } => "watch_pr",
            Command::PauseWatcher { .. } => "pause_watcher",
            Command::RemoveWatcher { .. } => "remove_watcher",
            Command::GetBoardSettings { .. } => "get_board_settings",
            Command::StartCard { .. } => "start_card",
            Command::QueueCard { .. } => "queue_card",
            Command::StopCard { .. } => "stop_card",
            Command::SetStartQueue { .. } => "set_start_queue",
            Command::SetWorkerLimit { .. } => "set_worker_limit",
            Command::SetGlobalWorkerLimit { .. } => "set_global_worker_limit",
            Command::SetTeamPick { .. } => "set_team_pick",
            Command::IntegrateCard { .. } => "integrate_card",
            Command::ListCouncilDecisions { .. } => "list_council_decisions",
            Command::GetProjectRules { .. } => "get_project_rules",
            Command::SetProjectRules { .. } => "set_project_rules",
            Command::ListAdrs { .. } => "list_adrs",
            Command::GetAdr { .. } => "get_adr",
            Command::GetDiary { .. } => "get_diary",
            Command::ListProjectFiles { .. } => "list_project_files",
            Command::GetProjectFile { .. } => "get_project_file",
            Command::GetSourceFile { .. } => "get_source_file",
            Command::SaveSourceFile { .. } => "save_source_file",
            Command::FindSymbols { .. } => "find_symbols",
            Command::GetCodeMap { .. } => "get_code_map",
            Command::GetSymbol { .. } => "get_symbol",
            Command::SetCodeMap { .. } => "set_code_map",
            Command::ListWorktrees { .. } => "list_worktrees",
            Command::ListSavedViews { .. } => "list_saved_views",
            Command::GetSavedView { .. } => "get_saved_view",
            Command::RemoveSavedView { .. } => "remove_saved_view",
            Command::SetBaseBranch { .. } => "set_base_branch",
            Command::MigrateSessions { .. } => "migrate_sessions",
            Command::ListMachineWorkers => "list_machine_workers",
            Command::SetMachineWorkerLimit { .. } => "set_machine_worker_limit",
            Command::ListEngines => "list_engines",
            Command::GetComposer { .. } => "get_composer",
            Command::FindInSession { .. } => "find_in_session",
            Command::FindMentions { .. } => "find_mentions",
            Command::ListTasks { .. } => "list_tasks",
            Command::ReadTaskOutput { .. } => "read_task_output",
            Command::ListPlaces { .. } => "list_places",
            Command::SymbolMap { .. } => "symbol_map",
            Command::ForkSessionAt { .. } => "fork_session_at",
            Command::RewindSession { .. } => "rewind_session",
            Command::RetryMessage { .. } => "retry_message",
            Command::EditMessage { .. } => "edit_message",
            Command::OpenArtifact { .. } => "open_artifact",
            Command::CancelTask { .. } => "cancel_task",
            Command::CancelWatch { .. } => "cancel_watch",
            Command::ActOnQueued { .. } => "act_on_queued",
            Command::SetSessionModel { .. } => "set_session_model",
            Command::SetPermMode { .. } => "set_perm_mode",
            Command::SetContract { .. } => "set_contract",
            Command::ClearSession { .. } => "clear_session",
            Command::RememberRule { .. } => "remember_rule",
            Command::SetTaskPlace { .. } => "set_task_place",
            Command::RunProjectHere { .. } => "run_project_here",
            Command::SendSuggestion { .. } => "send_suggestion",
            Command::AnswerPlan { .. } => "answer_plan",
            Command::AnswerDraft { .. } => "answer_draft",
            Command::EditParts { .. } => "edit_parts",
            Command::WakeSession { .. } => "wake_session",
            Command::MigrateSession { .. } => "migrate_session",
            Command::GetGithubBoard { .. } => "get_github_board",
            Command::SetGithubBoard { .. } => "set_github_board",
            Command::PreviewGithubBoard { .. } => "preview_github_board",
            Command::SetCardPublic { .. } => "set_card_public",
            Command::ListTermTabs { .. } => "list_term_tabs",
            Command::ReadTerm { .. } => "read_term",
            Command::OpenTaskTerminal { .. } => "open_task_terminal",
            Command::ListProjectTasks { .. } => "list_project_tasks",
            Command::RunTask { .. } => "run_task",
            Command::SetProjectTasks { .. } => "set_project_tasks",
            Command::GetChanges { .. } => "get_changes",
            Command::GetFileDiff { .. } => "get_file_diff",
            Command::StageChanges { .. } => "stage_changes",
            Command::CommitChanges { .. } => "commit_changes",
            Command::PushChanges { .. } => "push_changes",
            Command::GetPullRequestPage { .. } => "get_pull_request_page",
            Command::ReviewChanges { .. } => "review_changes",
            Command::GetBlastRadius { .. } => "get_blast_radius",
            Command::SetBlastRadius { .. } => "set_blast_radius",
            Command::GetMachineUse => "get_machine_use",
            Command::MeasureDisk => "measure_disk",
            Command::EndProcess { .. } => "end_process",
            Command::RemoveWorktree { .. } => "remove_worktree",
            Command::GetDesign { .. } => "get_design",
            Command::RenderDesign { .. } => "render_design",
            Command::GetDesignLayers { .. } => "get_design_layers",
            Command::PickDesignLayer { .. } => "pick_design_layer",
            Command::AddDesignComment { .. } => "add_design_comment",
            Command::ReplyDesignComment { .. } => "reply_design_comment",
            Command::ResolveDesignComment { .. } => "resolve_design_comment",
            Command::PreviewDesign { .. } => "preview_design",
            Command::GetPluginUi { .. } => "get_plugin_ui",
            Command::GetPluginView { .. } => "get_plugin_view",
            Command::RunPluginAction { .. } => "run_plugin_action",
            Command::PressAgentBand { .. } => "press_agent_band",
            Command::GetSideChat { .. } => "get_side_chat",
            Command::SendSideChat { .. } => "send_side_chat",
            Command::GetPreferences => "get_preferences",
            Command::SetPreference { .. } => "set_preference",
            Command::ListAccounts => "list_accounts",
            Command::EditAccounts { .. } => "edit_accounts",
            Command::EditBots { .. } => "edit_bots",
            Command::EditPermissions { .. } => "edit_permissions",
            Command::ListRuleFiles => "list_rule_files",
            Command::GetRuleFile { .. } => "get_rule_file",
            Command::SetRuleFile { .. } => "set_rule_file",
            Command::GetRemoteAccess => "get_remote_access",
            Command::SetRemoteAccess { .. } => "set_remote_access",
            Command::PairDevice { .. } => "pair_device",
            Command::StopPairing => "stop_pairing",
            Command::RevokeAllDevices => "revoke_all_devices",
            Command::ListDeviceHistory { .. } => "list_device_history",
            Command::SetWebAccess { .. } => "set_web_access",
            Command::ListConnections => "list_connections",
            Command::EditConnections { .. } => "edit_connections",
            Command::TestConnection { .. } => "test_connection",
            Command::ListPeers => "list_peers",
            Command::OfferThrough { .. } => "offer_through",
            Command::ListMachines => "list_machines",
            Command::EditMachines { .. } => "edit_machines",
            Command::SetMachineSlots { .. } => "set_machine_slots",
            Command::TestMachine { .. } => "test_machine",
            Command::GetMachineSetup { .. } => "get_machine_setup",
            Command::ListPlugins => "list_plugins",
            Command::SetPluginEnabled { .. } => "set_plugin_enabled",
            Command::OpenPluginsFolder => "open_plugins_folder",
            Command::CreatePlugin { .. } => "create_plugin",
            Command::GetGroup { .. } => "get_group",
            Command::MarkHubSeen { .. } => "mark_hub_seen",
            Command::ReplyInGroup { .. } => "reply_in_group",
            Command::StartChat { .. } => "start_chat",
            Command::PlanProject { .. } => "plan_project",
            Command::CreateProject { .. } => "create_project",
            Command::GetProjectSetup { .. } => "get_project_setup",
            Command::GetCardTalk { .. } => "get_card_talk",
            Command::GetCardReviews { .. } => "get_card_reviews",
            Command::CommentCard { .. } => "comment_card",
            Command::GetCardChanges { .. } => "get_card_changes",
            Command::GetCardDiff { .. } => "get_card_diff",
            Command::GetTestLog { .. } => "get_test_log",
            Command::RefuseCard { .. } => "refuse_card",
            Command::RetryComment { .. } => "retry_comment",
            Command::MarkCardMember { .. } => "mark_card_member",
            Command::SetMemberSkill { .. } => "set_member_skill",
            Command::SetMemberAsk { .. } => "set_member_ask",
            Command::ListMoves => "list_moves",
            Command::AskMove { .. } => "ask_move",
            Command::LookMove { .. } => "look_move",
            Command::LeadMove { .. } => "lead_move",
            Command::LeaveMove { .. } => "leave_move",
            Command::PackMove { .. } => "pack_move",
            Command::ReadMove { .. } => "read_move",
            Command::PutMove { .. } => "put_move",
            Command::ReceiveMove { .. } => "receive_move",
            Command::CloseMove { .. } => "close_move",
            Command::OpenMove { .. } => "open_move",
            Command::SettleMove { .. } => "settle_move",
            Command::GiveUpMove { .. } => "give_up_move",
            Command::DropMove { .. } => "drop_move",
        }
    }
}
