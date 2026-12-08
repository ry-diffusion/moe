use std::ffi::OsStr;
use std::io::{self, Read};
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

pub fn configure_background_command(_cmd: &mut Command) {}

pub fn open_path(target: &OsStr) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    let bin = "open";
    #[cfg(not(target_os = "macos"))]
    let bin = "xdg-open";
    Command::new(bin).arg(target).spawn().map(|_| ())
}

pub fn open_in_app(dir: &Path, app: Option<&str>) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let mut c = Command::new("open");
        if let Some(a) = app {
            c.args(["-a", a]);
        }
        c.arg(dir).spawn().map(|_| ())
    }
    #[cfg(not(target_os = "macos"))]
    {
        match app {
            None => open_path(dir.as_os_str()),
            Some("Terminal") => {
                let term = std::env::var("TERMINAL").unwrap_or_else(|_| "x-terminal-emulator".into());
                Command::new(term).current_dir(dir).spawn().map(|_| ())
            }
            Some(name) => {
                let bin = match name {
                    "Visual Studio Code" => "code",
                    "Cursor" => "cursor",
                    "Zed" => "zed",
                    other => other,
                };
                Command::new(bin).arg(dir).spawn().map(|_| ())
            }
        }
    }
}

pub fn installed_editors() -> Vec<&'static str> {
    #[cfg(target_os = "macos")]
    {
        ["Zed", "Visual Studio Code", "Cursor", "Xcode"]
            .into_iter()
            .filter(|a| Path::new(&format!("/Applications/{a}.app")).exists())
            .collect()
    }
    #[cfg(not(target_os = "macos"))]
    {
        [("Zed", "zed"), ("Visual Studio Code", "code"), ("Cursor", "cursor")]
            .into_iter()
            .filter(|(_, bin)| moe_acp::which(bin).is_some())
            .map(|(label, _)| label)
            .collect()
    }
}

pub fn relaunch(exe: &Path) -> io::Result<()> {
    // …/Moe.app/Contents/MacOS/moe → …/Moe.app; outside a bundle, run the binary again.
    let bundle = exe.ancestors().nth(3).filter(|b| b.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf);
    let cmd = match &bundle {
        Some(b) => format!("sleep 1; /usr/bin/open -n {}", shell_quote(&b.display().to_string())),
        None => format!("sleep 1; {} >/dev/null 2>&1 &", shell_quote(&exe.display().to_string())),
    };
    tracing::info!(%cmd, "restarting Moe");
    // In a bundle on macOS the relauncher is a launchd job, so the new Moe is not in the old app's
    // coalition (a child of the old Moe keeps its Dock icon alive as a ghost; ADR 0038).
    #[cfg(target_os = "macos")]
    if bundle.is_some() {
        let mut job = Command::new("/bin/sh");
        job.arg("-c").arg(&cmd);
        let log = moe_acp::logs_dir().join("relaunch.log");
        let _ = std::fs::create_dir_all(moe_acp::logs_dir());
        let spec = moe_acp::launchd::Spec { label: moe_acp::launchd::RELAUNCH_LABEL.into(), inherit_env: false, wait_pid: false };
        match moe_acp::launchd::submit_as(&spec, &job, &log) {
            Ok(_) => return Ok(()),
            Err(e) => tracing::warn!(error = %e, "launchd relaunch failed; falling back to a plain spawn (the Dock may keep a ghost icon)"),
        }
    }
    Command::new("/bin/sh")
        .arg("-c")
        .arg(&cmd)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

pub fn shutdown_tray() {}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub struct KeepAwake(#[allow(dead_code)] Option<Child>);

impl KeepAwake {
    pub fn start() -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            Command::new("caffeinate")
                .args(["-i", "-s", "-w", &std::process::id().to_string()])
                .spawn()
                .map(|c| Self(Some(c)))
                .map_err(|e| format!("caffeinate failed: {e}"))
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(Self(None))
        }
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
        }
    }
}

pub fn link_dir(src: &Path, dst: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(src, dst)
}

pub fn shell_command(script: &str, login: bool) -> Command {
    if login {
        let mut c = Command::new("/bin/zsh");
        c.args(["-lc", script]);
        c
    } else {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", script]);
        c
    }
}

pub fn run_in_process_group(command: Command, label: &str, timeout: Duration) -> Result<(ExitStatus, String, String), String> {
    run_in_process_group_with_input(command, label, timeout, None)
}

pub fn run_in_process_group_with_input(mut command: Command, label: &str, timeout: Duration, input: Option<String>) -> Result<(ExitStatus, String, String), String> {
    let mut child = command
        .process_group(0)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{label} did not start: {e}"))?;
    super::feed_stdin(child.stdin.take(), input);
    let (out, err) = (Drain::start(child.stdout.take().map(|r| Box::new(r) as _)), Drain::start(child.stderr.take().map(|r| Box::new(r) as _)));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) if Instant::now() >= deadline => {
                let _ = Command::new("/bin/kill").args(["-KILL", "--", &format!("-{}", child.id())]).status();
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("{label} timed out after {}s", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => break Err(format!("{label}: {e}")),
        }
    };
    // A grandchild that left the process group (e.g. an MCP server the CLI started) can keep the
    // pipes open forever; after a timeout, take what was read so far instead of waiting for EOF.
    let grace = if status.is_err() { Duration::from_secs(2) } else { Duration::from_secs(30) };
    let (out, err) = (out.finish(grace, label), err.finish(grace, label));
    status.map(|s| (s, out, err))
}

/// A pipe-draining thread that keeps what it has read in a shared buffer, so a pipe that never closes
/// (a grandchild holding it) costs only the wait, not the output already read.
struct Drain {
    buf: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    handle: std::thread::JoinHandle<()>,
}

impl Drain {
    fn start(r: Option<Box<dyn Read + Send>>) -> Self {
        let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let shared = buf.clone();
        let handle = std::thread::Builder::new().name("moe-drain".into()).spawn(move || {
            let Some(mut r) = r else { return };
            let mut chunk = [0u8; 8192];
            loop {
                match r.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).extend_from_slice(&chunk[..n]),
                }
            }
        }).expect("thread spawn");
        Self { buf, handle }
    }

    /// Waits up to `grace` for EOF, then returns whatever was read (the thread is leaked when the pipe is still open).
    fn finish(self, grace: Duration, label: &str) -> String {
        let deadline = Instant::now() + grace;
        while !self.handle.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        if !self.handle.is_finished() {
            tracing::warn!(label, "pipe still open after exit; output may be cut");
        }
        let bytes = self.buf.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_single_quote() {
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn round_trips_through_sh() {
        for s in ["/Applications/My App/Moe.app", "it's a \"path\" $HOME `x` \\ ok", "''"] {
            let out = std::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(format!("printf %s {}", shell_quote(s)))
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout), s);
        }
    }

    #[test]
    fn output_read_before_the_grace_ends_is_kept_when_a_grandchild_holds_the_pipe() {
        let command = super::shell_command("echo hi; (sleep 30 >&1 &); exit 3", false);
        let started = Instant::now();
        let (status, out, _) = run_in_process_group(command, "leaky", Duration::from_secs(60)).unwrap();
        assert_eq!(status.code(), Some(3));
        assert_eq!(out, "hi\n");
        assert!(started.elapsed() < Duration::from_secs(45), "must return after the grace, not wait for the grandchild");
    }
}
