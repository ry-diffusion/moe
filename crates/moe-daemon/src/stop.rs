//! How a stop request reaches the daemon (ADR 0021): Unix signals, Windows console control events. Everything else is portable.

#[cfg(unix)]
#[path = "stop_unix.rs"]
mod imp;
#[cfg(windows)]
#[path = "stop_windows.rs"]
mod imp;

pub use imp::StopSignals;
