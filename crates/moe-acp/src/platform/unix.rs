use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

pub use std::os::unix::net::{UnixListener, UnixStream};

use super::home_dir;

pub type SocketId = u64;

pub fn configure_background_command(_cmd: &mut Command) {}

pub fn configure_child(cmd: &mut Command, own_group: bool) {
    if own_group {
        cmd.process_group(0);
    }
}

/// A holder process that outlives Moe.
pub enum DetachedChild {
    Std(Child),
    #[cfg(target_os = "macos")]
    Launchd(macos::Job),
    #[cfg(target_os = "linux")]
    Systemd(super::linux::Unit),
}

impl DetachedChild {
    pub fn id(&self) -> u32 {
        match self {
            Self::Std(c) => c.id(),
            #[cfg(target_os = "macos")]
            Self::Launchd(j) => j.pid,
            #[cfg(target_os = "linux")]
            Self::Systemd(u) => u.pid,
        }
    }

    pub fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        match self {
            Self::Std(c) => c.try_wait(),
            #[cfg(target_os = "macos")]
            Self::Launchd(j) => Ok(j.exit_status()),
            #[cfg(target_os = "linux")]
            Self::Systemd(u) => Ok(u.exit_status()),
        }
    }

    /// Releases what the OS keeps for a finished holder (the launchd job entry). Call it once the holder
    /// has exited; a no-op elsewhere.
    pub fn cleanup(&self) {
        #[cfg(target_os = "macos")]
        if let Self::Launchd(j) = self {
            j.bootout_if_finished();
        }
        #[cfg(target_os = "linux")]
        if let Self::Systemd(u) = self {
            u.cleanup();
        }
    }

    pub fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        match self {
            Self::Std(c) => c.wait(),
            #[cfg(target_os = "macos")]
            Self::Launchd(j) => loop {
                if let Some(status) = j.exit_status() {
                    return Ok(status);
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            },
            #[cfg(target_os = "linux")]
            Self::Systemd(u) => loop {
                if let Some(status) = u.exit_status() {
                    return Ok(status);
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            },
        }
    }
}

/// Starts `cmd` detached from Moe (own process group) with stdout and stderr appended to `log`.
/// On macOS the holder is started by launchd so it is not a subordinate of the app (see [`macos`]).
pub fn spawn_detached(mut cmd: Command, log: &Path) -> std::io::Result<DetachedChild> {
    #[cfg(target_os = "macos")]
    match macos::submit(&cmd, log) {
        Ok(job) => return Ok(DetachedChild::Launchd(job)),
        Err(e) => tracing::warn!(error = %e, "launchd holder spawn failed; falling back to a plain spawn (the Dock may keep a ghost icon after a restart)"),
    }
    #[cfg(target_os = "linux")]
    if super::linux::strategy() == super::systemd::HolderStrategy::SystemdRun {
        match super::linux::submit(&cmd, log) {
            Ok(unit) => return Ok(DetachedChild::Systemd(unit)),
            Err(e) => tracing::warn!(error = %e, "systemd-run holder spawn failed; falling back to setsid"),
        }
    }
    let log = std::fs::OpenOptions::new().create(true).append(true).open(log)?;
    cmd.stdin(std::process::Stdio::null()).stdout(log.try_clone()?).stderr(log);
    #[cfg(target_os = "linux")]
    {
        super::linux::spawn_setsid(&mut cmd).map(DetachedChild::Std)
    }
    #[cfg(not(target_os = "linux"))]
    {
        cmd.process_group(0);
        cmd.spawn().map(DetachedChild::Std)
    }
}

/// macOS keeps an exited app's Dock icon (`exited-with-subordinates` in `lsappinfo`) while any process
/// in its coalition lives, and a holder that survives a restart is exactly that. `posix_spawn` with
/// `responsibility_spawnattrs_setdisclaim` does not leave the coalition (measured with `lsappinfo`), but a
/// job bootstrapped into launchd's GUI domain does: launchd, not Moe, is its parent, so it has its own
/// coalition and Moe's icon goes away when Moe quits. The holder's socket protocol is unchanged.
#[cfg(target_os = "macos")]
pub mod macos {
    use std::path::Path;
    use std::process::{Command, Stdio};

