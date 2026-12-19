//! The OS helpers live in `moe-host` (no GPUI there); this is the shell's view of them plus the
//! Windows tray, which stays here because it is window-system glue.

pub mod glass_pref;
pub mod motion_pref;

#[cfg(windows)]
pub mod windows_tray;

/// Removes the tray icon at quit.
#[cfg(windows)]
pub fn shutdown_tray() {
    windows_tray::shutdown();
}

/// Removes the tray icon at quit (the Unix trays need no explicit cleanup).
#[cfg(unix)]
pub fn shutdown_tray() {}
