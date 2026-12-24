//! What the board commands of stage 5 of the Rune app carry (card #1125).

use serde::{Deserialize, Serialize};

/// A frame of a design document, as MCP `board_link_design` names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignRef {
    pub doc: String,
    pub frame: i64,
}

/// One line of a card's log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardLogEntry {
    /// Unix seconds.
    pub at: i64,
    /// `move`, `note`, `decision`, `gate`, `brief`, ...
    pub kind: String,
    pub text: String,
}

/// `GetCardLog`, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardLog {
    pub card: i64,
    pub entries: Vec<CardLogEntry>,
}

/// A frame of an open design document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignFrame {
    pub doc: String,
    pub page: String,
    pub frame: i64,
    pub name: String,
}

/// `ListDesignFrames`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignFrames {
    pub frames: Vec<DesignFrame>,
}

/// A watched pull request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatcherView {
    pub id: String,
    /// `owner/repo#7`.
    pub target: String,
    pub triggers: Vec<String>,
    /// `watching`, `fired`, `paused` or `ended`.
    pub state: String,
    /// Who hears of it: `session` or `board`.
    pub owner: String,
    /// Unix seconds.
    pub last_event: i64,
}

/// `ListWatchers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watchers {
    pub watchers: Vec<WatcherView>,
}
