//! The browser engine (ADR 0194): CEF off screen, sandbox on, no debugging port, everything in memory. Moe speaks over stdin and
//! stdout (`moe_engine::wire`); on a Mac frames leave as Mach ports.

#[cfg(target_os = "macos")]
mod clipboard;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod nav;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pages;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod person;
#[cfg_attr(target_os = "macos", path = "mac.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg(any(target_os = "macos", target_os = "linux"))]
// The helper's part is not used here.
#[allow(dead_code)]
mod platform;
#[cfg(target_os = "macos")]
mod ring;

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn main() {
    pages::run();
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn main() {
    eprintln!("there is no browser engine for this system yet");
    std::process::exit(1);
}
