use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn pid_alive(pid: u32) -> bool {
    let out = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"]).creation_flags(CREATE_NO_WINDOW).output();
    out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
}

/// Starts the installed exe minimised (`start /min`). False when it isn't installed.
pub fn launch(args: &[String]) -> bool {
    let local = dirs::data_local_dir().unwrap_or_default();
    let Some(exe) = [local.join("Programs").join("FigCraft").join("figcraft.exe"), local.join("FigCraft").join("figcraft.exe")].into_iter().find(|p| p.is_file()) else { return false };
    Command::new("cmd").args(["/C", "start", "", "/min"]).arg(exe).args(args).creation_flags(CREATE_NO_WINDOW).status().is_ok_and(|s| s.success())
}
