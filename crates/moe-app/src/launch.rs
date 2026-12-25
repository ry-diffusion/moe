//! Whether this process may open the app (card MOE-1181, ADR 0152): one Moe per data directory, and no window for an argument Moe does not know.

use std::path::Path;
use std::time::{Duration, Instant};

use moe_host::ownership::{Owner, Ownership, OwnershipError, acquire};

/// How long a new Moe waits for the old one's lock: a restart opens the new one while the old one may still be saving (up to 5 s).
pub const HANDOVER: Duration = Duration::from_secs(10);

/// How much longer it waits for one that is no longer running but still holds the lock: macOS took 15 s to tear one down (MOE-1241).
const ENDING: Duration = Duration::from_secs(60);

const POLL: Duration = Duration::from_millis(100);

pub const HELP: &str = "\
Moe: a desktop for coding agents

Usage: moe [COMMAND]

With no command, opens the app. If Moe is already open on the same data directory, brings it to the front.

Commands:
  mcp                 the sessions MCP server, on stdio
  acp <claude|codex>  Moe's ACP adapter for that CLI, on stdio
  bench               benchmark of agent setups
  warm-plugins        compile the bundled plugins into the cache

Moe itself runs these: hold, cargo-shim, tool-shim, task-run, task-attach, task-guard

Options:
  -h, --help     print this help
  -V, --version  print the version";

/// Whether these arguments (after the program's name, subcommands already handled) open the app. macOS passes none, except the
/// `-psn_<high>_<low>` that older versions give an app opened from the Finder.
pub fn opens_app(first: Option<&str>) -> bool {
    first.is_none_or(|a| a.starts_with("-psn_"))
}

#[derive(Debug)]
pub enum Claim {
    /// Open the app. `None`: the lock itself failed (an I/O error), which must not keep the person out.
    Open(Option<Ownership>),
    /// Another Moe has this data directory. Open nothing.
    Leave,
}

/// Asks for the store of `dir` before anything there is opened. While another desktop holds it, waits up to `wait` (`ENDING` more if that one is only
/// ending), then hands the holder's pid to `front`. A daemon is an error at once (ADR 0062).
pub fn claim(dir: &Path, wait: Duration, front: impl FnOnce(u32)) -> Result<Claim, OwnershipError> {
    let start = Instant::now();
    loop {
        match acquire(dir, Owner::Desktop) {
            Ok(owner) => return Ok(Claim::Open(Some(owner))),
            Err(e) if e.held_by_daemon() => return Err(e),
            Err(OwnershipError::Held { .. }) if start.elapsed() < wait => std::thread::sleep(POLL),
            Err(OwnershipError::Held { pid: Some(pid), .. }) if start.elapsed() < wait + ENDING && exe_of(pid).is_none() => std::thread::sleep(POLL),
            Err(OwnershipError::Held { pid, .. }) => {
                tracing::warn!(?pid, dir = %dir.display(), "not starting: another Moe is open on this data directory");
                if let Some(pid) = pid {
                    front(pid);
                }
                return Ok(Claim::Leave);
            }
            Err(e) => {
                tracing::warn!(error = %e, "store ownership not taken; starting as before");
                return Ok(Claim::Open(None));
            }
        }
    }
}

/// Brings the Moe of `pid` to the front. Does nothing when the pid is gone or belongs to another program.
pub fn bring_forward(pid: u32) {
    if !exe_of(pid).is_some_and(|exe| is_moe(&exe)) {
        tracing::warn!(pid, "the store's owner on file is not a running Moe; nothing brought to the front");
        return;
    }
    activate(pid);
}

fn exe_of(pid: u32) -> Option<std::path::PathBuf> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let pid = Pid::from_u32(pid);
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), ProcessRefreshKind::new().with_exe(UpdateKind::Always));
    sys.process(pid)?.exe().map(Path::to_path_buf)
}

/// `Moe` in the bundle (and `Moe-classic` beside it, ADR 0177), `moe` or `moe-rune` (or their `.exe`) outside it.
fn is_moe(exe: &Path) -> bool {
    exe.file_stem().is_some_and(|n| ["moe", "moe-rune", "moe-classic"].iter().any(|moe| n.eq_ignore_ascii_case(moe)))
}

#[cfg(target_os = "macos")]
fn activate(pid: u32) {
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
    let app = libc::pid_t::try_from(pid).ok().and_then(NSRunningApplication::runningApplicationWithProcessIdentifier);
    let Some(app) = app else {
        tracing::warn!(pid, "macOS lists no app for the running Moe; nothing brought to the front");
        return;
    };
    app.unhide();
    let accepted = app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
    tracing::info!(pid, accepted, "asked macOS to bring the running Moe to the front");
}

