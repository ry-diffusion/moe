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

/// Why a command was refused: the typed error every call returns (ADR 0058). The client branches on
/// `code` and shows `message`; it never parses the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtoError {
    pub code: ErrorCode,
    pub message: String,
}

impl ProtoError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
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
        Self { code, message }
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