    /// A bootstrapped launchd job running one holder.
    pub struct Job {
        pub pid: u32,
        pub label: String,
    }

    /// What `launchctl print` says about a job.
    #[derive(Debug, Default, PartialEq, Eq)]
    pub struct PrintInfo {
        pub pid: Option<u32>,
        /// Exit code of the last run (`last exit code = N`).
        pub exit_code: Option<i32>,
        /// Signal that ended the last run (`last terminated by signal = Killed: 9`), as a number when known.
        pub signal: Option<i32>,
    }

    fn signal_number(name: &str) -> Option<i32> {
        let name = name.trim();
        if let Ok(n) = name.parse() {
            return Some(n);
        }
        // launchd prints strsignal() text, e.g. "Killed: 9", "Segmentation fault: 11", "Terminated: 15".
        name.rsplit(':').next().and_then(|n| n.trim().parse().ok())
    }

    /// Parses the output of `launchctl print gui/<uid>/<label>`.
    pub fn parse_print(out: &str) -> PrintInfo {
        let mut info = PrintInfo::default();
        for line in out.lines() {
            let line = line.trim();
            if let Some(v) = line.strip_prefix("pid = ") {
                info.pid = v.trim().parse().ok();
            } else if let Some(v) = line.strip_prefix("last exit code = ").or_else(|| line.strip_prefix("last exit status = ")) {
                info.exit_code = v.trim().parse().ok();
            } else if let Some(v) = line.strip_prefix("last terminated by signal = ") {
                info.signal = signal_number(v);
            }
        }
        info
    }

    fn exit_status_of(info: &PrintInfo) -> std::process::ExitStatus {
        use std::os::unix::process::ExitStatusExt;
        match (info.signal, info.exit_code) {
            (Some(sig), _) => std::process::ExitStatus::from_raw(sig & 0x7f),
            (None, Some(code)) => std::process::ExitStatus::from_raw((code & 0xff) << 8),
            (None, None) => std::process::ExitStatus::from_raw(0),
        }
    }

    /// What `launchctl print` told us about a job.
    #[derive(Debug, PartialEq, Eq)]
    pub enum Lookup {
        Found(PrintInfo),
        /// launchd has no such service (exit 113, "Could not find service"): the only proof of "gone".
        NotFound,
        /// Any other failure (busy, timeout, spawn error): we do not know.
        Unknown(String),
    }

    /// Classifies a finished `launchctl print`.
    pub fn classify_print(code: Option<i32>, stdout: &str, stderr: &str) -> Lookup {
        if code == Some(0) {
            Lookup::Found(parse_print(stdout))
        } else if code == Some(113) || stderr.contains("Could not find service") {
            Lookup::NotFound
        } else {
            Lookup::Unknown(format!("exit {code:?}: {}", stderr.trim()))
        }
    }

    fn lookup_job(label: &str) -> Lookup {
        let target = format!("gui/{}/{label}", uid());
        match Command::new("/bin/launchctl").args(["print", &target]).stdin(Stdio::null()).output() {
            Ok(o) => classify_print(o.status.code(), &String::from_utf8_lossy(&o.stdout), &String::from_utf8_lossy(&o.stderr)),
            Err(e) => Lookup::Unknown(e.to_string()),
        }
    }

    /// `Some` only when launchd answered; an unknown outcome is logged and yields `None`.
    fn print_job(label: &str) -> Option<PrintInfo> {
        match lookup_job(label) {
            Lookup::Found(i) => Some(i),
            Lookup::NotFound => None,
            Lookup::Unknown(why) => {
                tracing::warn!(label, %why, "launchctl print failed; job state unknown");
                None
            }
        }
    }

