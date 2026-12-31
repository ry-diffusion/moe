//! The map of the symbols of a project (card MOE-1444, ADR 0210): who uses what, read from the index that Codegraph writes.
//!
//! Codegraph is another project's program. Moe downloads one version of it, which is checked, the first time somebody looks for a symbol, and
//! runs it with its statistics, its updates and its server off. Its index is in the project, in a folder of its own that ignores itself, so
//! the `.codegraph` a person may have there is never touched. An agent asks with the tool `symbols` (MOE-1507).
//! The states are in `docs/state-machines/code-map.md`. Everything here blocks: never on the actor.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use moe_core::blast_radius::Touched;
use moe_proto::{CodeMap, CodeSymbol, MapFailure, MapState, SymbolKind, SymbolUses};
use serde_json::{Value, json};

use crate::changes::git_out;

mod graph;

use graph::Graph;

/// A newer one is a reviewed change to this and to what is below.
const VERSION: &str = "1.6.7";
/// In the project.
const FOLDER: &str = ".codegraph-moe";
const PARTIAL: &str = ".partial";
/// In the folder of a project whose map the person threw away: it does not come back by itself.
const OFF: &str = "off";
/// How long an agent waits for a map that is being made.
const WAIT: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(100);
/// Reading a project for the first time, and reading again what changed of it.
const FIRST_LIMIT: Duration = Duration::from_secs(20 * 60);
const AGAIN_LIMIT: Duration = Duration::from_secs(120);
/// The files are not looked at again for this long, nor for `UNSEEN` where git does not say what changed.
const LOOKED: Duration = Duration::from_secs(2);
/// How long who asks waits for what changed. With the computer busy it was 72 seconds (2026-12-31), and a search takes one.
const PATIENCE: Duration = Duration::from_secs(2);
const UNSEEN: Duration = Duration::from_secs(15);
/// Who uses one symbol that was changed, in an impact radius.
const USERS_MAX: usize = 20;

/// One build of Codegraph.
struct Build {
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

/// The one for this computer; `None`: there is none, or nobody tried it.
const fn build() -> Option<Build> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some(Build { name: "codegraph-darwin-arm64", bytes: 59_998_893, sha256: "76ed0835ec605ee7c3542325c33af358e53f75db9280eae1eea6636f62f7542e" })
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some(Build { name: "codegraph-darwin-x64", bytes: 61_239_860, sha256: "7948dfea4a74d63bfb68c700091de89dbd372e76c47ba9ce56fecb021afa430e" })
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(Build { name: "codegraph-linux-x64", bytes: 65_245_706, sha256: "55910bef8053997c5ffd0224e87d6543a498f0ad7ac320458fb33df662217a16" })
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some(Build { name: "codegraph-linux-arm64", bytes: 64_799_670, sha256: "bc1628a1c1aed58db08976fcbf7f297c9a166b6a112c09ca08c588549c4e4dec" })
    } else {
        None
    }
}

/// Where the program is kept, for every project.
fn root() -> PathBuf {
    crate::settings::data_dir().join("codegraph")
}

fn program() -> PathBuf {
    root().join(VERSION).join("bin/codegraph")
}

/// What goes on for a project that has no map yet.
enum Job {
    /// `reads`: the program is there, and it reads the project.
    Going { reads: bool, cancel: Arc<AtomicBool> },
    Failed(MapFailure),
}

type Jobs = HashMap<PathBuf, Job>;

fn jobs() -> MutexGuard<'static, Jobs> {
    static JOBS: LazyLock<Mutex<Jobs>> = LazyLock::new(Mutex::default);
    JOBS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The map that was read last. Of one project only: another one is read in less than a second.
struct Kept {
    dir: PathBuf,
    graph: Arc<Graph>,
    /// What git said of the files when it was read; `None`: git says nothing of them.
    seen: Option<String>,
    at: Instant,
    old: bool,
    /// How many times a map was read by this process.
    rev: u64,
}

