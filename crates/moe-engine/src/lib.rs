//! Moe's side of the browser engine (ADR 0194). The engine is a program of its own (`engine/`) on CEF: here is how it is
//! downloaded and put together, started and spoken with. Nothing here links CEF.

pub mod install;
pub mod person;
pub mod playwright;
pub mod wire;

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod host;
