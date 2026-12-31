//! Moe's interface, in Rune (ADR 0135): the projects with their sessions and one conversation, over any of the window's connections.
//!
//! The Host is on the other side of [`moe_proto::client::Client`]: commands out, envelopes in, never a wait. `tests/it/boundary.rs` refuses the Host,
//! the database, the disk, child processes and blocking calls here. The binary that connects the two is `crates/moe-app`.

pub mod account;
pub mod actions;
pub mod acts;
pub mod agent_browser;
pub mod app;
pub mod artifacts;
pub mod ask;
mod attach;
mod away;
pub mod bare;
pub mod beside;
pub mod board;
pub mod browser;
pub mod cards;
pub mod changes;
mod chin;
pub mod code;
mod commands;
pub mod complete;
pub mod composer;
mod connection;
mod contract;
pub mod create;
pub mod design;
mod diary;
pub mod files;
pub mod fixture;
pub mod group;
mod hub;
pub mod inside;
pub mod kept;
pub mod load;
mod machines;
pub mod manager;
pub mod model;
pub mod panel;
pub mod panes;
pub mod parts;
pub mod plugins;
mod project;
pub mod reading;
mod session;
pub mod settings;
pub mod sheets;
mod side;
pub mod swipe;
pub mod talk;
pub mod tasks;
pub mod term;
pub mod tree;
mod view;
pub mod views;
pub mod watch;
pub mod writes;
