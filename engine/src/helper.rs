//! The program of the engine's helper processes: renderer, GPU and the rest.
#![allow(unsafe_code)]

use cef::{App, args::Args};

// `mac.rs` names both; a helper uses neither.
#[cfg(target_os = "macos")]
#[allow(dead_code)]
mod clipboard;
#[cfg_attr(target_os = "macos", path = "mac.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[allow(dead_code)]
mod platform;
#[cfg(target_os = "macos")]
#[allow(dead_code)]
mod ring;

fn main() {
    let args = Args::new();
    let Some(loaded) = platform::load_helper(&args) else {
        std::process::exit(1);
    };
    let code = cef::execute_process(
        Some(args.as_main_args()),
        None::<&mut App>,
        std::ptr::null_mut(),
    );
    drop(loaded);
    std::process::exit(code);
}
