//! Window-free core of Moe: the chat transcript built from ACP updates, and the
//! orchestrator that reads a finished turn and decides what happens next.

pub mod agent_page;
pub mod ansi;
pub mod artifact;
pub mod attach;
pub mod blast_radius;
pub mod budget;
pub mod bundle;
pub mod changes;
pub mod code;
pub mod consequences;
pub mod contract;
pub mod council;
pub mod design;
pub mod diff;
pub mod docs;
pub mod grade;
pub mod group_chat;
pub mod icon;
pub mod keep_awake;
pub mod last_view;
pub mod loopguard;
pub mod machines;
pub mod member;
pub mod moe_cards;
pub mod migrate;
pub mod notice;
pub mod orchestrator;
pub mod permrules;
pub mod person;
pub mod persona;
pub mod present;
pub mod private;
pub mod repomap;
pub mod resources;
pub mod say;
pub mod search;
pub mod sidebar_layout;
pub mod mention;
pub mod merge;
pub mod slash;
pub mod sleep;
pub mod starter;
pub mod steps;
pub mod suggest;
pub mod tasks;
pub mod term_keys;
pub mod text;
pub mod tiles;
pub mod transcript;
pub mod version;
pub mod view;
pub mod web;

pub use artifact::{Artifact, ChartKind, ChartSpec, Segment, parse_chart, segments};
pub use icon::{ProjectIcon, discover as discover_icon};
pub use orchestrator::{Decision, Level, Next};
pub use transcript::*;

/// Phosphor icon path for `Icon::empty().path(..)` / `svg().path(..)`. Here, not in the UI, so
/// host code that names an icon in a card or notice shares it (ADR 0050); a test in `crates/moe`
/// checks every name used in any crate is bundled.
#[macro_export]
macro_rules! ph {
    ($name:literal) => {
        concat!("phosphor/", $name, ".svg")
    };
}

/// The role of a session another one started to do a part of its work (card MOE-1510). It is in the lists, with its name.
pub const HELPER: &str = "helper";

/// The role of a member of the council at work on an issue (card MOE-1590): it reads and comments, and nothing else.
pub const MEMBER: &str = "member";

/// A hidden helper session: a side chat, or a bot's helper (card #616, roles `bot` and `bot-board`). Lists, searches and batches skip them.
/// The bot roles are also the MCP roles `check_role` limits, so they are stored on the session and survive a restart.
pub fn is_side(role: &str) -> bool {
    matches!(role, "side" | "bot" | "bot-board")
}
