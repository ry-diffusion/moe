//! `moe-daemon install`: the `systemd --user` service of a Linux daemon (ADR 0049 section 6, card #490). Relaunch on Linux is systemd's
//! `Restart=on-failure`; Moe keeps no relauncher of its own there. The text and the linger advice are pure and tested anywhere; only
//! [`install`] touches the system, and only on Linux.

use std::path::Path;

pub const UNIT_NAME: &str = "moe-daemon.service";

/// A systemd `ExecStart` word: double-quoted, with `\`, `"`, `%` and `$` escaped the way systemd.service(5) reads them.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '%' => out.push_str("%%"),
            '$' => out.push_str("$$"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Port of `install --listen` when none is given: a service needs a stable one to tunnel to (the `run --listen` default is a random free port).
pub const DEFAULT_LISTEN_PORT: u16 = 47421;

/// The exact unit file. With `listen`, `ExecStart` is `run --listen <port>` (loopback only, ADR 0064; the listener itself still needs a paired device). `KillMode=process` keeps holders that fell back to `setsid` (in this unit's cgroup) alive across a restart, as ADR 0003
/// requires; holders started as transient units live in their own cgroups anyway. `SuccessExitStatus=143` counts a SIGTERM as a clean stop.
pub fn unit_text(exe: &Path, listen: Option<u16>) -> String {
    let (description, args) = match listen {
        None => ("Moe daemon (headless core, no network listener)".to_string(), "run".to_string()),
        Some(port) => (format!("Moe daemon (headless core, protocol listener on 127.0.0.1:{port})"), format!("run --listen {port}")),
    };
    format!(
        "[Unit]\n\
         Description={description}\n\
         Documentation=https://github.com/ry-diffusion/moe\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart={exe} {args}\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         KillMode=process\n\
         SuccessExitStatus=143\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        exe = quote(&exe.to_string_lossy())
    )
}

/// What to tell the user about `loginctl enable-linger`, from `loginctl show-user -p Linger`: `Some(true)` on, `Some(false)` off, `None` unknown.
/// Without linger a headless user's systemd (and so the daemon and every holder) stops at the last logout.
pub fn linger_warning(linger: Option<bool>, user: &str) -> Option<String> {
    match linger {
        Some(true) => None,
        Some(false) => Some(format!(
            "warning: linger is off for {user}: the daemon and its holders stop when the last session logs out. Run `loginctl enable-linger {user}` to keep them running on a headless machine."
        )),
        None => Some(format!("warning: could not read the linger setting; if this machine is headless, run `loginctl enable-linger {user}` so the daemon survives logout.")),
    }
}

/// Parses `loginctl show-user <u> -p Linger` (`Linger=yes`).
pub fn parse_linger(out: &str) -> Option<bool> {
    out.lines().find_map(|l| l.strip_prefix("Linger=")).and_then(|v| match v.trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    })
}

#[derive(Debug, Default)]
pub struct InstallOptions {
    /// Print the unit and the plan; write nothing, run nothing.
    pub dry_run: bool,
    /// Write and enable the unit but do not start it now.
    pub no_start: bool,
    /// Where unit files go; default `<XDG config>/systemd/user`.
    pub unit_dir: Option<std::path::PathBuf>,
    /// `--listen [<port>]`: the unit runs `run --listen <port>`. Off by default.
    pub listen: Option<u16>,
    /// How many devices are paired, when the caller checked (it does for `--listen` outside a dry run). `Some(0)` refuses the install: with no
    /// device `run --listen` opens nothing, and a daemon that never listens is not what was asked for. Pair first, then install.
    pub paired_devices: Option<usize>,
}

