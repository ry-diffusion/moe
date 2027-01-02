//! The values and parts of the new interface (ADR 0135 item 4). It knows no Host, no app state and no words: the caller brings those.
//!
//! A colour, a measure, a spring or a duration is written here and nowhere else (`crates/moe-ui/tests/it/values.rs` refuses it outside). Most
//! parts are `rune-kit`'s, dressed by the [`Kit`](rune_kit::Kit) that [`values::kit`] fills; only those with a motion of their own are wrapped,
//! and that motion lives inside the part.

pub mod ask;
pub mod beside;
pub mod board;
pub mod button;
pub mod check;
pub mod code;
pub mod columns;
pub mod commands;
pub mod composer;
pub mod containers;
pub mod controls;
pub mod create;
pub mod dialog;
pub mod diary;
pub mod diff;
pub mod feedback;
pub mod floating;
pub mod gallery;
pub mod group;
pub mod home;
pub mod icons;
pub mod lens;
mod loader_shapes;
pub mod menu;
pub mod motion;
pub mod moving;
pub mod nav;
pub mod overview;
pub mod panel;
pub mod result;
pub mod review;
pub mod settings;
pub mod swipe;
pub mod talk;
pub mod terminal;
pub mod tree;
pub mod values;
pub mod viewer;

pub use nav::{Above, Width, above, bar_h, width};
pub use values::*;