fn kept() -> MutexGuard<'static, Option<Kept>> {
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Asks for the map of `dir`, and does not wait for it. One that is there, or on its way, is left as it is.
pub fn start(dir: &Path) -> io::Result<()> {
    let Some(build) = build() else { return Err(io::Error::other("the map of symbols is not made on this system")) };
    let mut jobs = jobs();
    if matches!(jobs.get(dir), Some(Job::Going { .. })) || graph::whole(&index(dir)) && program().is_file() {
        return Ok(());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let (at, stop) = (dir.to_path_buf(), cancel.clone());
    let make = move || {
        let made = make(&at, &build, &stop);
        // Before the job is over: whoever asks next finds all of it or nothing.
        if made.is_err() {
            let _ = fs::remove_dir_all(at.join(FOLDER));
        }
        let mut jobs = self::jobs();
        match made {
            Err(why) if !stop.load(Ordering::Relaxed) => {
                tracing::warn!(dir = %at.display(), ?why, "the map of symbols was not made");
                jobs.insert(at, Job::Failed(why));
            }
            _ => drop(jobs.remove(&at)),
        }
    };
    std::thread::Builder::new().name("moe-code-map".into()).spawn(make)?;
    jobs.insert(dir.to_path_buf(), Job::Going { reads: false, cancel });
    Ok(())
}

/// Asks for the map of `dir` because somebody needs it and not because they pressed. Not where the person threw it away or where it just
/// failed, nor in a folder that is in no repository: it may be the home of the person.
pub fn want(dir: &Path) {
    let there = graph::whole(&index(dir)) && program().is_file();
    if there || dir.join(FOLDER).join(OFF).exists() || jobs().contains_key(dir) || crate::changes::top(dir).is_none() {
        return;
    }
    if let Err(e) = start(dir) {
        tracing::debug!(dir = %dir.display(), error = %e, "no map of symbols by itself");
    }
}

/// Throws the map of `dir` away, or stops it on its way, and it does not come back by itself. The program goes too once none of `projects` has a map.
pub fn remove(dir: &Path, projects: &[PathBuf]) -> io::Result<()> {
    let waited = Instant::now();
    loop {
        let mut jobs = jobs();
        match jobs.get(dir) {
            Some(Job::Going { cancel, .. }) => cancel.store(true, Ordering::Relaxed),
            _ => {
                jobs.remove(dir);
                break;
            }
        }
        drop(jobs);
        if waited.elapsed() > Duration::from_secs(10) {
            return Err(io::Error::other("it is still stopping"));
        }
        std::thread::sleep(POLL / 2);
    }
    // In the hand until the folder is gone, so that nothing reads it again meanwhile.
    let going = loop {
        let going = going();
        let Some((_, cancel)) = going.get(dir) else { break going };
        cancel.store(true, Ordering::Relaxed);
        drop(going);
        std::thread::sleep(POLL / 4);
    };
    {
        let mut kept = kept();
        *kept = kept.take().filter(|k| k.dir != dir);
    }
    let folder = dir.join(FOLDER);
    gone(fs::remove_dir_all(&folder))?;
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(".gitignore"), "*\n")?;
    fs::write(folder.join(OFF), "")?;
    drop(going);
    if jobs().values().any(|j| matches!(j, Job::Going { .. })) || projects.iter().any(|p| index(p).exists()) {
        return Ok(());
    }
    gone(fs::remove_dir_all(root()))
}

fn gone(done: io::Result<()>) -> io::Result<()> {
    done.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

fn make(dir: &Path, build: &Build, cancel: &AtomicBool) -> Result<(), MapFailure> {
    {
        // One download, however many projects wait for it.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        if !program().is_file() {
            download(build, cancel)?;
        }
    }
    if let Some(Job::Going { reads, .. }) = jobs().get_mut(dir) {
        *reads = true;
    }
    gone(fs::remove_dir_all(dir.join(FOLDER))).map_err(|_| MapFailure::Disk)?;
    let started = Instant::now();
    if !run(dir, &["init", "--yes", "--local-only"], FIRST_LIMIT, cancel) || !graph::whole(&index(dir)) {
        return Err(MapFailure::Reading);
    }
    tracing::info!(dir = %dir.display(), ms = started.elapsed().as_millis() as u64, "the map of symbols was made");
    Ok(())
}

