use serde::{Deserialize, Serialize};

use crate::{Delivery, ImageRef, Lane, Remember, SessionStatus};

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
    GetBlob { sha256: String },
    /// A directory under a project root.
    ListDir { path: String },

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
        answers: Option<serde_json::Map<String, serde_json::Value>>,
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
    },
    /// Archives the session, or unarchives it when it already is. With `session_ids` the whole set
    /// (`session_id` and those) shares one target: archive, unless every one already is archived.
    Archive {
        session_id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        session_ids: Vec<String>,
    },
    UploadBlob {
        mime: String,
        /// Standard base64.
        data: String,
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

    // Terminal.
    TermOpen {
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
    OpenStream { port: u16 },
    ForwardPort { port: u16 },
    UnforwardPort { port: u16 },

    // Devices.
    ListDevices,
    RevokeDevice { device_id: String },
    GrantScope { device_id: String, scope: String },

    Ping,
}

impl Command {
    /// Every `type` string, in declaration order. Golden fixtures must cover each one.
    pub const KINDS: &'static [&'static str] = &[
        "list_projects", "list_sessions", "get_session", "get_transcript_page", "board_snapshot", "get_card", "get_blob", "list_dir",
        "new_session", "send", "steer", "cancel", "answer_permission", "stop", "archive", "upload_blob",
        "move_card", "decide_card", "acknowledge_consequences",
        "term_open", "term_input", "term_resize", "term_close",
        "open_stream", "forward_port", "unforward_port",
        "list_devices", "revoke_device", "grant_scope", "ping",
    ];

    /// The wire `type` of this command (for logs and the audit trail). The match has no
    /// wildcard: a new variant fails to compile until it is named here and in [`Self::KINDS`].
    pub fn kind(&self) -> &'static str {
        match self {
            Command::ListProjects => "list_projects",
            Command::ListSessions { .. } => "list_sessions",
            Command::GetSession { .. } => "get_session",
            Command::GetTranscriptPage { .. } => "get_transcript_page",
            Command::BoardSnapshot { .. } => "board_snapshot",
            Command::GetCard { .. } => "get_card",
            Command::GetBlob { .. } => "get_blob",
            Command::ListDir { .. } => "list_dir",
            Command::NewSession { .. } => "new_session",
            Command::Send { .. } => "send",
            Command::Steer { .. } => "steer",
            Command::Cancel { .. } => "cancel",
            Command::AnswerPermission { .. } => "answer_permission",
            Command::Stop { .. } => "stop",
            Command::Archive { .. } => "archive",
            Command::UploadBlob { .. } => "upload_blob",
            Command::MoveCard { .. } => "move_card",
            Command::DecideCard { .. } => "decide_card",
            Command::AcknowledgeConsequences { .. } => "acknowledge_consequences",
            Command::TermOpen { .. } => "term_open",
            Command::TermInput { .. } => "term_input",
            Command::TermResize { .. } => "term_resize",
            Command::TermClose { .. } => "term_close",
            Command::OpenStream { .. } => "open_stream",
            Command::ForwardPort { .. } => "forward_port",
            Command::UnforwardPort { .. } => "unforward_port",
            Command::ListDevices => "list_devices",
            Command::RevokeDevice { .. } => "revoke_device",
            Command::GrantScope { .. } => "grant_scope",
            Command::Ping => "ping",
        }
    }
}
