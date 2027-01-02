//! A conversation that goes to another computer (MOE-1610, ADR 0238, docs/state-machines/move.md). Two Hosts never talk to each other: a window
//! connected to both asks each for its steps, and takes the package, the receipt and the proofs from one to the other. Those are
//! [`SecretText`], so no log of a command or of an answer has them.

use serde::{Deserialize, Serialize};

use crate::SecretText;

/// The most of a package one `ReadMove` gives and one `PutMove` takes, before base64. A frame holds it (ADR 0064).
pub const MOVE_PIECE: usize = 512 * 1024;

/// What a conversation waits for before it may go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveWait {
    Turn,
    Message,
    Question,
    Task,
    Terminal,
    Watch,
    Helper,
    Loading,
    /// From a newer Moe.
    #[serde(other)]
    Unknown,
}

/// `AskMove`: what the person is told before a conversation goes. Nothing changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveAsked {
    /// What it waits for. While there is any, the rest is empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<MoveWait>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub repository: String,
    /// The code of its engine.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agent: String,
    /// Who is signed in to the engine here. Only to be compared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<SecretText>,
    /// The file the engine takes the conversation up from is here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remembers: bool,
    /// The names of what would not go.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stays: Vec<String>,
    /// About how much would go.
    #[serde(default)]
    pub bytes: u64,
}

/// `LookMove`: what a conversation would find on this computer. It goes back whole in `LeaveMove`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveLook {
    /// The id this Host has in a move. It says nothing of the computer.
    pub host: String,
    pub repository: String,
    /// The projects here of that repository.
    pub projects: Vec<String>,
    /// The commits all of them have, which do not have to come.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<String>,
    /// The engine is here.
    pub engine: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<SecretText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free: Option<u64>,
}

/// `LeaveMove`, `PackMove`: the package is ready to be read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovePackage {
    pub id: String,
    pub size: u64,
    pub sha256: String,
    /// The engine takes the conversation up as it was. If not, it goes with its summary.
    pub whole: bool,
    /// The names of what does not go.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stays: Vec<String>,
}

/// `ReadMove`: the bytes of the package from where it was asked, in standard base64.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovePiece {
    pub data: SecretText,
}

/// `PutMove`: how much of the package is here. The next piece begins there, whatever was sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveHeld {
    pub bytes: u64,
}

/// `ReceiveMove`: all of it is there and waits. It is for the origin, which closes only with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveReceipt {
    pub id: String,
    /// The key the conversation has there.
    pub key: String,
    pub sha256: String,
    pub proof: SecretText,
}

/// `CloseMove`, `GiveUpMove`: how the origin ended it, for the destination.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveProof {
    pub proof: SecretText,
}

/// `DropMove`: the folder that stays there, because somebody changed it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveDropped {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// Where one side of a move is, as in docs/state-machines/move.md.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveState {
    Packing,
    Packed,
    Moved,
    Settled,
    Arriving,
    Waiting,
    Open,
    Undone,
    /// From a newer Moe. It is not touched.
    #[serde(other)]
    Unknown,
}

/// One side of a move, in the Host that is asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveSide {
    pub id: String,
    /// It is the origin's side.
    pub out: bool,
    pub state: MoveState,
    /// The conversation here, and the key it has on the other computer, once that is known.
    pub session_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub other: String,
    /// Of the origin: the Host it goes to ([`MoveLook::host`]), the project there and the account of the engine.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub to: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Of the origin, once it is packed: the size and the sha256 of the package, for who goes on after the window that had them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub size: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sha256: String,
    /// Of the origin: who asks is who began it, and only they read its package.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mine: bool,
    /// Another window leads it now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub led: bool,
    /// When it came to this state, in Unix seconds.
    pub at: i64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// `ListMoves`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moves {
    /// The id of this Host in a move.
    pub host: String,
    /// One may begin here. Off, the ones it has are told all the same.
    pub on: bool,
    /// A number no other connection of this run of the Host has: a window makes the name it leads by from it.
    pub client: u64,
    pub moves: Vec<MoveSide>,
}
