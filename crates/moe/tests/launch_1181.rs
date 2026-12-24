//! Card MOE-1181, ADR 0152: the real binary, always on a temporary home. The store is held here by the test, so no run opens a window.
#![cfg(unix)]

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use moe_host::ownership::{Owner, Ownership, acquire};

struct Home {
    dir: moe_tmp::TempPath,
    _owner: Ownership,
}

impl Home {
    /// A home whose data directory another desktop (this test) already has open.
    fn taken() -> Self {
        let dir = moe_tmp::TempPath::dir("launch-1181");
        let data = data_dir(&dir);
        let owner = acquire(&data, Owner::Desktop).unwrap();
        std::fs::write(data.join("moe.db"), "the first Moe's database").unwrap();
        std::fs::write(data.join("moe.sock"), "the first Moe's socket").unwrap();
        Self { dir, _owner: owner }
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_logging(args, "info")
    }

    fn run_logging(&self, args: &[&str], log: &str) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_moe"));
        c.args(args).env("HOME", &*self.dir).env("SHELL", "/bin/sh").env("MOE_LOG", log).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME"] {
            c.env_remove(var);
        }
        let mut child = c.spawn().unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(60) {
                child.kill().unwrap();
                panic!("moe {args:?} did not exit: {:?}", child.wait_with_output());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        child.wait_with_output().unwrap()
    }

    /// Every file of the data directory with its content.
    fn data(&self) -> Vec<(PathBuf, String)> {
        let mut files: Vec<_> = std::fs::read_dir(data_dir(&self.dir)).unwrap().map(|e| e.unwrap().path()).map(|p| (p.clone(), std::fs::read_to_string(&p).unwrap())).collect();
        files.sort();
        files
    }
}

fn data_dir(home: &std::path::Path) -> PathBuf {
    home.join(if cfg!(target_os = "macos") { "Library/Application Support/Moe" } else { ".local/share/moe" })
}

#[test]
fn a_second_moe_waits_then_exits_without_touching_the_database_or_the_socket() {
    let home = Home::taken();
    let before = home.data();
    let start = Instant::now();
    let out = home.run(&[]);
    let log = String::from_utf8_lossy(&out.stderr).into_owned() + &String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{log}");
    assert!(start.elapsed() >= Duration::from_secs(10), "a restart needs the wait");
    assert!(log.contains("another Moe is open on this data directory"), "{log}");
    // The holder is this test, which is not Moe.
    assert!(log.contains("nothing brought to the front"), "{log}");
    assert_eq!(home.data(), before, "no file changed and none appeared");
}

#[test]
fn a_second_moe_says_why_on_stderr_even_with_the_log_off() {
    let out = Home::taken().run_logging(&[], "off");
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("Moe is already open on"), "{out:?}");
}

#[test]
fn help_and_version_answer_on_the_terminal() {
    let home = Home::taken();
    let before = home.data();
    for (flags, expected) in [(["--help", "-h"], "Usage: moe"), (["--version", "-V"], moe_core::version::full())] {
        for flag in flags {
            let start = Instant::now();
            let out = home.run(&[flag]);
            assert!(out.status.success(), "{flag}: {out:?}");
            assert!(String::from_utf8_lossy(&out.stdout).contains(expected), "{flag}: {out:?}");
            assert!(start.elapsed() < Duration::from_secs(10), "{flag} must not wait for the lock");
        }
    }
    assert_eq!(home.data(), before);
}

#[test]
fn an_unknown_argument_is_an_error_and_opens_nothing() {
    let home = Home::taken();
    let before = home.data();
    for arg in ["--bogus", "-x", "bogus"] {
        let out = home.run(&[arg]);
        assert!(!out.status.success(), "{arg}: {out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains(&format!("unknown argument {arg}")), "{arg}: {out:?}");
    }
    assert_eq!(home.data(), before);
}
