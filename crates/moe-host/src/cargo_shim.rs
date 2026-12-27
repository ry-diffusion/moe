//! The `cargo` the workers run (card #822, ADR 0114). Moe puts a tiny script named `cargo` first on a worker's PATH; it runs
//! `<moe> cargo-shim <args>`, which waits for a slot of the machine-wide heavy queue before a build, check, clippy, test, nextest, run,
//! bench or doc, then execs the real cargo holding the slot (the lock is inherited, so it is released when cargo ends, whatever kills
//! it). Anything else (fmt, metadata, tree, clean, --version) passes straight through. A cargo started by a cargo that already holds
//! a slot (`MOE_HEAVY_HELD`) passes through too, so nested calls never wait for themselves. The guarantee does not depend on the
//! model: it is the PATH, not the prompt.

use std::path::{Path, PathBuf};

use crate::task_queue::{self, Hold, Priority, Queue};

/// The machine's jobserver in an agent's environment; the shim hands it to the cargo it runs.
pub const JOBSERVER_ENV: &str = "MOE_JOBSERVER";

/// The subcommands that wait for a heavy slot.
const HEAVY: &[&str] = &["build", "b", "check", "c", "clippy", "test", "t", "nextest", "run", "r", "bench", "doc", "d", "fix", "install", "miri"];

/// Global flags of cargo that take a value (the value is not the subcommand).
const WITH_VALUE: &[&str] = &["-Z", "-C", "--config", "--color", "--manifest-path"];

/// The subcommand of a cargo command line (`+toolchain` and global flags skipped).
pub fn subcommand(args: &[String]) -> Option<&str> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a.starts_with('+') {
            continue;
        }
        if WITH_VALUE.contains(&a.as_str()) {
            it.next();
            continue;
        }
        if a.starts_with('-') {
            continue;
        }
        return Some(a.as_str());
    }
    None
}

/// Whether this command line waits for a slot.
pub fn is_heavy(args: &[String], held: bool) -> bool {
    !held && subcommand(args).is_some_and(|s| HEAVY.contains(&s))
}

/// The directory of the shim script.
pub fn shim_dir() -> PathBuf {
    task_queue::base().join("bin")
}

/// The shim script for the executable `exe`.
pub fn script(exe: &Path) -> String {
    let exe = exe.display().to_string().replace('\'', "'\\''");
    format!("#!/bin/sh\n# Moe's cargo shim (card #822, ADR 0114): heavy cargo commands wait for a slot of the machine first.\nexec '{exe}' cargo-shim \"$@\"\n")
}

/// `moe browser` for an agent (card MOE-1318). Only that: the other commands are Moe's own, and with none it opens the app.
fn moe_script(exe: &Path) -> String {
    let exe = exe.display().to_string().replace('\'', "'\\''");
    format!("#!/bin/sh\n[ \"$1\" = browser ] || {{ echo \"usage: moe browser <what you would give to playwright>\" >&2; exit 2; }}\nexec '{exe}' \"$@\"\n")
}

/// Writes the shim (once per process, rewritten when the executable moved) and returns its directory; None when it cannot be written.
pub fn install() -> Option<PathBuf> {
    static DONE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DONE.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        let dir = shim_dir();
        match write_shim(&dir, &exe) {
            Ok(()) => Some(dir),
            Err(e) => {
                tracing::warn!(error = %e, "could not write the cargo shim");
                None
            }
        }
    })
    .clone()
}

fn write_shim(dir: &Path, exe: &Path) -> std::io::Result<()> {
    if let Some(base) = dir.parent().filter(|b| *b == task_queue::base()) {
        task_queue::ensure_private(base)?;
    }
    std::fs::create_dir_all(dir)?;
    write_script(dir, "cargo", &script(exe))?;
    // Card #824: npm, pnpm, yarn and bun shims refuse a declared task run directly (they only check, never queue).
    for program in crate::run_task::guard::SHIMMED {
        write_script(dir, program, &crate::run_task::guard::script(exe, program))?;
    }
    write_script(dir, "moe", &moe_script(exe))
}

/// The folder a run of `run_task` has at the end of its PATH: only `moe browser` is in it, none of the agents' shims. `None` when it
/// cannot be written.
pub fn for_runs() -> Option<PathBuf> {
    let dir = task_queue::base().join("bin-run");
    let exe = std::env::current_exe().ok()?;
    let done = std::fs::create_dir_all(&dir).and_then(|()| write_script(&dir, "moe", &moe_script(&exe)));
    done.map_err(|e| tracing::warn!(error = %e, "a run has no `moe browser`")).ok()?;
    Some(dir)
}

