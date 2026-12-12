//! Linux holders (ADR 0049 section 6, card #490): a transient `systemd-run --user` unit per holder when a user systemd answers, else a
//! `setsid` spawn. The decisions are pure and live in `systemd.rs`; this file only acts on them.

use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

use super::systemd::{self, HolderStrategy};

/// A holder running as a transient systemd user unit.
pub struct Unit {
    pub pid: u32,
    pub name: String,
}

fn systemctl(args: &[&str]) -> std::io::Result<String> {
    let out = Command::new("systemctl").arg("--user").args(args).stdin(Stdio::null()).output()?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether `systemctl --user` reaches a running manager (not merely installed: a container or a session with no user bus has none).
pub fn user_manager_answers() -> bool {
    Command::new("systemctl")
        .args(["--user", "is-system-running"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| matches!(String::from_utf8_lossy(&o.stdout).trim(), "running" | "degraded" | "starting"))
}

pub fn strategy() -> HolderStrategy {
    systemd::choose_strategy(user_manager_answers(), crate::which("systemd-run").is_some())
}

impl Unit {
    fn state(&self) -> Option<systemd::UnitState> {
        let out = systemctl(&["show", "-p", "LoadState,ActiveState,MainPID,ExecMainCode,ExecMainStatus", &self.name]).ok()?;
        Some(systemd::parse_show(&out))
    }

    /// `Some(status)` once the unit is no longer running; `None` while it runs or when systemd cannot be asked.
    pub fn exit_status(&self) -> Option<ExitStatus> {
        self.state().and_then(|s| systemd::raw_exit_status(&s)).map(ExitStatus::from_raw)
    }

    /// Drops a failed unit's entry (a clean exit was already unloaded by systemd).
    pub fn cleanup(&self) {
        let _ = systemctl(&["reset-failed", &self.name]);
    }
}

/// Starts `cmd` as a transient unit. Errors when `systemd-run` fails or the unit reports no pid.
pub fn submit(cmd: &Command, log: &Path) -> std::io::Result<Unit> {
    let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    let key = systemd::key_of(args.iter().map(String::as_str)).ok_or_else(|| std::io::Error::other("not a `hold --key` command"))?;
    let name = systemd::unit_name(key);
    // The unit starts from systemd's clean environment: carry Moe's own (the profile, PATH) by name, plus what the command sets.
    let mut env: std::collections::BTreeMap<std::ffi::OsString, Option<std::ffi::OsString>> = std::env::vars_os().map(|(k, v)| (k, Some(v))).collect();
    for (k, v) in cmd.get_envs() {
        env.insert(k.to_owned(), v.map(ToOwned::to_owned));
    }
    let names: Vec<String> = env.iter().filter(|(k, v)| v.is_some() && k.to_str().is_some_and(|k| !k.contains('=') && !k.is_empty())).map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    let run = systemd::run_args(&name, &cmd.get_program().to_string_lossy(), &args, &names, cmd.get_current_dir(), log);
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = systemctl(&["reset-failed", &name]); // a stale failed unit of the same key blocks the name
    let mut sr = Command::new("systemd-run");
    sr.args(&run).envs(env.iter().filter_map(|(k, v)| v.as_ref().map(|v| (k, v)))).stdin(Stdio::null());
    let out = sr.output()?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!("systemd-run failed: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    let unit = Unit { pid: 0, name };
    for _ in 0..50 {
        if let Some(s) = unit.state()
            && s.main_pid > 0
        {
            return Ok(Unit { pid: s.main_pid, ..unit });
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    unit.cleanup();
    let _ = systemctl(&["stop", &unit.name]);
    Err(std::io::Error::other("the holder's systemd unit did not report a pid"))
}

/// The `setsid` fallback: the child leads its own session, so a hangup of Moe's terminal never reaches it. Moe keeps the `Child` to reap it;
/// if Moe dies first, init adopts it. (A second fork would add nothing here and would lose the pid and the exit status Moe reads.)
#[allow(unsafe_code)]
pub fn spawn_setsid(cmd: &mut Command) -> std::io::Result<std::process::Child> {
    // SAFETY: `setsid` is async-signal-safe and touches no Rust state; it runs between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd.spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs only on Linux (devbox or CI). Needs a user systemd, so it skips loudly without one.
    #[test]
    fn a_holder_like_command_runs_as_a_transient_unit_and_reports_its_exit() {
        if strategy() != HolderStrategy::SystemdRun {
            eprintln!("SKIP: no user systemd manager in this environment");
            return;
        }
        let tmp = std::env::temp_dir().join(format!("moe-linux-holder-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let log = tmp.join("h.log");
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "echo $MOE_TEST_VAR; sleep 1; exit 3", "hold", "--key", &format!("t{}", std::process::id())]).env("MOE_TEST_VAR", "carried");
        let unit = submit(&cmd, &log).expect("systemd-run");
        assert!(unit.pid > 0);
        assert!(unit.exit_status().is_none(), "still running");
        let mut status = None;
        for _ in 0..60 {
            status = unit.exit_status();
            if status.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        unit.cleanup();
        assert_eq!(status.and_then(|s| s.code()), Some(3));
        assert!(std::fs::read_to_string(&log).unwrap().contains("carried"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn setsid_child_leads_its_own_session() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "echo $$ $(ps -o sid= -p $$)"]).stdout(Stdio::piped());
        let child = spawn_setsid(&mut cmd).unwrap();
        let out = child.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let mut it = text.split_whitespace();
        let (pid, sid) = (it.next().unwrap(), it.next().unwrap());
        assert_eq!(pid, sid, "the child must be its own session leader: {text}");
        assert_ne!(sid, std::process::id().to_string());
    }
}
