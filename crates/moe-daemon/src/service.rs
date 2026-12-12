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

/// The exact unit file. `KillMode=process` keeps holders that fell back to `setsid` (in this unit's cgroup) alive across a restart, as ADR 0003
/// requires; holders started as transient units live in their own cgroups anyway. `SuccessExitStatus=143` counts a SIGTERM as a clean stop.
pub fn unit_text(exe: &Path) -> String {
    format!(
        "[Unit]\n\
         Description=Moe daemon (headless core, no network listener)\n\
         Documentation=https://github.com/ry-diffusion/moe\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart={exe} run\n\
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
}

#[cfg(target_os = "linux")]
pub fn install(opts: &InstallOptions) -> Result<String, String> {
    use std::process::Command;

    let exe = std::env::current_exe().map_err(|e| format!("cannot find this binary: {e}"))?;
    let dir = opts.unit_dir.clone().or_else(|| dirs::config_dir().map(|d| d.join("systemd/user"))).ok_or("no config directory (is HOME set?)")?;
    let path = dir.join(UNIT_NAME);
    let text = unit_text(&exe);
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

#[cfg(not(target_os = "linux"))]
pub fn install(_opts: &InstallOptions) -> Result<String, String> {
    Err("`install` writes a systemd user service and only runs on Linux (macOS keeps launchd, ADR 0038/0042)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_text_is_exact() {
        let t = unit_text(Path::new("/home/u/.local/bin/moe-daemon"));
        assert_eq!(
            t,
            "[Unit]\nDescription=Moe daemon (headless core, no network listener)\nDocumentation=https://github.com/ry-diffusion/moe\n\n[Service]\nType=simple\nExecStart=\"/home/u/.local/bin/moe-daemon\" run\nRestart=on-failure\nRestartSec=5\nKillMode=process\nSuccessExitStatus=143\n\n[Install]\nWantedBy=default.target\n"
        );
    }

    #[test]
    fn exec_start_escapes_what_systemd_expands() {
        let t = unit_text(Path::new("/opt/my \"dir\"/50%/$x/moe-daemon"));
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
