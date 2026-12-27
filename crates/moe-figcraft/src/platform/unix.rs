use std::process::{Command, Stdio};

/// `kill -0` sends nothing: it only reports whether the process exists.
pub fn pid_alive(pid: u32) -> bool {
    Command::new("kill").args(["-0", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}
