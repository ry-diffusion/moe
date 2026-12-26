//! The new interface in a browser, for a phone or another computer (ADR 0185). It is `moe-rune` as it is on the computer; only the socket and the
//! page around it are of here. What is not of a browser (the protocol, byte by byte) is in [`link`], and is tested without one.

pub mod link;
#[cfg(target_family = "wasm")]
mod page;
#[cfg(target_family = "wasm")]
mod socket;
