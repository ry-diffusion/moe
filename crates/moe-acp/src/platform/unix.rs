use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

pub use std::os::unix::net::{UnixListener, UnixStream};

use super::home_dir;

pub type SocketId = u64;

pub fn run_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Application Support/Moe/run")
    }
    #[cfg(not(target_os = "macos"))]
    {
        dirs::data_dir().unwrap_or_else(|| home_dir().join(".local/share")).join("moe/run")
    }
}

pub fn logs_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Logs/Moe")
    }
    #[cfg(not(target_os = "macos"))]
    {
        dirs::state_dir().or_else(dirs::data_dir).unwrap_or_else(|| home_dir().join(".local/state")).join("moe/logs")
    }
}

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
}

impl DetachedChild {
    pub fn id(&self) -> u32 {
        match self {
            Self::Std(c) => c.id(),
            #[cfg(target_os = "macos")]
            Self::Launchd(j) => j.pid,
        }
    }

    pub fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        match self {
            Self::Std(c) => c.try_wait(),
            #[cfg(target_os = "macos")]
            Self::Launchd(j) => Ok(j.exited().then(|| std::os::unix::process::ExitStatusExt::from_raw(0))),
        }
    }

    pub fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        match self {
            Self::Std(c) => c.wait(),
            #[cfg(target_os = "macos")]
            Self::Launchd(j) => {
                while !j.exited() {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
                Ok(std::os::unix::process::ExitStatusExt::from_raw(0))
            }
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
    let log = std::fs::OpenOptions::new().create(true).append(true).open(log)?;
    cmd.stdin(std::process::Stdio::null()).stdout(log.try_clone()?).stderr(log);
    cmd.process_group(0);
    cmd.spawn().map(DetachedChild::Std)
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
    }

    impl Job {
        #[allow(unsafe_code)]
        pub fn exited(&self) -> bool {
            // SAFETY: signal 0 only probes for existence.
            let r = unsafe { libc::kill(self.pid as libc::pid_t, 0) };
            r != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        }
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
        let dir = super::run_dir().join("launchd");
        std::fs::create_dir_all(&dir)?;
        super::restrict_dir_permissions(&dir)?;
        let path = dir.join(format!("{label}.plist"));
        std::fs::write(&path, plist)?;
        let booted = launchctl(&["bootstrap", &domain, &path.to_string_lossy()]);
        let _ = std::fs::remove_file(&path);
        booted?;

        if !spec.wait_pid {
            return Ok(Job { pid: 0 });
        }
        for _ in 0..50 {
            if let Ok(out) = launchctl(&["print", &format!("{domain}/{label}")]) {
                let pid = out.lines().find_map(|l| l.trim().strip_prefix("pid = ")).and_then(|p| p.trim().parse().ok());
                if let Some(pid) = pid {
                    return Ok(Job { pid });
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = launchctl(&["bootout", &format!("{domain}/{label}")]);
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
        kill_group(child.id());
        let _ = child.kill();
    }

    pub fn kill_descendants_after_exit(&self, pid: u32) {
        kill_group(pid);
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
    std::fs::symlink_metadata(path).ok().map(|m| m.ino())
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
        // fish, zsh and bash all print a quoted "$PATH" joined by ':'.
        let child = Command::new(&shell)
            .args(["-l", "-c", "printf %s \"$PATH\""])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn();
        let Ok(mut child) = child else { return String::new() };
        let started = std::time::Instant::now();
        // A login shell that hangs (a prompt in its rc) must not hang Moe.
        while child.try_wait().ok().flatten().is_none() {
            if started.elapsed() > std::time::Duration::from_secs(3) {
                let _ = child.kill();
                tracing::warn!(%shell, "login shell PATH timed out; using the built-in list");
                return String::new();
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut out = String::new();
        if let Some(mut o) = child.stdout.take() {
            let _ = std::io::Read::read_to_string(&mut o, &mut out);
        }
        tracing::info!(%shell, entries = out.split(':').count(), "login shell PATH read");
        out.trim().to_string()
    })
}

/// Apps opened from Finder get a minimal PATH: add the user's login-shell PATH and the usual
/// install places so `cargo`, `npx`, `node`, `agy` and `claude` resolve.
pub fn search_path() -> String {
    let home = home_dir();
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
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
    std::env::join_paths(dirs).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Full path of `bin` on [`search_path`], if it exists.
pub fn which(bin: &str) -> Option<PathBuf> {
    if bin.contains('/') {
        return Some(PathBuf::from(bin)).filter(|p| p.is_file());
    }
    std::env::split_paths(&search_path()).map(|d| d.join(bin)).find(|p| p.is_file())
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
    fn launchd_spawn_runs_the_command_with_env_and_log() {
        let dir = std::env::temp_dir().join(format!("moe-detach-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("out.log");
        let key = format!("probe-{}", std::process::id());
        let mut cmd = Command::new("sh");
        // `--key KEY` is how the job label is derived; here it lands in $0/$1 of the script.
        cmd.args(["-c", "echo \"$MOE_T\"; sleep 1", "x", "--key", &key]).env("MOE_T", "ok");
        let mut child = spawn_detached(cmd, &log).unwrap();
        assert!(matches!(child, DetachedChild::Launchd(_)), "the launchd path must be taken");
        assert!(child.id() > 0);
        child.wait().unwrap();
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

    fn launchctl_remove(key: &str) -> std::io::Result<std::process::ExitStatus> {
        let uid = macos::uid();
        Command::new("/bin/launchctl").args(["bootout", &format!("gui/{uid}/br.com.zesmoi.moe.hold.{key}")]).status()
    }
}
