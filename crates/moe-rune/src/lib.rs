//! Moe's new interface, in Rune (ADR 0135). Stage 0: a proof with the list of sessions and one conversation.
//!
//! The Host is on the other side of [`moe_proto::client::Client`]: commands out, envelopes in, never a wait. `tests/boundary.rs` refuses the Host,
//! the database, the disk, child processes and blocking calls here. The binary that connects the two is `crates/moe-rune-app`.

pub mod app;
pub mod fixture;
pub mod kit;
pub mod load;
pub mod model;
mod view;