/// Puts the program in its place, whole or not at all.
fn download(build: &Build, cancel: &AtomicBool) -> Result<(), MapFailure> {
    let partial = root().join(PARTIAL);
    let disk = |e: io::Error| {
        tracing::warn!(error = %e, "the program of the map of symbols was not put in its place");
        MapFailure::Disk
    };
    gone(fs::remove_dir_all(&partial)).map_err(disk)?;
    fs::create_dir_all(&partial).map_err(disk)?;
    let done = (|| {
        let (archive, url) = (partial.join("archive"), format!("https://github.com/colbymchenry/codegraph/releases/download/v{VERSION}/{}.tar.gz", build.name));
        let mut curl = Command::new("/usr/bin/curl");
        // `-q` first, or `~/.curlrc` is read.
        curl.args(["-q", "--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--connect-timeout", "20", "--speed-limit", "1000", "--speed-time", "60"]);
        curl.args(["--max-filesize", &build.bytes.to_string(), "--output"]).arg(&archive).args(["--", &url]);
        if !ends_well(curl, FIRST_LIMIT, cancel) {
            return Err(MapFailure::Download);
        }
        let got = moe_db::objects::sha256_hex(&fs::read(&archive).map_err(disk)?);
        if got != build.sha256 {
            tracing::error!(%got, "the program of the map of symbols is not the one that was expected");
            return Err(MapFailure::Changed);
        }
        let mut tar = Command::new("/usr/bin/tar");
        tar.arg("-xzf").arg(&archive).arg("-C").arg(&partial);
        if !ends_well(tar, FIRST_LIMIT, cancel) {
            return Err(MapFailure::Disk);
        }
        gone(fs::remove_dir_all(root().join(VERSION))).map_err(disk)?;
        fs::rename(partial.join(build.name), root().join(VERSION)).map_err(disk)
    })();
    let _ = fs::remove_dir_all(&partial);
    done?;
    // One version is kept.
    for other in fs::read_dir(root()).into_iter().flatten().flatten().filter(|o| o.file_name() != VERSION) {
        let _ = fs::remove_dir_all(other.path());
    }
    if program().is_file() { Ok(()) } else { Err(MapFailure::Changed) }
}

/// Runs Codegraph in `dir`, with nothing of what this process has in its environment but the way to git.
fn run(dir: &Path, args: &[&str], limit: Duration, cancel: &AtomicBool) -> bool {
    let mut cmd = Command::new(program());
    cmd.args(args).current_dir(dir).env_clear();
    cmd.envs(["HOME", "TMPDIR", "LANG"].into_iter().filter_map(|k| std::env::var_os(k).map(|v| (k, v)))).env("PATH", moe_acp::search_path());
    cmd.envs([("CODEGRAPH_TELEMETRY", "0"), ("DO_NOT_TRACK", "1"), ("CODEGRAPH_NO_DAEMON", "1"), ("CODEGRAPH_NO_UPDATE_CHECK", "1"), ("CODEGRAPH_DIR", FOLDER)]);
    ends_well(cmd, limit, cancel)
}

fn ends_well(mut cmd: Command, limit: Duration, cancel: &AtomicBool) -> bool {
    let started = Instant::now();
    let child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child.inspect_err(|e| tracing::warn!(error = %e, program = ?cmd.get_program(), "it did not start")) else { return false };
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    tracing::warn!(%status, program = ?cmd.get_program(), "it did not end well");
                }
                return status.success();
            }
            Ok(None) if started.elapsed() < limit && !cancel.load(Ordering::Relaxed) => std::thread::sleep(POLL / 4),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn index(dir: &Path) -> PathBuf {
    dir.join(FOLDER).join("codegraph.db")
}

/// What git says of the files of `dir`: two times the same, nothing was changed between them. `None`: it is not in a repository.
fn seen(dir: &Path) -> Option<String> {
    let top = crate::changes::top(dir)?;
    let mut said = git_out(dir, &["rev-parse", "HEAD"]);
    for entry in git_out(dir, &["status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all", "--", "."]).split_terminator('\0') {
        let meta = entry.get(3..).and_then(|path| fs::metadata(top.join(path)).ok());
        said.push_str(&format!("{entry} {:?}\n", meta.map(|m| (m.len(), m.modified().ok()))));
    }
    Some(said)
}

