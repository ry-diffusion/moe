//! Moe's daemon-only core (ADR 0049 section 2, amended by ADR 0050). Native only, no GPUI.
//!
//! The shell (`crates/moe`) re-exports these modules at its crate root, so a path such as
//! `crate::store::read` keeps working while code moves here in groups.

// Code moved from the shell as it was (ADR 0050): lints that only fire once an item is `pub` in a
// library crate are allowed here instead of rewriting signatures.
#![allow(clippy::implicit_hasher)]

pub mod checkpoint;
pub mod iostats;
pub mod keep_awake;
pub mod limits;
pub mod memory;
pub mod moe_cards;
pub mod platform;
pub mod resources;
