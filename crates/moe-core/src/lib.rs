//! Window-free core of Moe: the chat transcript built from ACP updates, and the
//! orchestrator that reads a finished turn and decides what happens next.

pub mod ansi;
pub mod artifact;
pub mod blast_radius;
pub mod budget;
pub mod consequences;
pub mod council;
pub mod icon;
pub mod keep_awake;
pub mod loopguard;
pub mod migrate;
pub mod orchestrator;
pub mod permrules;
pub mod persona;
pub mod repomap;
pub mod sleep;
pub mod text;
pub mod transcript;
pub mod version;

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
