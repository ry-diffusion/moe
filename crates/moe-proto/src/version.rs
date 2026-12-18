use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::ErrorCode;

/// The protocol major. It is the `v` of every frame and the `protocol` of the handshake.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProtoVersion(pub u32);

/// The version this crate speaks.
pub const PROTOCOL: ProtoVersion = ProtoVersion(1);

/// What kind of client connects; informs audit and defaults, never authorization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    Web,
    Desktop,
    /// A kind this version does not know (newer client).
    #[serde(other)]
    Other,
}

/// What the client says first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: ProtoVersion,
    pub client: ClientKind,
    /// Last `seq` the client saw in an earlier connection, to resume; `null` for a fresh start.
    pub resume_from: Option<u64>,
}

/// `{"hello":{...}}`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloFrame {
    pub hello: Hello,
}

/// The daemon's answer: the protocol range it serves and its head `seq`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub protocol_min: ProtoVersion,
    pub protocol_max: ProtoVersion,
    pub head_seq: u64,
    /// The device's scope (`read` or `control`, ADR 0064), so a client shows what it may do enabled. A hint for the UI only: the daemon
    /// checks the scope on every command. Absent from an older daemon (card #724).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

/// `{"welcome":{...}}`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WelcomeFrame {
    pub welcome: Welcome,
}

impl Hello {
    /// The version both sides speak, or `unsupported_protocol` when the client's is outside
    /// the daemon's range.
    pub fn negotiate(&self, supported: &RangeInclusive<ProtoVersion>) -> Result<ProtoVersion, ErrorCode> {
        if supported.contains(&self.protocol) { Ok(self.protocol) } else { Err(ErrorCode::UnsupportedProtocol) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiation_accepts_only_the_served_range() {
        let hello = |p| Hello { protocol: ProtoVersion(p), client: ClientKind::Web, resume_from: None };
        let served = ProtoVersion(1)..=ProtoVersion(2);
        assert_eq!(hello(2).negotiate(&served), Ok(ProtoVersion(2)));
        assert_eq!(hello(3).negotiate(&served), Err(ErrorCode::UnsupportedProtocol));
        assert_eq!(hello(0).negotiate(&served), Err(ErrorCode::UnsupportedProtocol));
    }

    #[test]
    fn unknown_client_kind_still_parses() {
        let h: HelloFrame = serde_json::from_str(r#"{"hello":{"protocol":1,"client":"toaster","resume_from":7}}"#).unwrap();
        assert_eq!(h.hello.client, ClientKind::Other);
        assert_eq!(h.hello.resume_from, Some(7));
    }
}
