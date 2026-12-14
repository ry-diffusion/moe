//! macOS: `lsof`, asked about the given processes only.

use super::{Listener, parse_lsof};

pub fn listeners(pids: &[u32]) -> Vec<Listener> {
    let list = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let out = std::process::Command::new("lsof")
        .args([
            "-nP",
            "-a",
            "-p",
            &list,
            "-iTCP",
            "-sTCP:LISTEN",
            "-F",
            "pn",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    match out {
        // lsof exits 1 when it finds nothing, with an empty output: that parses to nothing.
        Ok(o) => parse_lsof(&String::from_utf8_lossy(&o.stdout)),
        Err(e) => {
            tracing::warn!("lsof did not run, so no port is offered: {e}");
            Vec::new()
        }
    }
}