#[cfg(not(target_os = "macos"))]
fn activate(pid: u32) {
    tracing::info!(pid, "Moe is already running; bringing it to the front is macOS only");
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn only_no_argument_or_the_finders_opens_the_app() {
        assert!(opens_app(None));
        assert!(opens_app(Some("-psn_0_12345")));
        for a in ["--help", "--bogus", "-x", "", "bogus", "psn_0_1"] {
            assert!(!opens_app(Some(a)), "{a}");
        }
    }

    #[test]
    fn the_same_directory_leaves_and_points_at_the_holder_while_another_opens() {
        let (a, b) = (moe_tmp::TempPath::dir("claim-a"), moe_tmp::TempPath::dir("claim-b"));
        let _first = acquire(&a, Owner::Desktop).unwrap();
        let mut asked = None;
        assert!(matches!(claim(&a, Duration::ZERO, |pid| asked = Some(pid)).unwrap(), Claim::Leave));
        // Windows cannot read a locked file, so the holder's pid is not known there.
        assert_eq!(asked, cfg!(unix).then(std::process::id));
        assert!(matches!(claim(&b, Duration::ZERO, |_| panic!("nobody has it")).unwrap(), Claim::Open(Some(_))));
    }

    #[test]
    fn a_restart_gets_the_lock_when_the_old_moe_ends() {
        let dir = moe_tmp::TempPath::dir("claim-restart");
        let old = acquire(&dir, Owner::Desktop).unwrap();
        let quit = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(old);
        });
        assert!(matches!(claim(&dir, LONG, |_| panic!("the old one ended")).unwrap(), Claim::Open(Some(_))));
        quit.join().unwrap();
    }

    // Unix: Windows cannot read the holder's pid.
    #[cfg(unix)]
    #[test]
    fn a_moe_that_is_only_ending_is_waited_for_past_the_limit() {
        let dir = moe_tmp::TempPath::dir("claim-ending");
        let old = acquire(&dir, Owner::Desktop).unwrap();
        let gone = u32::MAX - 1;
        let file = dir.join("moe.owner");
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.replace(&std::process::id().to_string(), &gone.to_string())).unwrap();
        let quit = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(old);
        });
        assert!(matches!(claim(&dir, Duration::ZERO, |_| panic!("the old one was ending")).unwrap(), Claim::Open(Some(_))));
        quit.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_daemon_is_refused_at_once() {
        let dir = moe_tmp::TempPath::dir("claim-daemon");
        let _daemon = acquire(&dir, Owner::Daemon).unwrap();
        assert!(claim(&dir, LONG, |_| panic!("not an app")).unwrap_err().held_by_daemon());
    }

    #[test]
    fn a_lock_that_fails_does_not_keep_the_person_out() {
        let dir = moe_tmp::TempPath::dir("claim-io");
        std::fs::create_dir(dir.join("moe.owner")).unwrap();
        assert!(matches!(claim(&dir, LONG, |_| panic!("nobody has it")).unwrap(), Claim::Open(None)));
    }

    /// The holder is a process of its own (this test, run again), killed with no chance to clean up.
    #[test]
    fn the_lock_goes_with_a_killed_process() {
        const DIR: &str = "MOE_TEST_CLAIM_DIR";
        if let Some(dir) = std::env::var_os(DIR) {
            let _held = acquire(Path::new(&dir), Owner::Desktop).unwrap();
            std::fs::write(Path::new(&dir).join("held"), "").unwrap();
            std::thread::sleep(Duration::from_mins(2));
            return;
        }
        let dir = moe_tmp::TempPath::dir("claim-kill");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "launch::tests::the_lock_goes_with_a_killed_process"])
            .env(DIR, &*dir)
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !dir.join("held").exists() && start.elapsed() < LONG {
            std::thread::sleep(POLL);
        }
        let while_alive = claim(&dir, Duration::ZERO, |_| {});
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(matches!(while_alive.unwrap(), Claim::Leave), "the child had it");
        assert!(matches!(claim(&dir, LONG, |_| {}).unwrap(), Claim::Open(Some(_))));
    }

    #[test]
    fn only_a_running_moe_is_brought_forward() {
        assert!(is_moe(Path::new("/Applications/Moe.app/Contents/MacOS/Moe")));
        assert!(is_moe(Path::new("/Applications/Moe.app/Contents/MacOS/Moe-classic")));
        assert!(is_moe(Path::new("/x/target/debug/moe")));
        assert!(is_moe(Path::new("/x/target/debug/moe-rune")));
        assert!(!is_moe(Path::new("/x/moe-daemon")));
        assert!(!is_moe(Path::new("/bin/sh")));
        assert_eq!(exe_of(std::process::id()).and_then(|p| p.canonicalize().ok()), std::env::current_exe().unwrap().canonicalize().ok());
        assert_eq!(exe_of(u32::MAX - 1), None);
    }
}
