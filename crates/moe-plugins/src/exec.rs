//! `exec.run` for plugins: one program, argv list, no shell, with a timeout and capped output.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::bindings::moe::plugin::exec::Output;
use crate::platform::{ProcessGroup, configure_command};

const TIMEOUT: Duration = Duration::from_secs(120);
/// How long after the program exits we wait for its pipes to close.
const GRACE: Duration = Duration::from_secs(2);
/// Bytes kept per stream; the rest is read and dropped so the program never blocks on a full pipe.
const CAP: u64 = 1 << 20;

/// Programs plugins are running right now, `(pid, plugin name)`, for the Task Manager's labels.
static LIVE: Mutex<Vec<(u32, String)>> = Mutex::new(Vec::new());

pub fn live() -> Vec<(u32, String)> {
    LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// Lists the child while it runs and unlists it on every way out of `run`.
struct Listed(u32);

impl Listed {
    fn new(pid: u32, plugin: &str) -> Self {
        LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((pid, plugin.to_string()));
        Self(pid)
    }
}

impl Drop for Listed {
    fn drop(&mut self) {
        LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|(p, _)| *p != self.0);
    }
}

pub fn run(plugin: &str, command: &str, args: &[String], cwd: &Path) -> Result<Output, String> {
    run_within(plugin, command, args, cwd, TIMEOUT)
}

fn run_within(plugin: &str, command: &str, args: &[String], cwd: &Path, timeout: Duration) -> Result<Output, String> {
    let mut cmd = Command::new(command);
    cmd.args(args).current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    configure_command(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("{command}: {e}"))?;
    let _listed = Listed::new(child.id(), plugin);
    let group = ProcessGroup::attach(&child);
    let drain = |r: Option<Box<dyn Read + Send>>| {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let (done_tx, done) = mpsc::channel();
        let shared = buf.clone();
        std::thread::Builder::new().name("moe-plugin-drain".into()).spawn(move || {
            if let Some(mut r) = r {
                let mut chunk = [0u8; 8192];
                while let Ok(n) = r.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    let mut b = shared.lock().unwrap();
                    let room = usize::try_from(CAP).unwrap_or(usize::MAX).saturating_sub(b.len());
                    b.extend_from_slice(&chunk[..n.min(room)]);
                }
            }
            let _ = done_tx.send(());
        }).expect("thread spawn");
        (buf, done)
    };
    let (out, out_done) = drain(child.stdout.take().map(|r| Box::new(r) as _));
    let (err, err_done) = drain(child.stderr.take().map(|r| Box::new(r) as _));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break Some(s),
            None if Instant::now() >= deadline => {
                tracing::warn!(%command, "exec timed out after {} s; killing it", timeout.as_secs());
                group.kill_tree(&mut child);
                let _ = child.wait();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    // A grandchild that keeps a pipe open must not hold the plugin thread: after GRACE we keep what was read.
    let grace = Instant::now() + GRACE;
    let _ = out_done.recv_timeout(grace.saturating_duration_since(Instant::now()));
    let _ = err_done.recv_timeout(grace.saturating_duration_since(Instant::now()));
    let text = |b: &Mutex<Vec<u8>>| String::from_utf8_lossy(&b.lock().unwrap()).into_owned();
    let (stdout, mut stderr) = (text(&out), text(&err));
    if status.is_none() {
        stderr.push_str("\n(killed: timed out after 120 s)");
    }
    let code = status.and_then(|s| s.code()).unwrap_or(-1);
    Ok(Output { code, stdout, stderr })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// True while `pid` is alive or a zombie (still listed by ps).
    #[cfg(unix)]
    fn listed(pid: &str) -> bool {
        Command::new("ps").args(["-o", "stat=", "-p", pid.trim()]).output().is_ok_and(|o| !o.stdout.is_empty())
    }

    #[cfg(unix)]
    #[test]
    fn a_timeout_kills_the_grandchildren_too() {
        let file = std::env::temp_dir().join(format!("moe-exec-gc-{}", std::process::id()));
        let script = format!("sleep 300 & echo $! > {}; wait", file.display());
        let out = run_within("t", "/bin/sh", &["-c".into(), script], &std::env::temp_dir(), Duration::from_secs(1)).unwrap();
        assert_eq!(out.code, -1);
        let pid = std::fs::read_to_string(&file).unwrap();
        let _ = std::fs::remove_file(&file);
        let deadline = Instant::now() + Duration::from_secs(5);
        while listed(&pid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!listed(&pid), "grandchild {pid} survived the timeout kill");
    }

    #[test]
    fn a_grandchild_holding_the_pipes_does_not_hold_the_caller() {
        let start = Instant::now();
        #[cfg(unix)]
        let out = run("t", "/bin/sh", &["-c".into(), "sleep 6 & echo hi".into()], &std::env::temp_dir()).unwrap();
        #[cfg(windows)]
        let out = run(
            "t",
            "powershell.exe",
            &["-NoProfile".into(), "-Command".into(), "Start-Process -WindowStyle Hidden powershell.exe -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 6' | Out-Null; [Console]::Out.Write(\"hi`n\")".into()],
            &std::env::temp_dir(),
        )
        .unwrap();
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
        assert_eq!(out.stdout, "hi\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_running_program_is_listed_with_its_plugin_until_it_exits() {
        let t = std::thread::spawn(|| run("lister", "/bin/sh", &["-c".into(), "sleep 1".into()], &std::env::temp_dir()));
        let seen = (0..40).any(|_| {
            std::thread::sleep(Duration::from_millis(25));
            live().iter().any(|(_, p)| p == "lister")
        });
        t.join().unwrap().unwrap();
        assert!(seen);
        assert!(!live().iter().any(|(_, p)| p == "lister"));
    }
}