/// The map of `dir`, and whether it may be behind its files. `None`: there is no map. What changed is read in a thread of its own, and who
/// asks waits `patience` for it, from its start: the map from before is better than a minute with nothing.
fn fresh(dir: &Path, patience: Duration) -> Option<(Arc<Graph>, bool, u64)> {
    if !index(dir).is_file() || !program().is_file() {
        return None;
    }
    if !going().contains_key(dir) {
        if let Some(k) = kept().as_ref().filter(|k| k.dir == dir && k.at.elapsed() < if k.seen.is_some() { LOOKED } else { UNSEEN }) {
            return Some((k.graph.clone(), k.old, k.rev));
        }
        let seen = seen(dir);
        if let Some(k) = kept().as_mut().filter(|k| k.dir == dir && seen.is_some() && k.seen == seen) {
            k.at = Instant::now();
            return Some((k.graph.clone(), k.old, k.rev));
        }
        if !graph::whole(&index(dir)) {
            return None;
        }
        again(dir, seen);
    }
    loop {
        // In this order: what was read is kept before it is over.
        let since = going().get(dir).map(|g| g.0);
        let there = kept().as_ref().filter(|k| k.dir == dir).map(|k| (k.graph.clone(), k.old || since.is_some(), k.rev));
        match (since, there) {
            (None, Some(there)) => return Some(there),
            // Another project took its place in memory meanwhile.
            (None, None) => return Graph::read(&index(dir)).ok().map(|g| (Arc::new(g), true, 0)),
            (Some(since), Some(there)) if since.elapsed() >= patience => return Some(there),
            _ => std::thread::sleep(POLL / 4),
        }
    }
}

/// The projects that are read again now: since when, and how to stop it.
type Going = HashMap<PathBuf, (Instant, Arc<AtomicBool>)>;

/// Never taken with [`kept`] in the hand.
fn going() -> MutexGuard<'static, Going> {
    static GOING: LazyLock<Mutex<Going>> = LazyLock::new(Mutex::default);
    GOING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A project that is read again is so until this goes, however it ends.
struct Reads(PathBuf);

impl Drop for Reads {
    fn drop(&mut self) {
        going().remove(&self.0);
    }
}

/// Reads what changed of `dir`. Codegraph never runs twice in one project.
fn again(dir: &Path, seen: Option<String>) {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut going = going();
        if going.contains_key(dir) {
            return;
        }
        going.insert(dir.to_path_buf(), (Instant::now(), cancel.clone()));
    }
    let reads = Reads(dir.to_path_buf());
    let read = move || {
        let (dir, started) = (&reads.0, Instant::now());
        // After a start of Moe there is none in memory: what is written is there for who does not wait.
        if !kept().as_ref().is_some_and(|k| k.dir == *dir) {
            keep(dir, None, true);
        }
        let old = !run(dir, &["sync", "-q"], AGAIN_LIMIT, &cancel);
        keep(dir, seen, old);
        tracing::debug!(dir = %dir.display(), old, ms = started.elapsed().as_millis() as u64, "the map of symbols was read again");
    };
    if let Err(e) = std::thread::Builder::new().name("moe-code-map".into()).spawn(read) {
        tracing::warn!(error = %e, "the map of symbols was not read again");
    }
}

fn keep(dir: &Path, seen: Option<String>, old: bool) {
    static READ: AtomicU64 = AtomicU64::new(0);
    let at = Instant::now();
    match Graph::read(&index(dir)) {
        Ok(graph) => {
            let rev = READ.fetch_add(1, Ordering::Relaxed) + 1;
            *kept() = Some(Kept { dir: dir.to_path_buf(), graph: Arc::new(graph), seen, at, old, rev });
        }
        Err(e) => {
            tracing::warn!(dir = %dir.display(), error = %e, "the map of symbols was not read");
            // What was read before is still better than nothing.
            if let Some(k) = kept().as_mut().filter(|k| k.dir == dir) {
                (k.seen, k.at, k.old) = (seen, at, true);
            }
        }
    }
}

