//! The one clock of moe-ui (card #685).
//!
//! `std::time::Instant::now` and `SystemTime::now` panic on `wasm32-unknown-unknown`. `web-time` is
//! a drop-in for both: `std::time` on native, `performance.now()` / `Date.now()` in the browser.
//! Every moe-ui file takes its `Instant` from here; clippy's `disallowed-methods` (clippy.toml)
//! rejects a new `std::time::Instant::now`.

pub use web_time::{Instant, SystemTime, UNIX_EPOCH};
