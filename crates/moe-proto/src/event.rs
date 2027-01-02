use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CardView, Item, ProtoError, Reply, RequestId, SettingsValues, Permission, SessionInfo, SessionStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    Info,
    Warn,
    Error,
}

/// Daemon to client. On the wire it is the `type` and `data` of an [`crate::Envelope`].
///
/// Items are `moe_core::Item` exactly as the store serializes them, so there is one shape.
/// A client that meets a `type` it does not know gets [`Event::Unknown`] and ignores it: decode
/// through [`crate::Envelope`] or [`Event::decode`], not through `Event`'s bare `Deserialize`,
/// which is strict.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    SessionUpserted { session: SessionInfo },
    ItemAppended { session_id: String, index: usize, #[serde(deserialize_with = "moe_core::lenient_item")] item: Item },
    ItemUpdated { session_id: String, index: usize, #[serde(deserialize_with = "moe_core::lenient_item")] item: Item },
    StatusChanged { session_id: String, status: SessionStatus },
    /// The session's transcript shrank or was replaced (`/clear`, a rewind, a compaction that dropped rows; card #721): a follower drops
    /// its window of THIS session and fetches the newest page again. `total` is how many items the transcript has now. Additive in v1
    /// (ADR 0058, 0063): a client from before this event decodes it as [`Event::Unknown`] and ignores it, and keeps the old rows.
    TranscriptReset { session_id: String, total: usize },
    PermissionRequested { session_id: String, index: usize, permission: Permission },
    CardChanged { card: CardView },
    /// The board changed; clients holding a snapshot refetch when this moves.
    BoardVersion { version: u64 },
    Notice {
        level: NoticeLevel,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
    },
    /// A setting changed (card #351). `values` are the new effective values by name (`autopilot`, `gate`, `fsd`,
    /// `council_<role>_agent`, `council_<role>_model`, `council_overturned`); `project` is absent for a global one.
    SettingsChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        values: SettingsValues,
    },
    /// The host's load, sent only while a client shows the Task Manager.
    ResourceSample { cpu_percent: f64, mem_bytes: u64, processes: u32 },
    TermOutput {
        tab: String,
        /// Base64 bytes.
        data: String,
    },
    /// A process Moe started listens on `port` (card #607): an offer to forward, never a forward. `session` is the session whose tree it
    /// is in (absent for a terminal's).
    PortDetected {
        port: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        process: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// The views the Host has, whenever one opens, closes, moves or changes hands.
    ViewsChanged { views: Vec<crate::ViewInfo> },
    /// Whose account the Host's computer is in changed, or their name or photo (card MOE-1381), or where the new conversations of a project start
    /// (card MOE-1609): `ListProjects` has it, and is asked for again.
    AccountChanged,
    /// A move of a conversation came to another state here, or another window leads it (card MOE-1610): `ListMoves` has it.
    MovesChanged,
    StreamData {
        stream: u32,
        /// Base64 bytes.
        data: String,
    },
    StreamClosed {
        stream: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Flow control: the daemon has consumed what the client sent on `stream`, and the client may send `bytes` more.
    StreamCredit { stream: u32, bytes: u32 },
    /// `resume_from` is older than the ring buffer: refetch snapshots, then continue from `head_seq`.
    Resync { head_seq: u64 },
    /// The successful answer to the command `id`.
    #[serde(rename = "result")]
    Reply {
        id: RequestId,
        #[serde(flatten)]
        reply: Reply,
    },
    /// A refused command (`id` is its id) or a connection-level problem (`id` absent).
    Error {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<RequestId>,
        #[serde(flatten)]
        error: ProtoError,
    },
    /// An event kind from a newer daemon. Never serialized meaningfully; produced by [`Event::decode`]
    /// (and so by [`crate::Envelope`]) for a `type` this version does not know.
    #[serde(skip_deserializing)]
    Unknown,
}

impl Event {
    /// Decodes `{"type":..,"data":..}` leniently: an unknown `type` becomes [`Event::Unknown`];
    /// a known `type` with a bad `data` is still an error.
    pub fn decode(json: &str) -> Result<Event, serde_json::Error> {
        Self::decode_value(serde_json::from_str(json)?)
    }

    /// [`Self::decode`] for a body that was parsed already (the envelope's flattened event). The `Value` stays here, in
    /// the implementation: no public type or signature carries one (ADR 0058, the ratchet in `tests/it/typed.rs`).
    pub(crate) fn decode_value(v: Value) -> Result<Event, serde_json::Error> {
        let known = v.get("type").and_then(Value::as_str).is_some_and(|t| Self::KINDS.contains(&t));
        if !known {
            return Ok(Event::Unknown);
        }
        // A `result` from before replies were typed has no `kind`, and a newer daemon may add a `kind`: either is an answer
        // whose shape this client cannot read.
        if v["type"] == "result" && !v["data"].get("kind").and_then(Value::as_str).is_some_and(|k| Reply::KINDS.contains(&k)) {
            let id = serde_json::from_value(v["data"]["id"].clone())?;
            return Ok(Event::Reply { id, reply: Reply::Unknown });
        }
        serde_json::from_value(v)
    }

    /// Every `type` string a client of this version knows, in declaration order.
    pub const KINDS: &'static [&'static str] = &[
        "session_upserted", "item_appended", "item_updated", "status_changed", "transcript_reset", "permission_requested", "card_changed", "board_version", "settings_changed", "notice",
        "resource_sample", "term_output", "port_detected", "views_changed", "account_changed", "moves_changed", "stream_data", "stream_closed", "stream_credit", "resync", "result", "error",
    ];

    /// The wire `type` (`"unknown"` for [`Event::Unknown`]). No wildcard, like [`crate::Command::kind`].
    pub fn kind(&self) -> &'static str {
        match self {
            Event::SessionUpserted { .. } => "session_upserted",
            Event::ItemAppended { .. } => "item_appended",
            Event::ItemUpdated { .. } => "item_updated",
            Event::StatusChanged { .. } => "status_changed",
            Event::TranscriptReset { .. } => "transcript_reset",
            Event::PermissionRequested { .. } => "permission_requested",
            Event::CardChanged { .. } => "card_changed",
            Event::BoardVersion { .. } => "board_version",
            Event::SettingsChanged { .. } => "settings_changed",
            Event::Notice { .. } => "notice",
            Event::ResourceSample { .. } => "resource_sample",
            Event::TermOutput { .. } => "term_output",
            Event::PortDetected { .. } => "port_detected",
            Event::ViewsChanged { .. } => "views_changed",
            Event::AccountChanged => "account_changed",
            Event::MovesChanged => "moves_changed",
            Event::StreamData { .. } => "stream_data",
            Event::StreamClosed { .. } => "stream_closed",
            Event::StreamCredit { .. } => "stream_credit",
            Event::Resync { .. } => "resync",
            Event::Reply { .. } => "result",
            Event::Error { .. } => "error",
            Event::Unknown => "unknown",
        }
    }
}
