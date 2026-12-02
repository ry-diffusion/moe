use std::path::PathBuf;
use std::process::{Command, Stdio};

/// `kill -0` sends nothing: it only reports whether the process exists.
pub fn pid_alive(pid: u32) -> bool {
    Command::new("kill").args(["-0", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// macOS: `open -g -j -a FigCraft` starts it in the background and hidden (no focus, no window
/// shown). False when FigCraft isn't installed or the platform has no launcher.
pub fn launch(args: &[String]) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    let home = dirs::home_dir().unwrap_or_default();
    let installed = [PathBuf::from("/Applications/FigCraft.app"), home.join("Applications/FigCraft.app")].iter().any(|p| p.is_dir());
    installed && Command::new("open").args(["-g", "-j", "-a", "FigCraft", "--args"]).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}