/// Why `install --listen` is refused, if it is.
pub fn listen_refusal(opts: &InstallOptions) -> Option<String> {
    match (opts.listen, opts.paired_devices) {
        (Some(0), _) => Some("--listen needs a port from 1 to 65535".into()),
        (Some(_), Some(0)) => Some("no device is paired, so the listener would stay closed: run `moe-daemon pair` first, then `moe-daemon install --listen`".into()),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
pub fn install(opts: &InstallOptions) -> Result<String, String> {
    use std::process::Command;

    if let Some(why) = listen_refusal(opts) {
        return Err(why);
    }
    let exe = std::env::current_exe().map_err(|e| format!("cannot find this binary: {e}"))?;
    let dir = opts.unit_dir.clone().or_else(|| dirs::config_dir().map(|d| d.join("systemd/user"))).ok_or("no config directory (is HOME set?)")?;
    let path = dir.join(UNIT_NAME);
    let text = unit_text(&exe, opts.listen);
    let user = std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_else(|_| "this user".into());
    let linger = Command::new("loginctl").args(["show-user", &user, "-p", "Linger"]).output().ok().filter(|o| o.status.success()).and_then(|o| parse_linger(&String::from_utf8_lossy(&o.stdout)));
    let mut report = format!("unit file: {}\n\n{text}\n", path.display());
    if opts.dry_run {
        report += "dry run: nothing written.\n";
    } else {
        std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        std::fs::write(&path, &text).map_err(|e| format!("write {}: {e}", path.display()))?;
        // A custom --unit-dir is for tests and previews: systemd is not told about it.
        if opts.unit_dir.is_none() {
            let sc = |args: &[&str]| -> Result<(), String> {
                let out = Command::new("systemctl").arg("--user").args(args).output().map_err(|e| format!("systemctl: {e}"))?;
                if out.status.success() { Ok(()) } else { Err(format!("systemctl --user {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim())) }
            };
            sc(&["daemon-reload"])?;
            sc(&if opts.no_start { vec!["enable", UNIT_NAME] } else { vec!["enable", "--now", UNIT_NAME] })?;
            report += if opts.no_start { "enabled; start it with `systemctl --user start moe-daemon`.\n" } else { "enabled and started.\n" };
        }
    }
    if let Some(w) = linger_warning(linger, &user) {
        report += &w;
        report.push('\n');
    }
    Ok(report)
}

#[derive(Debug, Default)]
pub struct UninstallOptions {
    /// Print the plan; remove nothing, run nothing.
    pub dry_run: bool,
    /// Where the unit file is; default `<XDG config>/systemd/user`. systemd is not told when this is given.
    pub unit_dir: Option<std::path::PathBuf>,
}

/// `moe-daemon uninstall`: the rollback of `install`. Stops and disables the unit, removes its file, reloads systemd. Holders keep running
/// (ADR 0003). Removing a unit that is not there is not an error.
#[cfg(target_os = "linux")]
pub fn uninstall(opts: &UninstallOptions) -> Result<String, String> {
    use std::process::Command;

    let dir = opts.unit_dir.clone().or_else(|| dirs::config_dir().map(|d| d.join("systemd/user"))).ok_or("no config directory (is HOME set?)")?;
    let path = dir.join(UNIT_NAME);
    let mut report = format!("unit file: {}\n", path.display());
    if opts.dry_run {
        report += &format!("dry run: would run `systemctl --user disable --now {UNIT_NAME}`, remove {} and reload systemd; nothing changed.\n", path.display());
        return Ok(report);
    }
    let real = opts.unit_dir.is_none();
    if real {
        // Best effort: a unit that was never enabled makes `disable` fail, and the file still has to go.
        match Command::new("systemctl").args(["--user", "disable", "--now", UNIT_NAME]).output() {
            Ok(o) if o.status.success() => report += "stopped and disabled.\n",
            Ok(o) => report += &format!("systemctl disable: {}\n", String::from_utf8_lossy(&o.stderr).trim()),
            Err(e) => report += &format!("systemctl: {e}\n"),
        }
    }
    match std::fs::remove_file(&path) {
        Ok(()) => report += "unit file removed.\n",
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => report += "no unit file to remove.\n",
        Err(e) => return Err(format!("remove {}: {e}", path.display())),
    }
    if real {
        let o = Command::new("systemctl").args(["--user", "daemon-reload"]).output().map_err(|e| format!("systemctl: {e}"))?;
        if !o.status.success() {
            return Err(format!("systemctl --user daemon-reload: {}", String::from_utf8_lossy(&o.stderr).trim()));
        }
    }
    Ok(report)
}

#[cfg(not(target_os = "linux"))]
pub fn uninstall(_opts: &UninstallOptions) -> Result<String, String> {
    Err("`uninstall` removes a systemd user service and only runs on Linux".into())
}

#[cfg(not(target_os = "linux"))]
pub fn install(_opts: &InstallOptions) -> Result<String, String> {
    Err("`install` writes a systemd user service and only runs on Linux (macOS keeps launchd, ADR 0038/0042)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_text_is_exact() {
        let t = unit_text(Path::new("/home/u/.local/bin/moe-daemon"), None);
        assert_eq!(
            t,
            "[Unit]\nDescription=Moe daemon (headless core, no network listener)\nDocumentation=https://github.com/ry-diffusion/moe\n\n[Service]\nType=simple\nExecStart=\"/home/u/.local/bin/moe-daemon\" run\nRestart=on-failure\nRestartSec=5\nKillMode=process\nSuccessExitStatus=143\n\n[Install]\nWantedBy=default.target\n"
        );
    }

    #[test]
    fn unit_text_with_listen_is_exact_and_escapes_the_path() {
        let t = unit_text(Path::new("/home/u/.local/bin/moe-daemon"), Some(47421));
        assert_eq!(
            t,
            "[Unit]\nDescription=Moe daemon (headless core, protocol listener on 127.0.0.1:47421)\nDocumentation=https://github.com/ry-diffusion/moe\n\n[Service]\nType=simple\nExecStart=\"/home/u/.local/bin/moe-daemon\" run --listen 47421\nRestart=on-failure\nRestartSec=5\nKillMode=process\nSuccessExitStatus=143\n\n[Install]\nWantedBy=default.target\n"
        );
        let t = unit_text(Path::new("/opt/my \"dir\"/50%/$x/moe-daemon"), Some(9));
        assert!(t.contains("ExecStart=\"/opt/my \\\"dir\\\"/50%%/$$x/moe-daemon\" run --listen 9\n"), "{t}");
    }

    #[test]
    fn listen_is_refused_without_a_device_or_with_port_zero() {
        let o = |listen, paired_devices| InstallOptions { listen, paired_devices, ..Default::default() };
        assert!(listen_refusal(&o(Some(1234), Some(0))).unwrap().contains("moe-daemon pair"));
        assert!(listen_refusal(&o(Some(0), Some(1))).unwrap().contains("port"));
        assert_eq!(listen_refusal(&o(Some(1234), Some(1))), None);
        assert_eq!(listen_refusal(&o(Some(1234), None)), None, "a dry run does not check");
        assert_eq!(listen_refusal(&o(None, Some(0))), None, "no listener, no need for a device");
    }

    #[test]
    fn exec_start_escapes_what_systemd_expands() {
        let t = unit_text(Path::new("/opt/my \"dir\"/50%/$x/moe-daemon"), None);
        assert!(t.contains("ExecStart=\"/opt/my \\\"dir\\\"/50%%/$$x/moe-daemon\" run\n"), "{t}");
    }

    #[test]
    fn linger_advice_by_state() {
        assert_eq!(linger_warning(Some(true), "u"), None);
        assert!(linger_warning(Some(false), "u").unwrap().contains("loginctl enable-linger u"));
        assert!(linger_warning(None, "u").unwrap().contains("could not read"));
        assert_eq!(parse_linger("Linger=yes\n"), Some(true));
        assert_eq!(parse_linger("Linger=no\n"), Some(false));
        assert_eq!(parse_linger("nonsense"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn install_listen_without_a_device_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("moe-install-nodev-{}", std::process::id()));
        let err = install(&InstallOptions { unit_dir: Some(dir.clone()), listen: Some(47421), paired_devices: Some(0), ..Default::default() }).unwrap_err();
        assert!(err.contains("moe-daemon pair"), "{err}");
        assert!(!dir.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn install_dry_run_with_listen_shows_the_unit() {
        let report = install(&InstallOptions { dry_run: true, listen: Some(47421), ..Default::default() }).unwrap();
        assert!(report.contains("run --listen 47421") && report.contains("dry run"), "{report}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn uninstall_removes_the_unit_from_a_temp_dir_and_dry_run_keeps_it() {
        let dir = std::env::temp_dir().join(format!("moe-uninstall-{}", std::process::id()));
        install(&InstallOptions { unit_dir: Some(dir.clone()), ..Default::default() }).unwrap();
        let dry = uninstall(&UninstallOptions { dry_run: true, unit_dir: Some(dir.clone()) }).unwrap();
        assert!(dry.contains("dry run") && dir.join(UNIT_NAME).exists());
        let done = uninstall(&UninstallOptions { unit_dir: Some(dir.clone()), ..Default::default() }).unwrap();
        assert!(done.contains("unit file removed") && !dir.join(UNIT_NAME).exists());
        let again = uninstall(&UninstallOptions { unit_dir: Some(dir.clone()), ..Default::default() }).unwrap();
        assert!(again.contains("no unit file"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Writes into a temporary directory only (no systemd call with `--unit-dir`); runs on Linux.
    #[cfg(target_os = "linux")]
    #[test]
    fn install_with_a_unit_dir_writes_the_unit_and_touches_nothing_else() {
        let dir = std::env::temp_dir().join(format!("moe-install-{}", std::process::id()));
        let report = install(&InstallOptions { unit_dir: Some(dir.clone()), ..Default::default() }).unwrap();
        let written = std::fs::read_to_string(dir.join(UNIT_NAME)).unwrap();
        assert!(written.contains("Restart=on-failure") && report.contains(&written));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
