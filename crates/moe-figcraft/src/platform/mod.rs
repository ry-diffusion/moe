//! OS-specific: is a process alive (ADR 0021: platform code lives here).

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::pid_alive;
#[cfg(windows)]
pub use windows::pid_alive;
