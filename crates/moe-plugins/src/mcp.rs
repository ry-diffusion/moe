//! One-shot stdio MCP client for `moe.mcp_call`: initialize, call one tool, exit.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::platform::{ProcessGroup, configure_command};

const TIMEOUT: Duration = Duration::from_secs(30);

/// The server child: killed (whole tree) and reaped on every path out of a call, including an early `?`.
struct Server {
    child: Child,
    group: ProcessGroup,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.group.kill_tree(&mut self.child);
        let _ = self.child.wait();
    }
}

pub fn call(command: &str, args: &[String], tool: &str, arguments: &Value) -> Result<String, String> {
    call_within(command, args, tool, arguments, TIMEOUT)
}

fn call_within(command: &str, args: &[String], tool: &str, arguments: &Value, timeout: Duration) -> Result<String, String> {
    let mut cmd = Command::new(command);
    cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    configure_command(&mut cmd);
    let child = cmd.spawn().map_err(|e| format!("{command}: {e}"))?;
    let group = ProcessGroup::attach(&child);
    let mut server = Server { child, group };
    let mut stdin = server.child.stdin.take().ok_or("no stdin")?;
    let msgs = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "moe", "version": env!("CARGO_PKG_VERSION")}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": arguments}}),
    ];
    for m in msgs {
        writeln!(stdin, "{m}").map_err(|e| e.to_string())?;
    }
    drop(stdin);
    let out = server.child.stdout.take().ok_or("no stdout")?;
    // Read in a thread: a hung server must not block the plugin thread forever.
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name("moe-plugin-mcp-read".into()).spawn(move || {
        for line in BufReader::new(out).lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str::<Value>(&line)
                && v["id"] == 2
            {
                let _ = tx.send(v);
                break;
            }
        }
    }).expect("thread spawn");
    let reply = rx.recv_timeout(timeout);
    drop(server);
    if matches!(reply, Err(mpsc::RecvTimeoutError::Timeout)) {
        tracing::warn!(%command, tool, "MCP server timed out; killed");
        return Err(format!("MCP server timed out after {} s", timeout.as_secs()));
    }
    let v = reply.map_err(|_| "MCP server closed before answering")?;
    if let Some(e) = v.get("error") {
        return Err(e["message"].as_str().unwrap_or("error").to_string());
    }
    let text = v["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string();
    if v["result"]["isError"] == true {
        tracing::warn!(%command, tool, %text, "MCP tool failed");
        return Err(text);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn listed(pid: &str) -> bool {
        Command::new("ps").args(["-o", "stat=", "-p", pid.trim()]).output().is_ok_and(|o| !o.stdout.is_empty())
    }

    /// A server that exits at once makes the first write fail (EPIPE) or the read end early; either way
    /// the child must be reaped, not left a zombie.
    #[cfg(unix)]
    #[test]
    fn a_server_that_exits_at_once_is_reaped() {
        let file = std::env::temp_dir().join(format!("moe-mcp-zombie-{}", std::process::id()));
        let script = format!("echo $$ > {}; exec 0<&-; exit 0", file.display());
        let e = call_within("/bin/sh", &["-c".into(), script], "t", &json!({"big": "x".repeat(200_000)}), Duration::from_secs(5)).unwrap_err();
        assert!(!e.contains("timed out"), "{e}");
        let pid = std::fs::read_to_string(&file).unwrap();
        let _ = std::fs::remove_file(&file);
        assert!(!listed(&pid), "server {pid} left as a zombie");
    }

    #[cfg(unix)]
    #[test]
    fn a_timeout_kills_the_servers_children() {
        let file = std::env::temp_dir().join(format!("moe-mcp-gc-{}", std::process::id()));
        let script = format!("sleep 300 & echo $! > {}; wait", file.display());
        let e = call_within("/bin/sh", &["-c".into(), script], "t", &json!({}), Duration::from_secs(1)).unwrap_err();
        assert!(e.contains("timed out"), "{e}");
        let pid = std::fs::read_to_string(&file).unwrap();
        let _ = std::fs::remove_file(&file);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while listed(&pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!listed(&pid), "grandchild {pid} survived the timeout kill");
    }

    #[test]
    fn a_hung_server_times_out() {
        let start = std::time::Instant::now();
        #[cfg(unix)]
        let e = call_within("/bin/sh", &["-c".into(), "exec sleep 30".into()], "t", &json!({}), Duration::from_secs(1)).unwrap_err();
        #[cfg(windows)]
        let e = call_within("powershell.exe", &["-NoProfile".into(), "-Command".into(), "Start-Sleep -Seconds 30".into()], "t", &json!({}), Duration::from_secs(1)).unwrap_err();
        assert!(e.contains("timed out"), "{e}");
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
