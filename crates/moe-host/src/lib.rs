//! Moe's daemon-only core (ADR 0049 section 2, amended by ADR 0050). Native only, no GPUI.
//!
//! The shell (`crates/moe`) re-exports these modules at its crate root, so a path such as
//! `crate::store::read` keeps working while code moves here in groups.

// Code moved from the shell as it was (ADR 0050): lints that only fire once an item is `pub` in a
// library crate are allowed here instead of rewriting signatures.
#![allow(clippy::implicit_hasher)]
#![cfg_attr(test, allow(clippy::disallowed_methods))] // tests may spawn unnamed threads

/// True when this build of the crate keeps the store in memory (the `test-support` feature, which Cargo unifies into every binary of one
/// `cargo test --workspace` run). A process that must persist (the daemon) refuses to run in such a build (card #487).
pub const IN_MEMORY_STORE: bool = cfg!(feature = "test-support");

pub mod accounts;
pub mod turn_wait;
pub mod uploads;
pub mod actor;
pub mod agent_event;
pub mod attribution;
pub mod bot_reply;
pub mod chat_ask;
pub mod bots;
pub mod participants;
pub mod board;
pub mod cargo_shim;
pub mod central;
pub mod checkpoint;
pub mod check_watches;
pub mod checks;
pub mod changes;
pub mod client_board;
mod code_at;
pub mod code_map;
pub mod saved_views;
mod client_design;
pub mod client_panels;
pub mod client_settings;
mod client_plugins;
mod client_plugin_admin;
pub mod client_group;
pub mod client_talk;
pub mod client_write;
pub mod connect;
pub mod contract;
pub mod deliver;
pub mod design_link;
pub mod diary;
pub mod edit;
pub mod files;
pub mod github;
pub mod github_sync;
pub mod host;
pub mod headless_write;
pub mod helper;
pub mod comment;
pub mod member;
pub mod review;
pub mod hub;
pub mod hub_chat;
pub mod hub_serve;
pub mod inherited_env;
pub mod iostats;
pub mod jobserver;
pub mod keep_awake;
pub mod lifecycle;
pub mod limits;
pub mod local;
pub mod mcp;
pub mod mcp_board;
pub mod mcp_rules;
pub mod mcp_serve;
pub mod snapshot_ui;
pub mod memory;
pub mod migrate;
pub mod moving;
pub use moe_core::moe_cards;
pub mod orchestra;
pub mod ownership;
pub mod pending;
pub mod perm;
mod plan;
pub mod push_url;
pub mod queue;
pub mod relay;
pub mod read;
pub mod platform;
pub mod project_files;
pub mod projects;
pub mod plugin_glue;
pub mod resources;
pub mod retry;
pub mod search;
pub mod retry_host;
pub mod send;
pub mod kept;
pub mod session;
pub mod sleep_host;
pub mod starter;
pub mod sessions;
pub mod settings;
pub mod store;
pub mod task_queue;
pub mod terminals;
pub mod turn;
pub mod watchers;
pub mod remote_view;
mod repository;
pub mod rule_files;
pub mod run_task;
pub mod script_only;
pub mod token_store;
pub mod ws_client;
pub mod work;
pub mod write;
