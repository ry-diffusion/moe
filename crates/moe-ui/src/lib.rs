//! Moe's views and view state (ADR 0049 section 2, amended by ADR 0050).
//!
//! Depends only on `gpui`, `moe-proto`, `moe-core`, `moe-i18n` (and `serde`): it must compile for
//! `wasm32-unknown-unknown`. Anything the browser cannot do goes through [`platform::Platform`].
//! Views that still read the shell's `Moe` entity stay in `crates/moe` until card #355.

pub mod exit;
pub mod group_chat;
pub mod mirror;
pub mod avatar;
pub mod avatar_art;
pub mod last_view;
pub mod motion;
pub mod nav;
pub mod platform;
pub mod scale;
pub mod shimmer;
pub mod spinner;
pub mod status;
pub mod tab;
pub mod theme;
pub mod tiles;

pub use moe_core::{ansi, text};