fn write_script(dir: &Path, name: &str, body: &str) -> std::io::Result<()> {
    let path = dir.join(name);
    if std::fs::read_to_string(&path).ok().as_deref() == Some(body) {
        return Ok(());
    }
    let tmp = dir.join(format!("{name}.{}", std::process::id()));
    std::fs::write(&tmp, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(tmp, path)
}

/// The real cargo: the first `cargo` on PATH outside the shim's directory.
pub fn real_cargo(path: &std::ffi::OsStr, shim: &Path) -> Option<PathBuf> {
    std::env::split_paths(path).filter(|d| d != shim).map(|d| d.join("cargo")).find(|c| c.is_file())
}

/// The waiting message a worker sees on stderr (the agent reads it in the command's output).
pub fn hold_line(hold: &Hold) -> String {
    format!("moe: cargo {}", crate::orchestra::heavy::hold_note(hold))
}

/// Runs the shim: `args` are cargo's. Returns the exit code when it could not exec cargo.
pub fn main(args: &[String]) -> i32 {
    let shim = shim_dir();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let Some(cargo) = real_cargo(&path, &shim) else {
        eprintln!("moe: cargo shim: no cargo found on PATH outside {}", shim.display());
        return 127;
    };
    // Card #824: a declared task (cargo test, build, clippy...) run directly by an agent is refused; run_task runs it.
    if let Some(msg) = crate::run_task::guard::shim_refusal(&std::env::current_dir().unwrap_or_default(), "cargo", args, moe_core::tasks::load::guard_on()) {
        eprintln!("{msg}");
        return 2;
    }
    let mut cmd = std::process::Command::new(&cargo);
    cmd.args(args);
    let held = std::env::var_os("MOE_HEAVY_HELD").is_some();
    let mut _slot = None;
    if is_heavy(args, held) {
        let q = Queue::named(task_queue::HEAVY);
        let cores = task_queue::cores();
        let cap = || q.cap().unwrap_or_else(|| task_queue::default_heavy_slots(cores));
        let card = std::env::var("MOE_CARD").ok().and_then(|c| c.parse().ok());
        let here = std::env::current_dir().ok().and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        let label = format!("cargo {} ({here})", subcommand(args).unwrap_or_default());
        match q.enqueue(Priority::Worker, &label, card) {
            Ok(w) => {
                let cwd = std::env::current_dir().unwrap_or_default();
                let reserve = crate::orchestra::gate_disk::task_reservation(&cwd);
                let admit = |h| task_queue::admit_load(&task_queue::machine(), h).and_then(|()| crate::orchestra::gate_disk::admit_task(reserve, h, || crate::orchestra::autopilot::free_bytes(&cwd)));
                let slot = w.wait(task_queue::POLL, cap, admit, |hold| eprintln!("{}", hold_line(hold)), || false);
                if let Some(slot) = slot {
                    #[cfg(unix)]
                    slot.inherit_on_exec();
                    let running = q.held().max(1);
                    // Values Moe put in the agent's environment (MOE_HEAVY_BUDGET) are replaced by the share of the moment; the user's are kept when smaller.
                    let moe_set = std::env::var_os("MOE_HEAVY_BUDGET").is_some();
                    cmd.envs(task_queue::budget_env(cores, running, |k| if moe_set { None } else { std::env::var(k).ok() }));
                    if let Ok(flags) = std::env::var(JOBSERVER_ENV) {
                        cmd.env("CARGO_MAKEFLAGS", flags).env("PATH", crate::jobserver::make_first(&path.to_string_lossy()));
                    }
                    _slot = Some(slot);
                }
            }
            Err(e) => eprintln!("moe: cargo shim: the heavy queue is unavailable ({e}); running without a slot"),
        }
        cmd.env("MOE_HEAVY_HELD", "1");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        let e = cmd.exec();
        eprintln!("moe: cargo shim: could not run {}: {e}", cargo.display());
        126
    }
    #[cfg(not(unix))]
    match cmd.status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("moe: cargo shim: could not run {}: {e}", cargo.display());
            126
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn heavy_subcommands_wait_and_the_rest_pass_through() {
        assert!(is_heavy(&a("build -p moe-host"), false));
        assert!(is_heavy(&a("+nightly clippy --workspace"), false));
        assert!(is_heavy(&a("--locked -Z unstable-options nextest run -p x"), false));
        assert!(is_heavy(&a("-C crates/moe test"), false));
        assert!(!is_heavy(&a("fmt --all"), false));
        assert!(!is_heavy(&a("metadata --format-version 1"), false));
        assert!(!is_heavy(&a("--version"), false));
        assert!(!is_heavy(&a(""), false));
        assert!(!is_heavy(&a("build"), true), "a cargo inside a cargo that holds a slot never waits for itself");
    }

    #[test]
    fn the_real_cargo_is_found_outside_the_shim_dir() {
        let root = std::env::temp_dir().join(format!("moe-shim-test-{}", std::process::id()));
        let (shim, real) = (root.join("shim"), root.join("real"));
        for d in [&shim, &real] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("cargo"), "").unwrap();
        }
        let path = std::env::join_paths([&shim, &real]).unwrap();
        assert_eq!(real_cargo(&path, &shim), Some(real.join("cargo")));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_script_execs_moe_with_the_args_quoted() {
        let s = script(Path::new("/Applications/Moe it's.app/Contents/MacOS/moe"));
        assert!(s.starts_with("#!/bin/sh\n"));
        assert!(s.ends_with("exec '/Applications/Moe it'\\''s.app/Contents/MacOS/moe' cargo-shim \"$@\"\n"), "{s}");
    }

    #[cfg(unix)]
    #[test]
    fn the_installed_shim_is_executable_and_rewritten_only_when_it_changes() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("moe-shim-install-{}", std::process::id()));
        write_shim(&dir, Path::new("/x/moe")).unwrap();
        let p = dir.join("cargo");
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o755);
        let before = std::fs::metadata(&p).unwrap().modified().unwrap();
        write_shim(&dir, Path::new("/x/moe")).unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(), before);
        // Card MOE-1318: one that came with a later version is written beside the ones that were there.
        std::fs::remove_file(dir.join("moe")).unwrap();
        write_shim(&dir, Path::new("/x/moe")).unwrap();
        let none = std::process::Command::new(dir.join("moe")).output().unwrap();
        assert_eq!(none.status.code(), Some(2), "it never opens the app");
        let _ = std::fs::remove_dir_all(dir);
    }
}
