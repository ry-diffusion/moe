use std::ffi::OsStr;
use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};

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

/// Runs a program in a window of the terminal, with `var` set to `value` for it.
#[cfg(target_os = "macos")]
pub fn run_in_terminal(exe: &str, args: &[&str], var: &str, value: &str) -> io::Result<()> {
    let quoted = |s: &str| s.replace('\'', "'\\''");
    let line = format!("{var}='{}' '{}' {}", quoted(value), quoted(exe), args.join(" "));
    let line = line.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("tell application \"Terminal\"\nactivate\ndo script \"{line}\"\nend tell");
    Command::new("/usr/bin/osascript").args(["-e", &script]).spawn().map(|_| ())
}

/// Runs a program in a window of the terminal, with `var` set to `value` for it.
#[cfg(not(target_os = "macos"))]
pub fn run_in_terminal(exe: &str, args: &[&str], var: &str, value: &str) -> io::Result<()> {
    let none = |why: &str| io::Error::new(io::ErrorKind::NotFound, format!("{why}: run `{var}='{value}' {exe} {}` in a terminal of this computer", args.join(" ")));
    if ["DISPLAY", "WAYLAND_DISPLAY"].iter().all(|v| std::env::var_os(v).is_none_or(|v| v.is_empty())) {
        return Err(none("no window can be opened here"));
    }
    let own = std::env::var("TERMINAL").ok();
    let known = [("x-terminal-emulator", "-e"), ("gnome-terminal", "--"), ("konsole", "-e"), ("xfce4-terminal", "-x"), ("kitty", "--"), ("xterm", "-e")];
    let mut all = own.iter().map(|t| (t.as_str(), "-e")).chain(known);
    let Some((term, flag)) = all.find_map(|(t, flag)| Some((moe_acp::which(t)?, flag))) else { return Err(none("no terminal was found")) };
    // Some hand the work to a program that is already open, which has other variables: `env` sets this one.
    Command::new(term).args([flag, "env", &format!("{var}={value}"), exe]).args(args).spawn().map(|_| ())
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

/// Opens this program again with `args`, about a second from now and whatever happens to this process.
pub fn relaunch(exe: &Path, args: &[&str]) -> io::Result<()> {
    // …/Moe.app/Contents/MacOS/moe → …/Moe.app; outside a bundle, run the binary again.
    let bundle = exe.ancestors().nth(3).filter(|b| b.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf);
    let cmd = relaunch_command(bundle.as_deref(), exe, args);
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

fn relaunch_command(bundle: Option<&Path>, exe: &Path, args: &[&str]) -> String {
    let args: String = args.iter().map(|a| format!(" {}", shell_quote(a))).collect();
    match bundle {
        Some(b) if args.is_empty() => format!("sleep 1; /usr/bin/open -n {}", shell_quote(&b.display().to_string())),
        Some(b) => format!("sleep 1; /usr/bin/open -n {} --args{args}", shell_quote(&b.display().to_string())),
        None => format!("sleep 1; {}{args} >/dev/null 2>&1 &", shell_quote(&exe.display().to_string())),
    }
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The keep-awake guard. On macOS it owns `IOKit` power assertions taken in this process (no helper
/// process); they vanish with Moe and are released on drop. Elsewhere on unix it holds nothing.
pub struct KeepAwake {
    #[allow(dead_code)]
    ids: Vec<u32>,
}

/// How long the bridge `caffeinate` lives (seconds): longer than a restart takes (card #456).
pub const BRIDGE_SECS: u32 = 90;

/// The reason `pmset -g assertions` shows.
#[cfg(all(target_os = "macos", not(any(test, feature = "test-support"))))]
const ASSERTION_NAME: &str = "Moe: agents working";

#[cfg(target_os = "macos")]
#[allow(unsafe_code, dead_code)]
mod iokit {
    use std::ffi::{c_char, c_void};

    pub type CFStringRef = *const c_void;
    pub const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    pub const K_IOPM_ASSERTION_LEVEL_ON: u32 = 255;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        pub fn CFStringCreateWithCString(alloc: *const c_void, c_str: *const c_char, encoding: u32) -> CFStringRef;
        pub fn CFRelease(cf: *const c_void);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        pub fn CFStringGetCString(s: CFStringRef, buf: *mut c_char, size: isize, encoding: u32) -> u8;
    }

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        pub fn IOPSCopyPowerSourcesInfo() -> *const c_void;
        pub fn IOPSGetProvidingPowerSourceType(blob: *const c_void) -> CFStringRef;
        pub fn IOPMAssertionCreateWithName(kind: CFStringRef, level: u32, name: CFStringRef, id: *mut u32) -> i32;
        pub fn IOPMAssertionRelease(id: u32) -> i32;
    }
}

/// Whether the Mac runs on battery now (`IOPSGetProvidingPowerSourceType` is "Battery Power"); `None` when it
/// cannot tell, and always under tests and off macOS (card #459). Cheap: called on every keep-awake tick.
#[cfg(all(target_os = "macos", not(any(test, feature = "test-support"))))]
#[allow(unsafe_code)]
pub fn on_battery() -> Option<bool> {
    use iokit::{CFRelease, CFStringGetCString, IOPSCopyPowerSourcesInfo, IOPSGetProvidingPowerSourceType, K_CF_STRING_ENCODING_UTF8};
    // SAFETY: the blob is +1 owned (null on failure) and released below; the type string follows the Get rule
    // (borrowed from the blob), so it is only read before the release, into a local buffer that is large enough.
    unsafe {
        let blob = IOPSCopyPowerSourcesInfo();
        if blob.is_null() {
            return None;
        }
        let kind = IOPSGetProvidingPowerSourceType(blob);
        let mut buf = [0 as std::ffi::c_char; 64];
        let ok = !kind.is_null() && CFStringGetCString(kind, buf.as_mut_ptr(), 64, K_CF_STRING_ENCODING_UTF8) != 0;
        let name = ok.then(|| std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned());
        CFRelease(blob);
        name.map(|n| n == "Battery Power")
    }
}

#[cfg(not(all(target_os = "macos", not(any(test, feature = "test-support")))))]
pub fn on_battery() -> Option<bool> {
    None
}

/// Whether the system log shows a "Clamshell Sleep" at or after `since` (unix seconds). `pmset -g log` is
/// the only record of the sleep reason (`DarkWakes` overwrite the live one) and takes seconds, so call this
/// off the UI thread. False under tests and off macOS.
#[cfg(all(target_os = "macos", not(any(test, feature = "test-support"))))]
pub fn clamshell_sleep_since(since: i64) -> bool {
    use std::io::BufRead as _;
    let Ok(mut child) = Command::new("pmset").args(["-g", "log"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return false;
    };
    let found = child.stdout.take().is_some_and(|out| {
        std::io::BufReader::new(out).split(b'\n').map_while(Result::ok).any(|l| crate::keep_awake::clamshell_sleep_since([String::from_utf8_lossy(&l).as_ref()], since))
    });
    let _ = child.kill();
    let _ = child.wait();
    found
}

#[cfg(not(all(target_os = "macos", not(any(test, feature = "test-support")))))]
pub fn clamshell_sleep_since(_since: i64) -> bool {
    false
}

/// One assertion of `kind` named `name`; the id on success.
#[cfg(all(target_os = "macos", not(any(test, feature = "test-support"))))]
#[allow(unsafe_code)]
fn create_assertion(kind: &std::ffi::CStr, name: &std::ffi::CStr) -> Result<u32, String> {
    use iokit::{CFRelease, CFStringCreateWithCString, IOPMAssertionCreateWithName, K_CF_STRING_ENCODING_UTF8, K_IOPM_ASSERTION_LEVEL_ON};
    // SAFETY: both pointers are valid NUL-terminated C strings for the call; a null allocator selects
    // the default one. The returned CFStrings (+1 owned, or null on failure) are released below.
    let (k, n) = unsafe {
        (
            CFStringCreateWithCString(std::ptr::null(), kind.as_ptr(), K_CF_STRING_ENCODING_UTF8),
            CFStringCreateWithCString(std::ptr::null(), name.as_ptr(), K_CF_STRING_ENCODING_UTF8),
        )
    };
    let mut id = 0u32;
    let rc = if k.is_null() || n.is_null() {
        -1
    } else {
        // SAFETY: `k` and `n` are live CFStrings, and `id` is a valid out pointer for the call.
        unsafe { IOPMAssertionCreateWithName(k, K_IOPM_ASSERTION_LEVEL_ON, n, &raw mut id) }
    };
    for cf in [k, n] {
        if !cf.is_null() {
            // SAFETY: `cf` came from CFStringCreateWithCString above and is released exactly once.
            unsafe { CFRelease(cf) };
        }
    }
    if rc == 0 { Ok(id) } else { Err(format!("IOPMAssertionCreateWithName {kind:?} failed: {rc}")) }
}

impl KeepAwake {
    /// On macOS: `PreventUserIdleSystemSleep` (what `caffeinate -i` takes) and `PreventSystemSleep`
    /// (`-s`; macOS only honours it on AC power). Under `cfg(test)` or the `test-support` feature nothing
    /// is held: every test that builds a Moe runs the keep-awake tick (card #456).
    pub fn start() -> Result<Self, String> {
        #[cfg(all(target_os = "macos", not(any(test, feature = "test-support"))))]
        {
            let name = std::ffi::CString::new(ASSERTION_NAME).expect("no NUL in the name");
            let mut guard = Self { ids: Vec::new() };
            for kind in [c"PreventUserIdleSystemSleep", c"PreventSystemSleep"] {
                // On error the guard drops and releases what it already took.
                guard.ids.push(create_assertion(kind, &name)?);
            }
            Ok(guard)
        }
        #[cfg(not(all(target_os = "macos", not(any(test, feature = "test-support")))))]
        {
            Ok(Self { ids: Vec::new() })
        }
    }

    /// Whether this guard holds a real OS assertion.
    pub fn held(&self) -> bool {
        !self.ids.is_empty()
    }

    /// A short `caffeinate -i -s -t 90`, not tied to this process and in its own process group, so it
    /// outlives the Moe that quits. Plan B of card #456, because the relauncher cannot hold the
    /// assertion: its command is `sh -c "sleep 1; open -n …"` (no `IOKit` in sh), and the next Moe boots
    /// that job out at startup (ADR 0042, card #291), which would drop the assertion before the new
    /// Moe's first keep-awake tick takes over. This process is detached and expires on its own.
    /// A no-op under tests and off macOS.
    pub fn bridge() -> io::Result<()> {
        #[cfg(all(target_os = "macos", not(any(test, feature = "test-support"))))]
        {
            Command::new("caffeinate")
                .args(["-i", "-s", "-t", &BRIDGE_SECS.to_string()])
                .process_group(0)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(|_| ())
        }
        #[cfg(not(all(target_os = "macos", not(any(test, feature = "test-support")))))]
        {
            Ok(())
        }
    }
}

impl Drop for KeepAwake {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        for id in self.ids.drain(..) {
            // SAFETY: `id` came from a successful IOPMAssertionCreateWithName and is released once.
            unsafe { iokit::IOPMAssertionRelease(id) };
        }
    }
}

pub fn link_dir(src: &Path, dst: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(src, dst)
}

/// The login shell for gates: `zsh` (macOS, and the dev machines whose profile sets up cargo and sccache),
/// else `bash`, else `/bin/sh`, each found on the search path. A fixed `/bin/zsh` does not exist on the
/// GitHub Linux runners, and the gates then failed with "No such file or directory" (card #646).
fn login_shell(find: impl Fn(&str) -> Option<std::path::PathBuf>) -> (std::path::PathBuf, &'static str) {
    for name in ["zsh", "bash"] {
        if let Some(p) = find(name) {
            return (p, "-lc");
        }
    }
    (std::path::PathBuf::from("/bin/sh"), "-c")
}

pub fn shell_command(script: &str, login: bool) -> Command {
    if login {
        let (shell, flag) = login_shell(moe_acp::which);
        let mut c = Command::new(shell);
        c.args([flag, script]);
        c
    } else {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", script]);
        c
    }
}

#[cfg(test)]
mod login_shell_tests {
    use super::login_shell;
    use std::path::PathBuf;

    #[test]
    fn prefers_zsh_then_bash_then_sh() {
        let only = |names: &'static [&'static str]| move |n: &str| names.contains(&n).then(|| PathBuf::from(format!("/x/{n}")));
        assert_eq!(login_shell(only(&["zsh", "bash"])), (PathBuf::from("/x/zsh"), "-lc"));
        assert_eq!(login_shell(only(&["bash"])), (PathBuf::from("/x/bash"), "-lc"));
        assert_eq!(login_shell(only(&[])), (PathBuf::from("/bin/sh"), "-c"));
    }

    #[test]
    fn the_shell_the_gate_uses_exists_here() {
        let c = super::shell_command("true", true);
        let prog = PathBuf::from(c.get_program());
        assert!(prog.is_file(), "{} must exist", prog.display());
    }
}

// shortcut: the unix process-group runner lives in moe-acp (the single source); keep it there.
pub use moe_acp::{run_in_process_group, run_in_process_group_observed, run_in_process_group_with_input};

/// Fallback ceiling on macOS when `kern.maxfilesperproc` cannot be read.
#[cfg(target_os = "macos")]
const MACOS_NOFILE_FALLBACK: libc::rlim_t = 10240;

/// The per-process file ceiling macOS accepts (`kern.maxfilesperproc`), or the fallback.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn macos_max_files_per_proc() -> libc::rlim_t {
    let mut value: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>();
    // SAFETY: the name is a NUL-terminated string and `value`/`len` describe a valid c_int buffer.
    let rc = unsafe { libc::sysctlbyname(c"kern.maxfilesperproc".as_ptr(), (&raw mut value).cast(), &raw mut len, std::ptr::null_mut(), 0) };
    if rc == 0 && value > 0 { value as libc::rlim_t } else { MACOS_NOFILE_FALLBACK }
}

