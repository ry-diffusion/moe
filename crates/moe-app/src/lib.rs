#![cfg_attr(test, allow(clippy::disallowed_methods))] // tests may spawn unnamed threads
//! What a Moe program for a person needs besides its interface (ADR 0177). The current app and the new one are both made of this, so what
//! Moe runs itself with (`hold`, `acp`, `mcp`, the shims) and who may own the store are the same whichever of them is open.

pub mod cli;
mod design;
pub mod desk;
#[cfg(target_os = "macos")]
pub mod fall;
pub mod launch;
#[cfg(target_os = "macos")]
pub mod lights;
pub mod local_auth;
pub mod notices;
pub mod notify;
#[cfg(target_os = "macos")]
pub mod picker;
pub mod push;
pub mod toast_wit;
pub mod tray;

/// The git commit this was built from.
pub const COMMIT: &str = env!("MOE_GIT");
