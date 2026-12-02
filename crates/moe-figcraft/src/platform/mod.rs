//! OS-specific: is a process alive, and starting FigCraft hidden (ADR 0021: platform code
//! lives here; platforms with no launcher skip it).

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::{launch, pid_alive};
#[cfg(windows)]
pub use windows::{launch, pid_alive};
