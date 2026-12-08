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
    /// A code from a newer daemon.
    #[serde(other)]
    Unknown,
}