/// How the map of `dir` is, with the symbols that have these words.
pub fn read(dir: &Path, query: &str, kind: Option<SymbolKind>) -> CodeMap {
    let only = |state| CodeMap { state, symbols: vec![], more: false, kinds: vec![], rev: 0 };
    let Some(build) = build() else { return only(MapState::Unavailable) };
    match jobs().get(dir) {
        Some(Job::Going { reads: true, .. }) => return only(MapState::Reading),
        Some(Job::Going { .. }) => {
            let done = fs::metadata(root().join(PARTIAL).join("archive")).map_or(0, |m| m.len());
            return only(MapState::Getting { done: done.min(build.bytes), of: build.bytes });
        }
        Some(Job::Failed(why)) => return only(MapState::Failed { why: *why }),
        None => {}
    }
    let Some((graph, old, rev)) = fresh(dir, PATIENCE) else { return only(MapState::Off) };
    let (symbols, more, kinds) = graph.find(query, kind);
    CodeMap { state: MapState::Ready { old }, symbols, more, kinds, rev }
}

/// One symbol, with who uses it and what it uses.
pub fn symbol(dir: &Path, id: &str) -> Option<SymbolUses> {
    fresh(dir, PATIENCE)?.0.uses_of(id, &Tests::of(dir))
}