/// The kernel's free-memory percentage (`kern.memorystatus_level`, 0–100, what `memory_pressure` prints), or None when unreadable.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub fn memorystatus_level() -> Option<u32> {
    let mut value: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>();
    // SAFETY: the name is a NUL-terminated string and `value`/`len` describe a valid c_int buffer.
    let rc = unsafe { libc::sysctlbyname(c"kern.memorystatus_level".as_ptr(), (&raw mut value).cast(), &raw mut len, std::ptr::null_mut(), 0) };
    u32::try_from(value).ok().filter(|v| rc == 0 && *v <= 100)
}

/// Raises this process's soft `RLIMIT_NOFILE` (card #499). launchd starts Moe with a soft limit of 256, which
/// children (gates, sccache, holders, agents) inherit and then fail with "Too many open files".
/// macOS: up to min(hard, kern.maxfilesperproc), never `RLIM_INFINITY` (setrlimit rejects it). Linux: up to the hard
/// limit. Only this process (and what it spawns later) changes; launchd's own limit is untouched.
/// Returns `(soft_before, soft_after)`; best effort, failures are logged and leave the limit as it was.
#[allow(unsafe_code)]
pub fn raise_nofile() -> Option<(u64, u64)> {
    let mut lim = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: `lim` is a valid out-pointer for getrlimit.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut lim) } != 0 {
        tracing::warn!(error = %io::Error::last_os_error(), "nofile: getrlimit failed");
        return None;
    }
    let before = lim.rlim_cur;
    #[cfg(target_os = "macos")]
    let ceiling = lim.rlim_max.min(macos_max_files_per_proc());
    #[cfg(not(target_os = "macos"))]
    let ceiling = lim.rlim_max;
    if ceiling > before {
        let want = libc::rlimit { rlim_cur: ceiling, rlim_max: lim.rlim_max };
        // SAFETY: `want` is a valid rlimit with cur <= max.
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raw const want) } != 0 {
            tracing::warn!(error = %io::Error::last_os_error(), before, wanted = ceiling, "nofile: setrlimit failed");
        }
    }
    // SAFETY: as above.
    let after = if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut lim) } == 0 { lim.rlim_cur } else { before };
    tracing::info!(before, after, hard = lim.rlim_max, "nofile: soft limit raised");
    Some((before, after))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relaunch_carries_its_arguments_in_a_bundle_and_out_of_it() {
        let (app, exe) = (Path::new("/A b/Moe.app"), Path::new("/x/moe-rune"));
        assert_eq!(relaunch_command(Some(app), exe, &[]), "sleep 1; /usr/bin/open -n '/A b/Moe.app'");
        assert_eq!(relaunch_command(Some(app), exe, &["--owner"]), "sleep 1; /usr/bin/open -n '/A b/Moe.app' --args '--owner'");
        assert_eq!(relaunch_command(None, exe, &["--owner"]), "sleep 1; '/x/moe-rune' '--owner' >/dev/null 2>&1 &");
    }

    #[test]
    #[allow(unsafe_code)]
    fn raise_nofile_lifts_soft_within_hard_and_children_inherit_it() {
        let (before, after) = raise_nofile().expect("rlimit readable");
        let mut lim = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut lim) }, 0);
        assert!(after >= before, "soft went down: {before} -> {after}");
        assert!(after <= lim.rlim_max, "soft {after} above hard {}", lim.rlim_max);
        assert_eq!(after, lim.rlim_cur);
        let out = std::process::Command::new("/bin/sh").args(["-c", "ulimit -n"]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), after.to_string());
    }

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
}
