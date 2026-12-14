//! Whether gates and workers use sccache, and the watchdog for a server that serialised itself (card #637, ADR 0089).
//!
//! On 2026-12-14 an sccache server that had run for 8 h with a full cache executed one compilation at a time (one
//! rustc child, every client at 0% CPU) and every gate timed out. `--stop-server` fixed it at once. Separately, the
//! user had turned sccache off in `~/.cargo/config.toml` and Moe injected `RUSTC_WRAPPER` anyway.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::worktree::worktree_scripts;

/// A client waits this long before it counts as waiting.
pub const WAITING_AFTER: Duration = Duration::from_secs(60);
/// More than this many waiting clients, against a single active compilation, is a serialised server.
pub const WAITING_LIMIT: usize = 4;
/// A `sccache rustc -vV` probe (cargo's target-info probe) alive this long is hung: the server answers
/// `--show-stats` yet never serves it, whatever else it runs.
pub const PROBE_HUNG_AFTER: Duration = Duration::from_secs(30);

/// Whether sccache is on for work in `dir`. Precedence, first match wins:
/// 1. `sccache = true|false` in the `.moe/worktree.toml` of `dir` (the project's own word beats the global one);
/// 2. a `RUSTC_WRAPPER` in Moe's environment (empty means off);
/// 3. the nearest cargo config (`.cargo/config.toml` from `dir` upwards, then `$CARGO_HOME`) that defines
///    `build.rustc-wrapper` (an empty string means off);
/// 4. some cargo config exists but none defines a wrapper: the user has set cargo up and left sccache out → off;
/// 5. no cargo config at all: on, as before this card.
pub fn enabled(dir: &Path) -> bool {
    let toggle = worktree_scripts(dir).and_then(|s| s.sccache);
    let env = std::env::var("RUSTC_WRAPPER").ok();
    decide(toggle, env.as_deref(), &cargo_configs(dir, cargo_home().as_deref()))
}

/// The pure rule behind [`enabled`]; `configs` is the text of each cargo config found, nearest first.
pub fn decide(toggle: Option<bool>, env_wrapper: Option<&str>, configs: &[String]) -> bool {
    if let Some(t) = toggle {
        return t;
    }
    if let Some(w) = env_wrapper {
        return !w.trim().is_empty();
    }
    let parsed: Vec<toml::Table> = configs.iter().filter_map(|c| c.parse::<toml::Table>().ok()).collect();
    for table in &parsed {
        if let Some(w) = table.get("build").and_then(|b| b.get("rustc-wrapper")) {
            // A string, or (for `rustc-wrapper = ["x"]`) a list: only an empty string switches it off.
            return !w.as_str().is_some_and(|s| s.trim().is_empty());
        }
    }
    parsed.is_empty()
}

fn cargo_home() -> Option<PathBuf> {
    std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cargo")))
}

/// The cargo configs that apply to `dir`, nearest first: `.cargo/config.toml` (or the legacy `config`) of `dir` and
/// every ancestor, then the one in `cargo_home`. Files that cannot be read are skipped.
pub fn cargo_configs(dir: &Path, cargo_home: Option<&Path>) -> Vec<String> {
    let read = |d: &Path| ["config.toml", "config"].iter().find_map(|n| std::fs::read_to_string(d.join(n)).ok());
    let mut out: Vec<String> = dir.ancestors().filter_map(|a| read(&a.join(".cargo"))).collect();
    if let Some(home) = cargo_home
        && !dir.ancestors().any(|a| a.join(".cargo") == home)
        && let Some(text) = read(home)
    {
        out.push(text);
    }
    out
}

/// One process of the table the watchdog reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    /// Seconds since the Unix epoch.
    pub started: u64,
    /// The command line, arguments joined by spaces.
    pub cmd: String,
}

fn base_of(token: &str) -> &str {
    token.rsplit('/').next().unwrap_or(token)
}

