use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CardView, Item, ProtoError, RequestId, Permission, SessionInfo, SessionStatus};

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
    ItemAppended { session_id: String, index: usize, item: Item },
    ItemUpdated { session_id: String, index: usize, item: Item },
    StatusChanged { session_id: String, status: SessionStatus },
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
        values: serde_json::Map<String, Value>,
    },
    /// The host's load, sent only while a client shows the Task Manager.
    ResourceSample { cpu_percent: f64, mem_bytes: u64, processes: u32 },
    TermOutput {
        tab: String,
        /// Base64 bytes.
        data: String,
    },
    PortDetected {
        port: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        process: Option<String>,
    },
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
    /// `resume_from` is older than the ring buffer: refetch snapshots, then continue from `head_seq`.
    Resync { head_seq: u64 },
    /// The successful answer to the command `id`.
    #[serde(rename = "result")]
    Reply { id: RequestId, data: Value },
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
    pub fn decode(v: Value) -> Result<Event, serde_json::Error> {
        let known = v.get("type").and_then(Value::as_str).is_some_and(|t| Self::KINDS.contains(&t));
        if known { serde_json::from_value(v) } else { Ok(Event::Unknown) }
    }

    /// Every `type` string a client of this version knows, in declaration order.
    pub const KINDS: &'static [&'static str] = &[
        "session_upserted", "item_appended", "item_updated", "status_changed", "permission_requested", "card_changed", "board_version", "settings_changed", "notice",
        "resource_sample", "term_output", "port_detected", "stream_data", "stream_closed", "resync", "result", "error",
    ];

    /// The wire `type` (`"unknown"` for [`Event::Unknown`]). No wildcard, like [`crate::Command::kind`].
    pub fn kind(&self) -> &'static str {
        match self {
            Event::SessionUpserted { .. } => "session_upserted",
            Event::ItemAppended { .. } => "item_appended",
            Event::ItemUpdated { .. } => "item_updated",
            Event::StatusChanged { .. } => "status_changed",
            Event::PermissionRequested { .. } => "permission_requested",
            Event::CardChanged { .. } => "card_changed",
            Event::BoardVersion { .. } => "board_version",
            Event::SettingsChanged { .. } => "settings_changed",
            Event::Notice { .. } => "notice",
            Event::ResourceSample { .. } => "resource_sample",
            Event::TermOutput { .. } => "term_output",
            Event::PortDetected { .. } => "port_detected",
            Event::StreamData { .. } => "stream_data",
            Event::StreamClosed { .. } => "stream_closed",
            Event::Resync { .. } => "resync",
            Event::Reply { .. } => "result",
            Event::Error { .. } => "error",
            Event::Unknown => "unknown",
        }
    }
}
