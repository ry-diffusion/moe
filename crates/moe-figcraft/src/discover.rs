//! Finds a running FigCraft: `<control dir>/PORT.pid` of a live process plus `PORT.token`.

use std::fmt;
use std::path::{Path, PathBuf};

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::platform::{launch, pid_alive};

/// FigCraft's own secret, read from its file at connect time. Never printed, logged or stored.
#[derive(Clone)]
pub struct Token(String);

impl Token {
    pub fn new(s: String) -> Self {
        Token(s)
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

#[derive(Clone, Debug)]
pub struct Found {
    pub port: u16,
    pub token: Token,
}

/// `FIGCRAFT_CONTROL_DIR`, else FigCraft's settings folder (macOS ~/Library/Application Support/FigCraft).
pub fn control_dir() -> Option<PathBuf> {
    std::env::var_os("FIGCRAFT_CONTROL_DIR").map(PathBuf::from).or_else(|| dirs::config_dir().map(|d| d.join("FigCraft").join("control")))
}

/// Every live app in `dir`, lowest port first.
pub fn discover(dir: &Path) -> Vec<Found> {
    discover_with(dir, pid_alive)
}

fn discover_with(dir: &Path, alive: impl Fn(u32) -> bool) -> Vec<Found> {
    let mut out: Vec<Found> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let port: u16 = name.strip_suffix(".token")?.parse().ok()?;
            let pid: u32 = std::fs::read_to_string(dir.join(format!("{port}.pid"))).ok()?.trim().parse().ok()?;
            if !alive(pid) {
                tracing::debug!(port, pid, "figcraft control file is stale");
                return None;
            }
            let token = std::fs::read_to_string(e.path()).ok()?.trim().to_string();
            (!token.is_empty()).then_some(Found { port, token: Token(token) })
        })
        .collect();
    out.sort_by_key(|f| f.port);
    out
}

/// Pids in `dir`'s `PORT.pid` files, for resource accounting. May be stale: the caller checks
/// them against the process table.
pub fn control_pids(dir: &Path) -> Vec<u32> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".pid"));
    files.filter_map(|e| std::fs::read_to_string(e.path()).ok()?.trim().parse().ok()).collect()
}

static LAUNCHED: AtomicBool = AtomicBool::new(false);

/// Starts FigCraft hidden, once per Moe run, when it is installed, no live app is in the
/// control dir and the first free port in 9230..9240 has nobody listening. `roots` are the
/// folders the app may read and write. Returns whether a launch was attempted.
pub fn start_app(roots: &[PathBuf]) -> bool {
    let Some(dir) = control_dir() else { return false };
    if !discover(&dir).is_empty() || LAUNCHED.swap(true, Ordering::SeqCst) {
        return false;
    }
    let free = |p: &u16| TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, *p)), Duration::from_millis(300)).is_err();
    let Some(port) = (9230..9240).find(free) else { return false };
    let started = launch(&launch_args(port, roots));
    tracing::info!(port, started, "FigCraft launch for the Design tab");
    started
}

fn launch_args(port: u16, roots: &[PathBuf]) -> Vec<String> {
    let mut a = vec!["--control".to_string(), port.to_string()];
    for r in roots {
        for flag in ["--automation-read-root", "--automation-write-root"] {
            a.extend([flag.to_string(), r.to_string_lossy().into_owned()]);
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_args_name_the_port_and_both_roots() {
        let a = launch_args(9231, &[PathBuf::from("/p")]);
        assert_eq!(a, ["--control", "9231", "--automation-read-root", "/p", "--automation-write-root", "/p"]);
    }

    #[test]
    fn finds_only_live_apps_with_a_token() {
        let d = std::env::temp_dir().join(format!("moe-fc-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (port, pid, token) in [(9230, "111", "aaa"), (9231, "222", "bbb"), (9232, "111", ""), (9233, "", "ccc")] {
            std::fs::write(d.join(format!("{port}.pid")), pid).unwrap();
            std::fs::write(d.join(format!("{port}.token")), format!("{token}\n")).unwrap();
        }
        std::fs::write(d.join("agent-control.token"), "zzz").unwrap();
        std::fs::write(d.join("9234.token"), "orphan without pid").unwrap();
        let found = discover_with(&d, |pid| pid == 111);
        assert_eq!(found.iter().map(|f| (f.port, f.token.expose())).collect::<Vec<_>>(), [(9230, "aaa")]);
        assert!(discover_with(&d.join("missing"), |_| true).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
