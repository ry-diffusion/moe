use serde::{Deserialize, Serialize};

use crate::Consequences;

/// How a message reaches a session that is running (sessions MCP `send_message.priority`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// Interrupt the current turn; the message runs next.
    Now,
    /// Join the current turn without stopping it.
    #[default]
    Next,
    /// Wait for the turn to end.
    Later,
}

impl Delivery {
    pub const ALL: [Delivery; 3] = [Delivery::Now, Delivery::Next, Delivery::Later];
}

/// A session's state, as `list_sessions` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Running,
    Idle,
    Connecting,
    Closed,
    /// A status from a newer daemon.
    #[serde(other)]
    Unknown,
}

impl SessionStatus {
    pub const ALL: [SessionStatus; 4] = [SessionStatus::Running, SessionStatus::Idle, SessionStatus::Connecting, SessionStatus::Closed];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanStatus {
    Pending,
    Running,
    Done,
}

/// One step of a session's plan (`session_json.plan`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
    pub content: String,
    pub status: PlanStatus,
}

impl From<&moe_core::Step> for PlanStep {
    fn from(s: &moe_core::Step) -> Self {
        let status = match s.status {
            moe_core::StepStatus::Pending => PlanStatus::Pending,
            moe_core::StepStatus::Running => PlanStatus::Running,
            moe_core::StepStatus::Done => PlanStatus::Done,
        };
        PlanStep { content: s.content.clone(), status }
    }
}

/// A session, the shape of the sessions MCP's `session_json`. `session_id` is the stable
/// key, never a per-launch numeric id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub session_id: String,
    pub title: String,
    /// `claude`, `codex`, `agy`, ...
    pub agent: String,
    pub cwd: String,
    pub status: SessionStatus,
    /// The key of the session that started this one.
    pub parent: Option<String>,
    pub plan: Vec<PlanStep>,
    pub last_message: Option<String>,
    pub turns: u32,
    pub tokens: u64,
}

/// The board's lanes (`board_move.lane`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    Inbox,
    Building,
    Validating,
    NeedsYou,
    Ready,
    Done,
}

impl Lane {
    pub const ALL: [Lane; 6] = [Lane::Inbox, Lane::Building, Lane::Validating, Lane::NeedsYou, Lane::Ready, Lane::Done];
}

/// A card as the board mirror shows it (the `board_list` card).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CardView {
    pub id: i64,
    pub title: String,
    pub lane: Lane,
    #[serde(default)]
    pub urgent: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spec: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The worker's session key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub tokens: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consequences: Option<Consequences>,
}

/// An image attached to a message: bytes travel once through `upload_blob`/`get_blob`, items
/// refer to them by hash (the shape `moe_core::Img` is stored in).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageRef {
    pub mime: String,
    pub sha256: String,
}
