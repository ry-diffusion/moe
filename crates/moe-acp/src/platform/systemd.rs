//! The pure decisions of the Linux holder arm (ADR 0049 section 6, card #490): which strategy starts a holder, and the exact
//! `systemd-run` argument list. No process is spawned here, so these run (and are tested) on any unix host; only `linux.rs` acts on them.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::Path;

/// How a holder is started on Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolderStrategy {
    /// A transient `systemd-run --user` service: its own cgroup, survives the daemon's restart, cleaned up by systemd.
    SystemdRun,
    /// A new session (`setsid`): detached from Moe's terminal and process group; init adopts it if Moe dies.
    Setsid,
}

/// A user systemd is usable only when its manager answers (`user_manager`) and `systemd-run` is installed.
pub fn choose_strategy(user_manager: bool, systemd_run_present: bool) -> HolderStrategy {
    if user_manager && systemd_run_present { HolderStrategy::SystemdRun } else { HolderStrategy::Setsid }
}

/// The transient unit of a holder: `moe-hold-<key>.service`, the key reduced to characters a unit name allows.
pub fn unit_name(key: &str) -> String {
    let key: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' }).collect();
    format!("moe-hold-{key}.service")
}

/// The `--key` value of a `hold --key <k>` command line.
pub fn key_of<'a>(args: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    args.into_iter().skip_while(|a| *a != "--key").nth(1)
}

/// `systemd-run` arguments (after the program name). Environment goes by *name* only (`--setenv=NAME` takes the value from systemd-run's own
/// environment), so profile tokens never show in `ps` or in `systemctl show`. No `--collect`: a failed holder stays visible with its exit code
/// until `reset-failed`; a clean exit is unloaded by systemd on its own.
pub fn run_args(unit: &str, program: &str, args: &[String], env_names: &[String], cwd: Option<&Path>, log: &Path) -> Vec<String> {
    let mut v = vec![
        "--user".to_string(),
        "--quiet".into(),
        format!("--unit={unit}"),
        "--description=Moe agent holder".into(),
        "--property=Restart=no".into(),
        "--property=KillMode=process".into(),
        format!("--property=StandardOutput=append:{}", log.display()),
        format!("--property=StandardError=append:{}", log.display()),
    ];
    if let Some(dir) = cwd {
        v.push(format!("--working-directory={}", dir.display()));
    }
    v.extend(env_names.iter().map(|n| format!("--setenv={n}")));
    v.push("--".into());
    v.push(program.into());
    v.extend(args.iter().cloned());
    v
}

/// What `systemctl --user show -p ActiveState,MainPID,ExecMainCode,ExecMainStatus,LoadState <unit>` says.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct UnitState {
    pub load_state: String,
    pub active_state: String,
    pub main_pid: u32,
    /// systemd's `ExecMainCode`: 1 exited, 2 killed, 3 dumped.
    pub exec_code: u32,
    pub exec_status: i32,
}

pub fn parse_show(out: &str) -> UnitState {
    let mut s = UnitState::default();
    for line in out.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k {
            "LoadState" => s.load_state = v.into(),
            "ActiveState" => s.active_state = v.into(),
            "MainPID" => s.main_pid = v.parse().unwrap_or(0),
            "ExecMainCode" => s.exec_code = v.parse().unwrap_or(0),
            "ExecMainStatus" => s.exec_status = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    s
}

/// `None` while the holder runs; otherwise its wait status in the raw `waitpid` encoding (code << 8, or the signal number). A unit systemd has
/// already unloaded (`not-found`) finished cleanly: failed ones are kept (no `--collect`).
pub fn raw_exit_status(s: &UnitState) -> Option<i32> {
    match s.active_state.as_str() {
        "active" | "activating" | "reloading" | "deactivating" => None,
        _ if s.load_state == "not-found" => Some(0),
        _ => Some(match s.exec_code {
            2 | 3 => s.exec_status & 0x7f,
            _ => (s.exec_status & 0xff) << 8,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systemd_only_when_the_user_manager_answers_and_systemd_run_exists() {
        assert_eq!(choose_strategy(true, true), HolderStrategy::SystemdRun);
        assert_eq!(choose_strategy(true, false), HolderStrategy::Setsid);
        assert_eq!(choose_strategy(false, true), HolderStrategy::Setsid);
        assert_eq!(choose_strategy(false, false), HolderStrategy::Setsid);
    }

    #[test]
    fn unit_names_keep_only_safe_characters() {
        assert_eq!(unit_name("s-12_ab"), "moe-hold-s-12_ab.service");
        assert_eq!(unit_name("a/b c.d"), "moe-hold-a_b_c_d.service");
    }

    #[test]
    fn key_is_the_value_after_dash_dash_key() {
        assert_eq!(key_of(["hold", "--key", "k1", "--x"]), Some("k1"));
        assert_eq!(key_of(["hold"]), None);
    }

    #[test]
    fn run_args_exact_and_secrets_by_name_only() {
        let a = run_args("moe-hold-k.service", "/bin/moe", &["hold".into(), "--key".into(), "k".into()], &["PATH".into(), "TOKEN".into()], Some(Path::new("/w")), Path::new("/l/k.log"));
        assert_eq!(
            a,
            [
                "--user",
                "--quiet",
                "--unit=moe-hold-k.service",
                "--description=Moe agent holder",
                "--property=Restart=no",
                "--property=KillMode=process",
                "--property=StandardOutput=append:/l/k.log",
                "--property=StandardError=append:/l/k.log",
                "--working-directory=/w",
                "--setenv=PATH",
                "--setenv=TOKEN",
                "--",
                "/bin/moe",
                "hold",
                "--key",
                "k"
            ]
        );
        assert!(a.iter().all(|x| !x.contains("secret-value")));
    }

    #[test]
    fn show_output_maps_to_running_or_a_wait_status() {
        let run = parse_show("LoadState=loaded\nActiveState=active\nMainPID=42\nExecMainCode=0\nExecMainStatus=0\n");
        assert_eq!((run.main_pid, raw_exit_status(&run)), (42, None));
        let failed = parse_show("LoadState=loaded\nActiveState=failed\nMainPID=0\nExecMainCode=1\nExecMainStatus=3\n");
        assert_eq!(raw_exit_status(&failed), Some(3 << 8));
        let killed = parse_show("LoadState=loaded\nActiveState=failed\nExecMainCode=2\nExecMainStatus=9\n");
        assert_eq!(raw_exit_status(&killed), Some(9));
        let gone = parse_show("LoadState=not-found\nActiveState=inactive\n");
        assert_eq!(raw_exit_status(&gone), Some(0));
    }
}