/// What the table says about the server: how many compilations it runs and how many clients have waited a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Load {
    pub active: usize,
    pub waiting: usize,
    /// Clients of a `rustc -vV` / `-V` probe older than `PROBE_HUNG_AFTER`.
    pub hung_probes: usize,
}

/// Counts, for the one sccache server in `table`, its rustc children (active compilations) and the clients
/// (`sccache rustc …`) started at least `WAITING_AFTER` before `now`. None unless there is exactly one server
/// (a process named `sccache` with no arguments).
pub fn load(table: &[Proc], now: u64) -> Option<Load> {
    let mut servers = table.iter().filter(|p| p.cmd.split_whitespace().count() == 1 && base_of(p.cmd.trim()) == "sccache");
    let server = servers.next()?;
    if servers.next().is_some() {
        return None;
    }
    let active = table.iter().filter(|p| p.parent == server.pid && p.cmd.split_whitespace().next().is_some_and(|c| base_of(c).starts_with("rustc"))).count();
    let waiting = table
        .iter()
        .filter(|p| {
            let mut t = p.cmd.split_whitespace();
            t.next().is_some_and(|c| base_of(c) == "sccache") && t.next().is_some_and(|a| !a.starts_with("--")) && now.saturating_sub(p.started) >= WAITING_AFTER.as_secs()
        })
        .count();
    let hung_probes = table
        .iter()
        .filter(|p| {
            let t: Vec<&str> = p.cmd.split_whitespace().collect();
            t.len() >= 3 && base_of(t[0]) == "sccache" && base_of(t[1]).starts_with("rustc") && t[2..].iter().any(|a| *a == "-vV" || *a == "-V") && now.saturating_sub(p.started) >= PROBE_HUNG_AFTER.as_secs()
        })
        .count();
    Some(Load { active, waiting, hung_probes })
}

/// The rule: a hung `rustc -vV` probe, or exactly one active compilation with more than `WAITING_LIMIT` clients
/// waiting past a minute.
pub fn is_serialised(l: Load) -> bool {
    l.hung_probes > 0 || (l.active == 1 && l.waiting > WAITING_LIMIT)
}

/// What the watchdog did, for the caller's log and for the tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Watch {
    /// The server does not answer (or is not running): nothing to judge.
    NoServer,
    Healthy(Load),
    Stopped(Load),
    /// The server looked serialised but `--stop-server` failed.
    StopFailed(Load, String),
}

fn run(bin: &Path, arg: &str) -> Result<String, String> {
    let mut c = std::process::Command::new(bin);
    c.arg(arg);
    // `--show-stats` would start a server if none runs; that is harmless (it is the one the gate would start).
    let (status, out, err) = super::worktree::run_process(c, "sccache watchdog", Duration::from_secs(15))?;
    if status.success() { Ok(out) } else { Err(err.trim().to_string()) }
}

/// Before a gate: when the server answers `--show-stats` and `table` shows it serialised, stops it (a fresh one
/// starts by itself on the next compile). Every stop is logged.
pub fn watch_with(bin: &Path, table: impl FnOnce() -> Vec<Proc>, now: u64) -> Watch {
    if run(bin, "--show-stats").is_err() {
        return Watch::NoServer;
    }
    let Some(l) = load(&table(), now) else { return Watch::NoServer };
    if !is_serialised(l) {
        return Watch::Healthy(l);
    }
    match run(bin, "--stop-server") {
        Ok(_) => {
            tracing::warn!(active = l.active, waiting = l.waiting, hung_probes = l.hung_probes, "sccache server ran one compilation with clients waiting over a minute, or a hung rustc -vV probe: stopped it (card #637)");
            Watch::Stopped(l)
        }
        Err(e) => {
            tracing::warn!(active = l.active, waiting = l.waiting, hung_probes = l.hung_probes, error = %e, "sccache server looks serialised but --stop-server failed (card #637)");
            Watch::StopFailed(l, e)
        }
    }
}

