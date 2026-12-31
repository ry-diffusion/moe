#![cfg_attr(test, allow(clippy::disallowed_methods))] // tests may spawn unnamed threads
//! Moe, the program (ADR 0221): the window of `moe-ui` over the Host, what Moe runs itself with (`hold`, `acp`, `mcp`, the shims) and who may
//! own the store (ADR 0177).

pub mod cli;
mod design;
pub mod desk;
mod engine;
#[cfg(target_os = "macos")]
pub mod fall;
pub mod launch;
#[cfg(target_os = "macos")]
pub mod lights;
pub mod local_auth;
pub mod notices;
pub mod notify;
pub mod owner;
#[cfg(target_os = "macos")]
mod person;
#[cfg(target_os = "macos")]
pub mod picker;
pub mod push;
pub mod system;
pub mod toast_wit;
pub mod tray;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod web;
mod window;

pub(crate) use window::agent_pages;
pub use window::{connection, disk, open, pages, pair_to_read, this_computer};

/// The git commit this was built from.
pub const COMMIT: &str = env!("MOE_GIT");
