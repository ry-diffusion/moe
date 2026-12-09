//! Moe's views and view state (ADR 0049 section 2, amended by ADR 0050).
//!
//! Depends only on `gpui`, `moe-proto`, `moe-core` and `moe-i18n`: it must compile for
//! `wasm32-unknown-unknown`. Anything the browser cannot do goes through [`platform::Platform`].

pub mod platform;
