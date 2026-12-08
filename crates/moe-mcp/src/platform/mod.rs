#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

use std::path::PathBuf;

/// Moe's control socket, inside the app data dir (the same `moe_db::data_dir()` the app uses).
pub fn default_socket_path() -> PathBuf {
    moe_db::data_dir().join("moe.sock")
}
