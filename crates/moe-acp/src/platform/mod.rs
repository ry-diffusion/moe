//! Platform-specific IPC, process group, path, and filesystem helpers.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

pub use moe_db::home_dir;