    impl Job {
        /// `Some(status)` once the job is no longer running our pid: launchd forgot it, or it runs another
        /// pid, or it is not running. A reused pid therefore does not hide the exit (kill(pid, 0) would).
        pub fn exit_status(&self) -> Option<std::process::ExitStatus> {
            match lookup_job(&self.label) {
                Lookup::NotFound => Some(exit_status_of(&PrintInfo::default())),
                Lookup::Unknown(why) => {
                    tracing::warn!(label = %self.label, %why, "launchctl print failed; treating the holder as still running");
                    None
                }
                Lookup::Found(info) if info.pid == Some(self.pid) => None,
                Lookup::Found(info) => Some(exit_status_of(&info)),
            }
        }

        /// Boots the job out unless it now runs a different (newer) holder under the same label.
        pub fn bootout_if_finished(&self) {
            if print_job(&self.label).is_some_and(|i| i.pid.is_some() && i.pid != Some(self.pid)) {
                return;
            }
            bootout(&self.label);
        }
    }

    pub fn bootout(label: &str) {
        let _ = launchctl(&["bootout", &format!("gui/{}/{label}", uid())]);
    }

    /// For the holder itself, after its serve returned and its agent has exited: remove its own job entry.
    /// Only when the job still runs this process (a newer holder under the same label stays). launchd may
    /// SIGTERM us as part of the bootout, which is fine at this point.
    pub fn bootout_self(key: &str) {
        let label = format!("br.com.zesmoi.moe.hold.{key}");
        if print_job(&label).is_some_and(|i| i.pid == Some(std::process::id())) {
            bootout(&label);
        }
    }

    /// Plists older than this are leftovers of a Moe that died between writing and bootstrapping.
    const PLIST_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(60);

    fn launchd_dir() -> std::path::PathBuf {
        crate::hold::run_dir().join("launchd")
    }

