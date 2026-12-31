//! The map of the symbols of a project: what there is, and who uses it (card MOE-1444, `docs/specs/2026-12-29-a-map-of-symbols.md`).

use serde::{Deserialize, Serialize};

/// `GetCodeMap`: how the map is, and the symbols that were looked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeMap {
    pub state: MapState,
    /// What was looked for, the best first; with nothing looked for, what is used the most.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbols: Vec<CodeSymbol>,
    /// There are more than were listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
    /// How many of each kind have what was looked for, whatever kind was asked for. A kind with none is not here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<(SymbolKind, u32)>,
    /// Another number: the files were read again, so what was asked of a symbol may have changed.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rev: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum MapState {
    /// What makes the map does not run on this computer.
    Unavailable,
    Off,
    /// The program that makes it is on its way: this many bytes of so many.
    Getting { done: u64, of: u64 },
    /// It reads the project for the first time.
    Reading,
    /// `old`: the files changed and it could not read them again, so it may be behind.
    Ready {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        old: bool,
    },
    Failed { why: MapFailure },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapFailure {
    /// The program did not come.
    Download,
    /// What came is not what was expected, so it was thrown away.
    Changed,
    /// It could not be put in its place.
    Disk,
    /// It stopped while it read the project.
    Reading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Function,
    Method,
    Struct,
    Class,
    Enum,
    Trait,
    Interface,
    Type,
    /// Or what is kept outside of every function.
    #[serde(rename = "value")]
    Constant,
    /// Only who uses: what a file does outside of all it has with a name.
    File,
}

/// Something with a name in the source of a project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeSymbol {
    pub id: String,
    /// With what it is of: `Host::send_queued`.
    pub name: String,
    pub kind: SymbolKind,
    pub path: String,
    /// From 1.
    pub line: u32,
    /// How many use it for sure.
    pub users: u32,
}

/// `GetSymbol`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolUses {
    pub symbol: CodeSymbol,
    /// What it takes and gives, as it is written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// What its source says of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    pub used_by: Vec<SymbolUse>,
    pub uses: Vec<SymbolUse>,
    /// Of either there are more than were listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

/// One end of a use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolUse {
    pub symbol: CodeSymbol,
    /// Where it is used, in the file of who uses it. From 1.
    pub line: u32,
    /// Only the name is the same: it may be of something else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maybe: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub test: bool,
}