/// The real process table and clock.
pub fn watch(bin: &Path) -> Watch {
    watch_with(bin, process_table, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

fn process_table() -> Vec<Proc> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    let mut sys = sysinfo::System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new().with_cmd(UpdateKind::Always));
    sys.processes()
        .values()
        .map(|p| Proc {
            pid: p.pid().as_u32(),
            parent: p.parent().map_or(0, sysinfo::Pid::as_u32),
            started: p.start_time(),
            cmd: p.cmd().iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" "),
        })
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, started: u64, cmd: &str) -> Proc {
        Proc { pid, parent, started, cmd: cmd.into() }
    }

    /// A server (pid 100) with `active` rustc children and `clients` clients started at `started`.
    fn table(active: u32, clients: u32, started: u64) -> Vec<Proc> {
        let mut t = vec![p(100, 1, 0, "/opt/homebrew/bin/sccache")];
        t.extend((0..active).map(|i| p(200 + i, 100, started, "rustc --crate-name x")));
        t.extend((0..clients).map(|i| p(300 + i, 50, started, "/opt/homebrew/bin/sccache rustc --crate-name y")));
        t
    }

    #[test]
    fn no_config_at_all_keeps_sccache_on_as_before() {
        assert!(decide(None, None, &[]));
        let d = moe_tmp::TempPath::new("moe-sccache-none", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // A real folder with no cargo config and no worktree.toml, and an empty CARGO_HOME.
        assert!(cargo_configs(&d, Some(&d.join("nope"))).iter().all(|c| !c.contains("rustc-wrapper")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_cargo_config_without_a_wrapper_turns_it_off_and_one_with_a_wrapper_keeps_it_on() {
        let off = "[build]\n# rustc-wrapper = \"sccache\"\n[target.x86_64-unknown-linux-gnu]\nlinker = \"clang\"\n".to_string();
        let on = "[build]\nrustc-wrapper = \"sccache\"\n".to_string();
        assert!(!decide(None, None, std::slice::from_ref(&off)));
        assert!(decide(None, None, std::slice::from_ref(&on)));
        assert!(!decide(None, None, &["[build]\nrustc-wrapper = \"\"\n".into()]), "an empty wrapper is off");
        // The nearest config wins: a project that sets a wrapper beats a global one without; the other way round turns it off.
        assert!(decide(None, None, &[on.clone(), off.clone()]));
        assert!(!decide(None, None, &["[build]\nrustc-wrapper = \"\"\n".into(), on]));
        // An unparsable file counts as no file.
        assert!(decide(None, None, &["= not toml".into()]));
    }

    #[test]
    fn the_project_toggle_beats_the_global_config_and_the_env() {
        let on = "[build]\nrustc-wrapper = \"sccache\"\n".to_string();
        assert!(!decide(Some(false), Some("sccache"), &[on]), "sccache = false beats a global wrapper");
        assert!(decide(Some(true), None, &["[build]\n".into()]), "sccache = true beats an absent wrapper");
        assert!(decide(None, Some("sccache"), &["[build]\n".into()]));
        assert!(!decide(None, Some(""), &[]));
    }

    #[test]
    fn enabled_reads_the_toggle_from_the_worktree_toml_and_configs_from_the_folder() {
        let d = moe_tmp::TempPath::new("moe-sccache-enabled", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        std::fs::write(d.join(".moe/worktree.toml"), "sccache = false\n").unwrap();
        assert!(!enabled(&d));
        std::fs::remove_file(d.join(".moe/worktree.toml")).unwrap();
        std::fs::create_dir_all(d.join(".cargo")).unwrap();
        std::fs::write(d.join(".cargo/config.toml"), "[build]\njobs = 4\n").unwrap();
        assert_eq!(cargo_configs(&d, None).len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn load_counts_active_rustc_children_and_clients_waiting_over_a_minute() {
        assert_eq!(load(&table(1, 6, 1_000), 1_100), Some(Load { active: 1, waiting: 6, hung_probes: 0 }));
        // Clients younger than a minute are not waiting yet.
        assert_eq!(load(&table(1, 6, 1_000), 1_030), Some(Load { active: 1, waiting: 0, hung_probes: 0 }));
        // No server, or two, is not judged.
        assert_eq!(load(&[p(1, 0, 0, "launchd")], 10), None);
        let mut two = table(1, 0, 0);
        two.push(p(101, 1, 0, "sccache"));
        assert_eq!(load(&two, 10), None);
    }

    #[test]
    fn only_one_active_compilation_with_more_than_the_limit_waiting_is_serialised() {
        assert!(is_serialised(Load { active: 1, waiting: WAITING_LIMIT + 1, hung_probes: 0 }));
        assert!(!is_serialised(Load { active: 1, waiting: WAITING_LIMIT, hung_probes: 0 }));
        assert!(!is_serialised(Load { active: 2, waiting: 20, hung_probes: 0 }), "a server running two is working");
        assert!(!is_serialised(Load { active: 0, waiting: 20, hung_probes: 0 }));
        assert!(is_serialised(Load { active: 0, waiting: 1, hung_probes: 1 }), "a hung probe alone is enough");
    }

    /// A fake sccache: `--show-stats` answers (unless `down`), `--stop-server` leaves a marker with a line per call.
    fn fake(dir: &Path, down: bool) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("sccache");
        let stats = if down { "exit 1" } else { "echo 'Compile requests 3'" };
        let script = format!("#!/bin/sh\ncase \"$1\" in\n  --show-stats) {stats} ;;\n  --stop-server) echo stopped >> \"{}/stops\" ;;\nesac\n", dir.display());
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        bin
    }

    fn stops(dir: &Path) -> usize {
        std::fs::read_to_string(dir.join("stops")).map_or(0, |s| s.lines().count())
    }

    #[test]
    fn the_watchdog_stops_a_serialised_server_once_and_leaves_a_healthy_or_absent_one_alone() {
        let d = moe_tmp::TempPath::new("moe-sccache-watch", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let bin = fake(&d, false);

        assert_eq!(watch_with(&bin, || table(1, 6, 1_000), 1_100), Watch::Stopped(Load { active: 1, waiting: 6, hung_probes: 0 }));
        assert_eq!(stops(&d), 1);
        // A server running two compilations, or with few clients waiting, is not touched.
        assert!(matches!(watch_with(&bin, || table(2, 6, 1_000), 1_100), Watch::Healthy(_)));
        assert!(matches!(watch_with(&bin, || table(1, 2, 1_000), 1_100), Watch::Healthy(_)));
        // Clients that have not waited a minute yet.
        assert!(matches!(watch_with(&bin, || table(1, 6, 1_000), 1_020), Watch::Healthy(_)));
        assert_eq!(stops(&d), 1, "only the serialised one was stopped");

        // A `sccache rustc -vV` probe hung over 30 s with no rustc child at all: the server answers but is stuck.
        let probe = |age_start: u64| {
            let mut t = vec![p(100, 1, 0, "/opt/homebrew/bin/sccache"), p(400, 50, age_start, "/opt/homebrew/bin/sccache rustc -vV")];
            t.push(p(401, 50, age_start, "/opt/homebrew/bin/sccache /x/rustc -V"));
            t
        };
        assert_eq!(watch_with(&bin, || probe(1_000), 1_040), Watch::Stopped(Load { active: 0, waiting: 0, hung_probes: 2 }));
        assert_eq!(stops(&d), 2);
        assert!(matches!(watch_with(&bin, || probe(1_000), 1_020), Watch::Healthy(_)), "a probe younger than 30 s is fine");
        assert_eq!(stops(&d), 2);

        // A server that does not answer --show-stats is not judged, whatever the table says.
        let down = d.join("down");
        std::fs::create_dir_all(&down).unwrap();
        let bin = fake(&down, true);
        assert_eq!(watch_with(&bin, || table(1, 6, 1_000), 1_100), Watch::NoServer);
        assert_eq!(stops(&down), 0);
        let _ = std::fs::remove_dir_all(&d);
    }
}