/// What the tool `symbols` answers: where the symbols with these words are and, with `uses`, who uses the ones of that very name and what they
/// use; with `places`, where the ones of that very name end and every line they are used on. A map that is not there yet is made first. `away`: who asks works in another copy of the project.
pub fn answer(dir: &Path, args: &Value, away: bool) -> Result<String, String> {
    let query = args["query"].as_str().map(str::trim).filter(|q| !q.is_empty()).ok_or("query is required: a name, or a part of it")?;
    let kind = match &args["kind"] {
        Value::Null => None,
        k => Some(serde_json::from_value(k.clone()).map_err(|_| "kind is function, method, struct, class, enum, trait, interface, type or value")?),
    };
    want(dir);
    let began = Instant::now();
    let map = loop {
        let map = read(dir, query, kind);
        break match map.state {
            MapState::Ready { .. } => map,
            MapState::Getting { .. } | MapState::Reading if began.elapsed() < WAIT => {
                std::thread::sleep(POLL * 3);
                continue;
            }
            MapState::Getting { .. } | MapState::Reading => return Err("the map of this project is still being made, for the first time. Use grep now, and ask again later".into()),
            MapState::Off => return Err("this project has no map of its symbols: the person threw it away, or it is not in git. Use grep".into()),
            MapState::Failed { .. } | MapState::Unavailable => return Err("the map of the symbols could not be made on this computer. Use grep".into()),
        };
    };
    let most = args["limit"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(20);
    let own = |s: &CodeSymbol| s.name == query || graph::last(&s.name) == query;
    // Only of the ones that are named: a word is in too many.
    let named = map.symbols.iter().filter(|s| own(s)).take(5).map(|s| s.id.clone());
    let named: Vec<String> = if args["uses"] == true { named.collect() } else { vec![] };
    let end = |u: &moe_proto::SymbolUse, line: u32| {
        let mut it = json!({"name": u.symbol.name, "at": format!("{}:{line}", u.symbol.path)});
        for (key, on) in [("maybe", u.maybe), ("test", u.test)] {
            if on {
                it[key] = true.into();
            }
        }
        it
    };
    let graph = (args["places"] == true).then(|| fresh(dir, PATIENCE)).flatten().map(|f| f.0);
    let one = |s: &CodeSymbol| {
        let mut it = json!({"name": s.name, "kind": s.kind, "at": format!("{}:{}", s.path, s.line), "users": s.users});
        if args["places"] == true && own(s) && let Some((end, places)) = graph.as_ref().and_then(|g| g.places_of(&s.id)) {
            it["end"] = end.into();
            let places = places.iter().map(|(path, line, maybe)| json!({"at": format!("{path}:{line}"), "maybe": maybe}));
            it["places"] = places.collect();
        }
        if let Some(all) = named.contains(&s.id).then(|| symbol(dir, &s.id)).flatten() {
            it["signature"] = json!(all.signature);
            it["about"] = json!(all.about);
            it["used_by"] = all.used_by.iter().map(|u| end(u, u.line)).collect();
            it["uses"] = all.uses.iter().map(|u| end(u, u.symbol.line)).collect();
        }
        it
    };
    let mut said = json!({"symbols": map.symbols.iter().take(most).map(one).collect::<Vec<_>>()});
    if map.more || map.symbols.len() > most {
        said["more"] = true.into();
    }
    if matches!(map.state, MapState::Ready { old: true }) {
        said["note"] = "the map of the code is being brought up to date: what changed a moment ago may be missing from it, or some lines away. grep has it".into();
    }
    if away {
        said["note"] = "from the project's own checkout: what you changed in your copy is not in it".into();
    }
    Ok(said.to_string())
}

/// What a diff changes of the map, by file, with who uses each. `None`: `project` has no map. `left`: the revision the diff starts from,
/// when it is not of the project's own checkout, which is what the map was made from.
pub fn touched(project: &Path, diff: &str, left: Option<&str>) -> Option<HashMap<String, Vec<Touched>>> {
    use moe_core::blast_radius::{changed_lines, extract_diff_symbols};
    if jobs().contains_key(project) {
        return None;
    }
    // Another repository inside of the project: its files are not in the map under the names the diff has.
    if left.is_some_and(|rev| git_out(project, &["cat-file", "-t", rev]).trim() != "commit") {
        return None;
    }
    // By the lines of the files as they are now, so it waits for them.
    let (graph, ..) = fresh(project, AGAIN_LIMIT)?;
    // A diff has the names of the files from the top of the repository, and the map from the project.
    let inside = git_out(project, &["rev-parse", "--show-prefix"]);
    let inside = inside.trim_end_matches(['\n', '\r']);
    // Of a file that is not the same here, the lines say nothing: the names git gives do.
    let moved = left.map(|rev| git_out(project, &["diff", "--name-only", "--no-renames", rev]));
    let moved: Vec<&str> = moved.as_deref().map_or_default(|all| all.lines().collect());
    let names = extract_diff_symbols(diff);
    let changed: Vec<(String, Vec<u32>)> = changed_lines(diff)
        .into_iter()
        .filter_map(|(path, [was, is])| {
            let of = path.strip_prefix(inside)?;
            let all = if moved.contains(&path.as_str()) {
                graph.named(of, names.get(&path).map_or(&[], Vec::as_slice))
            } else {
                graph.changed(of, if left.is_some() { &was } else { &is })
            };
            Some((path, all))
        })
        .collect();
    let too: Vec<u32> = changed.iter().flat_map(|(_, all)| all.iter().copied()).collect();
    let tests = Tests::of(project);
    let with_users = |n: &u32| {
        let (id, name, mut users) = graph.users_of(*n, &too, &tests);
        let more = users.len().saturating_sub(USERS_MAX);
        users.truncate(USERS_MAX);
        for u in &mut users {
            u.path.insert_str(0, inside);
        }
        Touched { id, name, users, more: u32::try_from(more).unwrap_or(u32::MAX) }
    };
    Some(changed.into_iter().map(|(path, all)| (path, all.iter().map(with_users).collect())).collect())
}

/// What of a project is a test: by where the file is, and in Rust also by where its module of tests starts.
struct Tests {
    dir: PathBuf,
    starts: Mutex<HashMap<String, u32>>,
}

impl Tests {
    fn of(dir: &Path) -> Self {
        Self { dir: dir.to_path_buf(), starts: Mutex::default() }
    }

    fn has(&self, path: &str, line: u32) -> bool {
        let (folders, file) = path.rsplit_once('/').unwrap_or(("", path));
        let name = file.split_once('.').map_or(file, |(name, _)| name);
        if folders.split('/').any(|f| matches!(f, "tests" | "test" | "__tests__" | "spec" | "e2e")) || file.contains(".test.") || file.contains(".spec.") || name.ends_with("_test") || name.ends_with("_tests") || name.starts_with("test_") || name == "tests" {
            return true;
        }
        if !path.ends_with(".rs") {
            return false;
        }
        let mut starts = self.starts.lock().unwrap_or_else(PoisonError::into_inner);
        let start = *starts.entry(path.to_string()).or_insert_with(|| {
            let text = fs::read_to_string(self.dir.join(path)).unwrap_or_default();
            let lines: Vec<&str> = text.lines().collect();
            // The mark is also on a `use` or on one function: only a module goes on to the end.
            let at = lines.windows(2).position(|w| w[0].starts_with("#[cfg(") && w[0].contains("test") && w[1].trim_start_matches("pub(crate) ").starts_with("mod ") && w[1].ends_with('{'));
            at.map_or(u32::MAX, |n| u32::try_from(n).unwrap_or(u32::MAX))
        });
        line > start
    }
}

#[cfg(test)]
mod tests;
