//! Pairing a new device (ADR 0049 section 7.4, card #489). The one conversation that needs no token: it happens on `/v1/pair`, where the
//! client sends a [`PairFrame`] with the one-time code the host printed, and the daemon answers a [`PairedFrame`] (success) or an
//! `Event::Error` envelope (refusal), then closes.
//!
//! The code and the token are secrets: neither type prints its value with `Debug`.

use serde::{Deserialize, Serialize};

use crate::wire::{self, WireError};

/// What the new device sends.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairRequest {
    /// The code from the host's console (case, spaces and dashes do not matter).
    pub code: String,
    /// What the device calls itself, as the host will list it.
    pub name: String,
}

impl std::fmt::Debug for PairRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairRequest").field("code", &"<redacted>").field("name", &self.name).finish()
    }
}

/// The frame of [`PairRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairFrame {
    pub pair: PairRequest,
}

/// What the daemon gives the device, once: the token is not stored on the host, only its hash.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paired {
    pub device_id: String,
    /// 256 bits, base64url. Sent as `Authorization: Bearer <token>` on the upgrade of `/v1`.
    pub token: String,
    /// `read` or `control`.
    pub scope: String,
}

impl std::fmt::Debug for Paired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Paired").field("device_id", &self.device_id).field("token", &"<redacted>").field("scope", &self.scope).finish()
    }
}

/// The frame of [`Paired`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedFrame {
    pub paired: Paired,
}

impl PairFrame {
    pub fn to_wire(&self) -> Result<Vec<u8>, WireError> {
        wire::encode(self)
    }
    pub fn from_wire(bytes: &[u8]) -> Result<Self, WireError> {
        wire::decode(bytes)
    }
}

impl PairedFrame {
    pub fn to_wire(&self) -> Result<Vec<u8>, WireError> {
        wire::encode(self)
    }
    pub fn from_wire(bytes: &[u8]) -> Result<Self, WireError> {
        wire::decode(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_and_debug_hides_secrets() {
        let req = PairFrame { pair: PairRequest { code: "ABCDE-FGHIJ".into(), name: "phone".into() } };
        assert_eq!(PairFrame::from_wire(&req.to_wire().unwrap()).unwrap(), req);
        let ok = PairedFrame { paired: Paired { device_id: "d-1".into(), token: "TOKENVALUE".into(), scope: "control".into() } };
        assert_eq!(PairedFrame::from_wire(&ok.to_wire().unwrap()).unwrap(), ok);
        let shown = format!("{req:?} {ok:?}");
        assert!(!shown.contains("ABCDE") && !shown.contains("TOKENVALUE"), "{shown}");
    }
}
