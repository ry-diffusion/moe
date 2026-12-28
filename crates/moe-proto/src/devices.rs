//! The devices and the connections (card MOE-1224, stage 7 of the Rune app): remote access, pairing, the devices' history, the addresses
//! that may open the web client, and the other Moes this one connects to. A secret goes one way: the pairing code is in the answer of the
//! command that makes it and nowhere else, and a token or a push address only comes in.

use serde::{Deserialize, Serialize};

/// A text that is only ever sent to the host. Its `Debug` says nothing.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretText(pub String);

impl std::fmt::Debug for SecretText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// How other devices reach this Moe (`GetRemoteAccess`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteAccess {
    /// Whether a client can turn it on here. A Moe with no window opens it only when it is started with `--listen`.
    pub available: bool,
    /// Where it listens; absent when it is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// How many days a device may stay unused before it is taken off.
    pub idle_days: u32,
    /// The pairing that is open, without its code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing: Option<PairingState>,
    pub web: WebAccess,
    /// The addresses the environment of the host allows as well: they are not changed here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixed_origins: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixed_hosts: Vec<String>,
    /// The Moe this one is opened through, while that is on (`OfferThrough`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through: Option<Through>,
    /// The device that used the last code asked of another machine: it is in the list of that one, and not in the list here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_there: Option<String>,
}

/// Where the accounts of Moe are (`central/`). `moe-daemon account <address>` puts a computer in one of another server.
pub const ACCOUNT_SERVER: &str = "https://usemoe.zesmoi.com.br";

/// This Moe on the line of the one at `machine`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Through {
    /// Its name in the list of machines.
    pub machine: String,
    pub linked: bool,
    /// Why it is not linked, in the words of who said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The other Moe took this one off, so it does not try again by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped: bool,
    /// Where the person says yes, in a browser, while a central server waits for it (card MOE-1378).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
}

/// `ListPeers`: the Moes that can be opened through this one, at `/v1/to/<id>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peers {
    pub peers: Vec<Peer>,
    /// What the one that answers runs on, as [`Peer::kind`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub here: Option<String>,
    /// What the computers that run tasks are called, by what the tasks know each by, where the two differ (card MOE-1415).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub names: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub id: String,
    pub name: String,
    /// When it came on the line; of one that is away, when it was last here.
    pub since: i64,
    /// It is not on the line now, and cannot be opened until it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub away: bool,
    /// What it runs on: `mac`, `windows`, `linux`, or `server` for one with no screen. For the mark beside its name, and nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingState {
    pub address: String,
    pub scope: String,
    pub expires_at: i64,
}

/// Who may open the web client: the pages (`https://moe.example.com`) and the names they reach this Moe by (`moe.example.com:443`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebAccess {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub origins: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
}

/// The answer of `PairDevice`: the code works once, until `expires_at`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingCode {
    /// What the person types on the device.
    pub code: String,
    /// What the QR carries.
    pub uri: String,
    pub address: String,
    pub scope: String,
    pub expires_at: i64,
}

impl std::fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingCode").field("address", &self.address).field("scope", &self.scope).field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

/// `ListDeviceHistory`: the newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceHistory {
    pub actions: Vec<DeviceAction>,
}

/// One thing a device did, or was refused. What it was about is named (`card:12`), never its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceAction {
    pub at: i64,
    /// The command.
    pub action: String,
    /// `ok`, `denied`, `error`, ...
    pub result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// `ListConnections`: the other Moes this computer has a token for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connections {
    pub connections: Vec<ConnectionInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionInfo {
    /// `host:port`.
    pub address: String,
    /// Whether the token is still kept; without it the device has to pair again.
    pub token: bool,
}

/// What a Moe says, as text, on the line of one that offers itself through it (`/v1/link`): a device wants in. The other dials back at
/// `/v1/link/<open>`, sends one `+` once it has read the answer to its upgrade, and serves the protocol on that connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkAsk {
    pub open: u64,
    pub device: String,
    pub name: String,
    pub scope: String,
}

/// One change to the connections (`EditConnections`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ConnectionEdit {
    /// Keeps the token of the Moe at `address`, over the one it had.
    Save { address: String, token: SecretText },
    /// Forgets the address and its token.
    Remove { address: String },
}