    /// Removes `*.plist` files older than `max_age` from `dir` (a submit in progress writes a fresh one).
    pub fn sweep_plists(dir: &Path, max_age: std::time::Duration) -> usize {
        let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
        let mut n = 0;
        for e in rd.flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "plist") {
                continue;
            }
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a >= max_age);
            if old && std::fs::remove_file(&path).is_ok() {
                n += 1;
            }
        }
        if n > 0 {
            tracing::warn!(n, dir = %dir.display(), "removed leftover launchd plists (they can carry profile tokens)");
        }
        n
    }

    /// At app startup: sweep leftover plists and drop the finished relauncher job.
    pub fn startup_cleanup() {
        sweep_plists(&launchd_dir(), PLIST_MAX_AGE);
        // Only when launchd answered and the job is not running (an unknown state leaves it alone).
        if matches!(lookup_job(RELAUNCH_LABEL), Lookup::Found(i) if i.pid.is_none()) {
            bootout(RELAUNCH_LABEL);
        }
    }

    /// Writes the plist as a new 0600 file (never a wider mode, even briefly).
    pub fn write_private(path: &Path, contents: &str) -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let _ = std::fs::remove_file(path);
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        f.write_all(contents.as_bytes())
    }

    fn xml(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    fn launchctl(args: &[&str]) -> std::io::Result<String> {
        let out = Command::new("/bin/launchctl").args(args).stdin(Stdio::null()).output()?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(std::io::Error::other(format!("launchctl {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim())))
        }
    }

    /// The job's label: one per holder key (callers have validated the key as a file name).
    fn label_for(cmd: &Command) -> std::io::Result<String> {
        let mut args = cmd.get_args();
        let key = args.by_ref().skip_while(|a| *a != "--key").nth(1).and_then(|k| k.to_str());
        key.map(|k| format!("br.com.zesmoi.moe.hold.{k}")).ok_or_else(|| std::io::Error::other("not a `hold --key` command"))
    }

    #[allow(unsafe_code)]
    pub fn uid() -> u32 {
        // SAFETY: plain libc call.
        unsafe { libc::getuid() }
    }

    /// Label of the one-shot job that relaunches Moe (one at a time; a stale one is booted out first).
    pub const RELAUNCH_LABEL: &str = "br.com.zesmoi.moe.relaunch";

    /// What the job is, beyond the command it runs.
    pub struct Spec {
        pub label: String,
        /// Carry Moe's environment (plus the command's) into the job. Holders need it for the profile; the
        /// relauncher must not, so profile secrets never reach its plist.
        pub inherit_env: bool,
        /// Wait until launchd reports a pid (holders need it; the relauncher is fire-and-forget).
        pub wait_pid: bool,
    }

    /// A holder: label from `--key`, full environment, waits for the pid.
    pub fn submit(cmd: &Command, log: &Path) -> std::io::Result<Job> {
        submit_as(&Spec { label: label_for(cmd)?, inherit_env: true, wait_pid: true }, cmd, log)
    }

    /// The plist for a one-shot job: run once, never restart, never kill what the command leaves behind.
    pub fn plist_for(label: &str, cmd: &Command, log: &Path, inherit_env: bool) -> String {
        let mut env: std::collections::BTreeMap<String, String> = if inherit_env {
            std::env::vars_os().map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())).collect()
        } else {
            std::collections::BTreeMap::new()
        };
        for (k, v) in cmd.get_envs() {
            match v {
                Some(v) => env.insert(k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()),
                None => env.remove(&*k.to_string_lossy()),
            };
        }
        let mut plist = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n");
        plist += &format!("<key>Label</key><string>{}</string>\n<key>ProgramArguments</key><array>", xml(label));
        plist += &format!("<string>{}</string>", xml(&cmd.get_program().to_string_lossy()));
        for a in cmd.get_args() {
            plist += &format!("<string>{}</string>", xml(&a.to_string_lossy()));
        }
        plist += "</array>\n<key>EnvironmentVariables</key><dict>";
        for (k, v) in &env {
            plist += &format!("<key>{}</key><string>{}</string>", xml(k), xml(v));
        }
        plist += "</dict>\n";
        plist += &format!("<key>StandardOutPath</key><string>{0}</string><key>StandardErrorPath</key><string>{0}</string>\n", xml(&log.to_string_lossy()));
        plist += "<key>RunAtLoad</key><true/><key>KeepAlive</key><false/><key>AbandonProcessGroup</key><true/><key>ProcessType</key><string>Interactive</string>\n</dict></plist>\n";
        plist
    }

    pub fn submit_as(spec: &Spec, cmd: &Command, log: &Path) -> std::io::Result<Job> {
        let label = spec.label.clone();
        let domain = format!("gui/{}", uid());
        let plist = plist_for(&label, cmd, log, spec.inherit_env);

        // A previous holder of the same key was already cleared by the caller; drop a stale job entry.
        let _ = launchctl(&["bootout", &format!("{domain}/{label}")]);
        // The plist carries the profile env (tokens): private file, removed as soon as launchd has loaded it.
        let dir = launchd_dir();
        std::fs::create_dir_all(&dir)?;
        super::restrict_dir_permissions(&dir)?;
        sweep_plists(&dir, PLIST_MAX_AGE);
        let path = dir.join(format!("{label}.plist"));
        write_private(&path, &plist)?;
        let booted = launchctl(&["bootstrap", &domain, &path.to_string_lossy()]);
        let _ = std::fs::remove_file(&path);
        booted?;

        if !spec.wait_pid {
            return Ok(Job { pid: 0, label });
        }
        for _ in 0..50 {
            if let Ok(out) = launchctl(&["print", &format!("{domain}/{label}")]) {
                let pid = out.lines().find_map(|l| l.trim().strip_prefix("pid = ")).and_then(|p| p.trim().parse().ok());
                if let Some(pid) = pid {
                    return Ok(Job { pid, label });
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        bootout(&label);
        Err(std::io::Error::other("launchd job did not report a pid"))
    }
}

pub struct ProcessGroup;

impl ProcessGroup {
    pub fn attach(_child: &Child) -> Self {
        Self
    }

    pub fn kill_tree(&self, child: &mut Child) {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        let below = below(child.id());
        kill_group(child.id());
        let _ = child.kill();
        for pid in below {
            kill_group(pid);
            kill_one(pid);
        }
    }

    pub fn kill_descendants_after_exit(&self, pid: u32) {
        kill_group(pid);
    }
}

/// Every process that descends from `pid`. What Claude leaves in the background leads a group of its own, so the agent's group alone
/// missed it, and it went on with nobody to hear of it (MOE-1475).
fn below(pid: u32) -> Vec<u32> {
    let Ok(out) = Command::new("/bin/ps").args(["-axo", "pid=,ppid="]).output() else { return Vec::new() };
    let text = String::from_utf8_lossy(&out.stdout);
    let all: Vec<(u32, u32)> = text.lines().filter_map(|l| l.trim().split_once(' ')).filter_map(|(pid, of)| Some((pid.parse().ok()?, of.trim().parse().ok()?))).collect();
    let mut found = vec![pid];
    let mut at = 0;
    while let Some(&of) = found.get(at) {
        found.extend(all.iter().filter(|p| p.1 == of && p.0 != of).map(|p| p.0));
        at += 1;
    }
    found.split_off(1)
}

#[allow(unsafe_code)]
fn kill_one(pid: u32) {
    if let Ok(pid) = i32::try_from(pid) {
        // SAFETY: a plain libc call with no pointers.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
}

/// SIGKILL to the agent's own process group (it leads it; never the holder's group).
#[allow(unsafe_code)]
fn kill_group(pid: u32) {
    if let Ok(pid) = i32::try_from(pid) {
        // SAFETY: a plain libc call with no pointers.
        unsafe { libc::killpg(pid, libc::SIGKILL) };
    }
}

pub fn restrict_dir_permissions(dir: &Path) -> std::io::Result<()> {
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

pub fn socket_id(path: &Path) -> Option<SocketId> {
    // The inode alone is not an identity: ext4 hands a freed inode number to the very next file, so an old holder finishing would unlink the
    // fresh holder's socket (seen on Linux, card #490). The birth time (statx) tells the two apart; hashed in with the inode.
    use std::hash::{Hash as _, Hasher as _};
    let m = std::fs::symlink_metadata(path).ok()?;
    let born = m.created().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos());
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (m.dev(), m.ino(), born).hash(&mut h);
    Some(h.finish())
}

pub fn remove_if_same_id(path: &Path, id: SocketId) {
    if socket_id(path) == Some(id) {
        let _ = std::fs::remove_file(path);
    }
}

/// The user's login-shell PATH (fish, zsh, bash…), read once. Apps opened from Finder or the
/// Dock get a minimal PATH, and tools set up only in the user's shell (e.g. `fish_user_paths` with
/// Homebrew's rustup) would be missing for agents and gates.
pub fn login_path() -> &'static str {
    static PATH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        path_of(&shell, &crate::hold::run_dir().join("login-path"), std::time::Duration::from_secs(3))
    })
}

/// What `shell` has in its PATH, or, when it does not say in time, what it had the last time (`kept`): opened while the Mac was busy, Moe went on
/// with no `cargo`, and every task failed (2026-12-26).
fn path_of(shell: &str, kept: &Path, wait: std::time::Duration) -> String {
    let last = || std::fs::read_to_string(kept).unwrap_or_default();
    // fish, zsh and bash all print a quoted "$PATH" joined by ':'.
    let child = Command::new(shell)
        .args(["-l", "-c", "printf %s \"$PATH\""])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return last() };
    let started = std::time::Instant::now();
    // A login shell that hangs (a prompt in its rc) must not hang Moe.
    while child.try_wait().ok().flatten().is_none() {
        if started.elapsed() > wait {
            let _ = child.kill();
            let _ = child.wait();
            let last = last();
            tracing::warn!(%shell, entries = last.split(':').count(), "login shell PATH timed out; using the last one it said");
            return last;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = std::io::Read::read_to_string(&mut o, &mut out);
    }
    let path = out.trim();
    if path.is_empty() {
        return last();
    }
    tracing::info!(%shell, entries = path.split(':').count(), "login shell PATH read");
    if let Err(e) = std::fs::write(kept, path) {
        tracing::debug!(error = %e, "the login shell PATH was not kept");
    }
    path.to_string()
}

/// Apps opened from Finder get a minimal PATH: add the user's login-shell PATH and the usual
/// install places so `cargo`, `npx`, `node`, `agy` and `claude` resolve.
pub fn search_path() -> String {
    let home = home_dir();
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map_or_default(|p| std::env::split_paths(&p).collect());
    dirs.extend(std::env::split_paths(login_path()).filter(|d| d.is_absolute()));
    dirs.extend([
        home.join(".local/bin"),
        home.join(".local/share/mise/shims"),
        home.join(".bun/bin"),
        home.join(".cargo/bin"),
        home.join(".volta/bin"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
        "/usr/bin".into(),
        "/bin".into(),
    ]);
    // mise without shims: newest installed node.
    if let Ok(rd) = std::fs::read_dir(home.join(".local/share/mise/installs/node")) {
        let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path().join("bin")).collect();
        v.sort();
        dirs.extend(v.into_iter().rev());
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    std::env::join_paths(dirs).map_or_default(|p| p.to_string_lossy().into_owned())
}

/// Full path of `bin` on [`search_path`], if it exists.
pub fn which(bin: &str) -> Option<PathBuf> {
    if bin.contains('/') {
        return Some(PathBuf::from(bin)).filter(|p| p.is_file());
    }
    std::env::split_paths(&search_path()).map(|d| d.join(bin)).find(|p| p.is_file())
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn a_shell_that_does_not_answer_in_time_leaves_the_path_it_had_the_last_time() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = moe_tmp::TempPath::dir("moe-login-path");
        let (shell, kept) = (dir.join("shell"), dir.join("login-path"));
        let says = |body: &str| {
            std::fs::write(&shell, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let read = |ms| path_of(shell.to_str().unwrap(), &kept, std::time::Duration::from_millis(ms));
        says("exec sleep 30");
        assert_eq!(read(50), "", "never said: the usual places are added by who asks");
        says("printf %s /opt/x/bin:/usr/bin");
        assert_eq!(read(20_000), "/opt/x/bin:/usr/bin");
        says("exec sleep 30");
        assert_eq!(read(50), "/opt/x/bin:/usr/bin");
        says("exit 1");
        assert_eq!(read(20_000), "/opt/x/bin:/usr/bin");
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn plist_is_one_shot_and_env_is_opt_in() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "a & <b>"]).env("ONLY_CMD", "1");
        let log = Path::new("/tmp/x.log");
        let clean = macos::plist_for(macos::RELAUNCH_LABEL, &cmd, log, false);
        assert!(clean.contains("<string>br.com.zesmoi.moe.relaunch</string>"));
        assert!(clean.contains("a &amp; &lt;b&gt;"));
        assert!(clean.contains("<key>RunAtLoad</key><true/><key>KeepAlive</key><false/>"));
        assert!(clean.contains("<key>ONLY_CMD</key>"));
        assert!(!clean.contains("<key>HOME</key>"), "the clean env must not inherit Moe's environment");
        // The inherited environment is Moe's own: HOME is always set when tests run.
        assert!(macos::plist_for("l", &cmd, log, true).contains("<key>HOME</key>"));
    }

    #[test]
    fn plist_is_written_private_and_sweep_removes_leftovers() {
        use std::os::unix::fs::PermissionsExt;
        let dir = moe_tmp::TempPath::new("moe-plist", "");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.plist");
        macos::write_private(&p, "x").unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        // Overwriting a leftover keeps it private too.
        macos::write_private(&p, "y").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "y");
        std::fs::write(dir.join("keep.txt"), "k").unwrap();
        // A fresh plist is a submit in progress: kept. With a zero age it is a leftover: removed.
        assert_eq!(macos::sweep_plists(&dir, std::time::Duration::from_secs(60)), 0);
        assert!(p.exists());
        assert_eq!(macos::sweep_plists(&dir, std::time::Duration::ZERO), 1);
        assert!(!p.exists() && dir.join("keep.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_missing_service_counts_as_gone() {
        use macos::{classify_print, Lookup};
        assert_eq!(classify_print(Some(113), "", "Could not find service \"x\" in domain for user gui: 501"), Lookup::NotFound);
        assert_eq!(classify_print(Some(1), "", "Could not find service \"x\""), Lookup::NotFound);
        assert!(matches!(classify_print(Some(1), "", "Operation not permitted"), Lookup::Unknown(_)));
        assert!(matches!(classify_print(None, "", ""), Lookup::Unknown(_)), "killed by a signal is unknown, not gone");
        assert!(matches!(classify_print(Some(0), "\tpid = 7\n", ""), Lookup::Found(i) if i.pid == Some(7)));
    }

    #[test]
    fn print_output_gives_pid_and_exit_status() {
        use std::os::unix::process::ExitStatusExt;
        let running = "gui/501/x = {\n\tstate = running\n\tpid = 4242\n\tlast exit code = (never exited)\n}";
        assert_eq!(macos::parse_print(running), macos::PrintInfo { pid: Some(4242), exit_code: None, signal: None });
        let crashed = "gui/501/x = {\n\tstate = not running\n\tlast exit code = 78\n}";
        let info = macos::parse_print(crashed);
        assert_eq!((info.pid, info.exit_code), (None, Some(78)));
        let killed = "{\n\tstate = not running\n\tlast terminated by signal = Killed: 9\n}";
        assert_eq!(macos::parse_print(killed).signal, Some(9));
        // The status keeps the code, so "exit status: 78" and not 0 reaches the user.
        assert_eq!(std::process::ExitStatus::from_raw(78 << 8).code(), Some(78));
    }

    #[test]
    fn launchd_spawn_runs_the_command_with_env_and_log() {
        let dir = moe_tmp::TempPath::new("moe-detach", "");
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("out.log");
        let key = format!("probe-{}", std::process::id());
        let mut cmd = Command::new("sh");
        // `--key KEY` is how the job label is derived; here it lands in $0/$1 of the script.
        cmd.args(["-c", "echo \"$MOE_T\"; sleep 1", "x", "--key", &key]).env("MOE_T", "ok");
        let mut child = spawn_detached(cmd, &log).unwrap();
        assert!(matches!(child, DetachedChild::Launchd(_)), "the launchd path must be taken");
        assert!(child.id() > 0);
        let status = child.wait().unwrap();
        assert!(status.success());
        child.cleanup();
        assert!(launchctl_print_fails(&key), "a finished holder's job must be booted out");
        assert_eq!(std::fs::read_to_string(&log).unwrap().trim(), "ok");
        let _ = launchctl_remove(&key);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "manual: needs target/debug/moe; prints the holder pid for lsappinfo inspection"]
    fn real_holder_through_launchd_reattaches() {
        let moe = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/moe");
        let key = format!("probe-real-{}", std::process::id());
        let mut cmd = Command::new(moe);
        cmd.args(["hold", "--key", &key, "--cwd", "/tmp", "--", "cat"]);
        let log = std::env::temp_dir().join("moe-probe-hold.log");
        let child = spawn_detached(cmd, &log).unwrap();
        assert!(matches!(child, DetachedChild::Launchd(_)));
        let sock = crate::hold::sock_path(&key);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !crate::hold::alive_at(&sock) {
            assert!(std::time::Instant::now() < end, "holder socket did not come up");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        println!("HOLDER_PID={}", child.id());
        std::thread::sleep(std::time::Duration::from_secs(10));
        // Reattach (what a restarted Moe does) while the spawning process-tree is unchanged.
        let (_c, _rx) = crate::Client::attach(&sock, 0).expect("reattach");
        println!("REATTACHED");
        crate::hold::kill_at(&sock);
        let _ = launchctl_remove(&key);
    }

    fn launchctl_print_fails(key: &str) -> bool {
        let uid = macos::uid();
        !Command::new("/bin/launchctl").args(["print", &format!("gui/{uid}/br.com.zesmoi.moe.hold.{key}")]).output().unwrap().status.success()
    }

    fn launchctl_remove(key: &str) -> std::io::Result<std::process::ExitStatus> {
        let uid = macos::uid();
        Command::new("/bin/launchctl").args(["bootout", &format!("gui/{uid}/br.com.zesmoi.moe.hold.{key}")]).status()
    }
}

// shortcut: this is the ONE unix process-group runner. The app, plugins and bench use it (or `ProcessGroup` /
// `configure_child`) instead of shelling out to /bin/kill or killing only the direct child. Windows keeps its job objects.

/// Runs `command` in its own process group with piped output and a timeout; on timeout the whole group is killed.
pub fn run_in_process_group(command: Command, label: &str, timeout: Duration) -> Result<(ExitStatus, String, String), String> {
    run_in_process_group_with_input(command, label, timeout, None)
}

pub fn run_in_process_group_with_input(command: Command, label: &str, timeout: Duration, input: Option<String>) -> Result<(ExitStatus, String, String), String> {
    run_in_process_group_observed(command, label, timeout, input, &|_| {})
}

/// How long the output of a finished command is waited for while a grandchild keeps the pipe open.
const OPEN_PIPE_GRACE: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 30 });

/// As `run_in_process_group_with_input`; `on_timeout` gets the group leader's pid right before the group is killed
/// (the last chance to see what the tree was doing: Moe names the stuck command in its notice).
pub fn run_in_process_group_observed(mut command: Command, label: &str, timeout: Duration, input: Option<String>, on_timeout: &dyn Fn(u32)) -> Result<(ExitStatus, String, String), String> {
    let mut child = command
        .process_group(0)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{label} did not start: {e}"))?;
    feed_stdin(child.stdin.take(), input);
    let (out, err) = (Drain::start(child.stdout.take().map(|r| Box::new(r) as _)), Drain::start(child.stderr.take().map(|r| Box::new(r) as _)));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) if Instant::now() >= deadline => {
                on_timeout(child.id());
                kill_group(child.id());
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
    let grace = if status.is_err() { Duration::from_secs(2) } else { OPEN_PIPE_GRACE };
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

fn feed_stdin(stdin: Option<std::process::ChildStdin>, input: Option<String>) {
    use std::io::Write as _;

    if let (Some(mut stdin), Some(input)) = (stdin, input) {
        std::thread::Builder::new().name("moe-feed-stdin".into()).spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        }).expect("thread spawn");
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    #[test]
    fn output_read_before_the_grace_ends_is_kept_when_a_grandchild_holds_the_pipe() {
        let command = { let mut c = Command::new("/bin/sh"); c.args(["-c", "echo hi; (sleep 30 >&1 &); exit 3"]); c };
        let started = Instant::now();
        let (status, out, _) = run_in_process_group(command, "leaky", Duration::from_secs(60)).unwrap();
        assert_eq!(status.code(), Some(3));
        assert_eq!(out, "hi\n");
        assert!(started.elapsed() < Duration::from_secs(20), "must return after the grace, not wait for the grandchild");
    }
}
