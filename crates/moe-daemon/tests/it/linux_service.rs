//! Linux only (devbox or the Linux CI job; never run on macOS): the real `moe-daemon install` against a temporary HOME, with `--unit-dir` so
//! the user's systemd is never told about it. The pure text is tested in `service.rs`; this proves the binary wires it up.
#![cfg(target_os = "linux")]

use std::process::Command;

#[test]
fn install_dry_run_prints_the_unit_and_writes_nothing() {
    let home = std::env::temp_dir().join(format!("moe-daemon-linux-home-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_moe-daemon")).args(["install", "--dry-run"]).env("HOME", &home).env_remove("XDG_CONFIG_HOME").output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text} {}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains("Restart=on-failure") && text.contains("dry run: nothing written"), "{text}");
    assert!(!home.join(".config/systemd/user/moe-daemon.service").exists());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn install_into_a_unit_dir_writes_a_unit_systemd_accepts() {
    let home = std::env::temp_dir().join(format!("moe-daemon-linux-unit-{}", std::process::id()));
    let dir = home.join("units");
    let out = Command::new(env!("CARGO_BIN_EXE_moe-daemon")).args(["install", "--unit-dir"]).arg(&dir).env("HOME", &home).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let unit = dir.join("moe-daemon.service");
    assert!(unit.exists());
    if let Ok(v) = Command::new("systemd-analyze").args(["--user", "verify"]).arg(&unit).output() {
        let err = String::from_utf8_lossy(&v.stderr);
        // verify also complains that the ExecStart binary path is the test binary's: only syntax errors matter here.
        assert!(!err.contains("Unknown key") && !err.contains("Failed to parse"), "{err}");
    } else {
        eprintln!("SKIP systemd-analyze: not installed");
    }
    let _ = std::fs::remove_dir_all(&home);
}
