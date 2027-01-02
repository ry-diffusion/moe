//! The one file an engine takes a conversation up again from: where it is, whether it is of that conversation, and where it goes. It is only
//! ever put in the place the engine looks in, made again from the id, and never over a file that exists.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use moe_acp::AgentKind;
use serde_json::Value;

use super::package::{Package, measure, private_file};
use super::Refused;

/// The folders of the engines on this computer, for the account of always.
#[derive(Clone, Debug)]
pub struct Folders {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub agy: PathBuf,
}

impl Default for Folders {
    fn default() -> Self {
        let home = moe_acp::home_dir();
        Self { claude: home.join(".claude"), codex: home.join(".codex"), agy: home.join(".gemini").join("antigravity-cli") }
    }
}

impl Folders {
    pub(super) fn of(&self, agent: AgentKind, account: Option<&Path>) -> PathBuf {
        match (agent, account) {
            (AgentKind::Claude | AgentKind::Codex, Some(dir)) => dir.to_path_buf(),
            (AgentKind::Claude, None) => self.claude.clone(),
            (AgentKind::Codex, None) => self.codex.clone(),
            (AgentKind::Agy, _) => self.agy.clone(),
        }
    }
}

pub(super) fn is_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= 128 && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// How Claude names the folder of the conversations of `cwd`. One it would shorten is not known.
fn claude_folder(cwd: &Path) -> Option<String> {
    let name: String = cwd.to_str()?.encode_utf16().map(|u| char::from_u32(u32::from(u)).filter(char::is_ascii_alphanumeric).unwrap_or('-')).collect();
    (name.len() <= 200).then_some(name)
}

/// The day and the name Codex gave the file: `2026/12/30/rollout-2026-12-30T10-11-12-<id>.jsonl`.
fn is_codex_name(name: &str, token: &str) -> bool {
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = name.split('/').collect();
    let [y, m, d, file] = parts.as_slice() else { return false };
    let when = file.strip_prefix("rollout-").and_then(|f| f.strip_suffix(".jsonl")).and_then(|f| f.strip_suffix(token)).and_then(|f| f.strip_suffix('-'));
    digits(y, 4) && digits(m, 2) && digits(d, 2) && when.is_some_and(|w| !w.is_empty() && w.len() <= 40 && w.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'T')))
}

/// The file of conversation `token` in the engine's folder, and the name it goes with. One that went and came back left an older file under
/// the same id: the one of its folder `cwd` is it, and then the last that was written in.
pub(super) fn find(agent: AgentKind, dir: &Path, cwd: &Path, token: &str) -> Option<(PathBuf, String)> {
    if !is_token(token) {
        return None;
    }
    let inside = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let mut found: Vec<(PathBuf, String)> = match agent {
        AgentKind::Claude => inside(&dir.join("projects")).into_iter().map(|p| (p.join(format!("{token}.jsonl")), String::new())).collect(),
        AgentKind::Codex => {
            let all = dir.join("sessions");
            let days = inside(&all).into_iter().flat_map(|y| inside(&y)).flat_map(|m| inside(&m)).flat_map(|d| inside(&d));
            days.filter_map(|f| {
                let name = f.strip_prefix(&all).ok()?.iter().map(|p| p.to_str()).collect::<Option<Vec<_>>>()?.join("/");
                is_codex_name(&name, token).then_some((f, name))
            })
            .collect()
        }
        AgentKind::Agy => vec![(dir.join("conversations").join(format!("{token}.db")), String::new())],
    };
    found.retain(|(f, _)| f.is_file());
    let own = if agent == AgentKind::Claude { place(agent, dir, cwd, token, "") } else { None };
    found.sort_by_key(|(f, _)| std::cmp::Reverse((Some(f) == own.as_ref(), f.metadata().and_then(|m| m.modified()).ok())));
    found.into_iter().find(|(f, _)| File::open(f).is_ok_and(|f| says(agent, f, token).unwrap_or(false)))
}

/// Whether the file is of conversation `token`, as far as the engine writes it in there.
pub(super) fn says(agent: AgentKind, file: impl Read, token: &str) -> io::Result<bool> {
    let mut file = BufReader::new(file);
    match agent {
        // One that began as another has the older id in its first lines.
        AgentKind::Claude => {
            let (mut last, mut line) = (None, vec![]);
            while file.read_until(b'\n', &mut line)? > 0 {
                if let Some(id) = serde_json::from_slice::<Value>(&line).ok().and_then(|v| v["sessionId"].as_str().map(str::to_string)) {
                    last = Some(id);
                }
                line.clear();
            }
            Ok(last.as_deref() == Some(token))
        }
        AgentKind::Codex => {
            let mut line = vec![];
            file.take(16 * 1024 * 1024).read_until(b'\n', &mut line)?;
            Ok(serde_json::from_slice::<Value>(&line).is_ok_and(|v| v["type"] == "session_meta" && v["payload"]["id"] == token))
        }
        // shortcut: its tables are its own, so only that it is a database is looked at; look for the id when its format is known.
        AgentKind::Agy => {
            let mut head = [0; 16];
            Ok(file.read_exact(&mut head).is_ok() && &head == b"SQLite format 3\0")
        }
    }
}

/// The file to pack. Antigravity's is a database, which may have a part of it in the files beside: a copy with all in one goes, made in
/// `scratch`.
pub(super) fn ready(agent: AgentKind, file: &Path, scratch: &Path) -> Result<PathBuf, String> {
    if agent != AgentKind::Agy {
        return Ok(file.to_path_buf());
    }
    let beside = |p: &Path, end: &str| {
        let mut name = p.as_os_str().to_owned();
        name.push(end);
        PathBuf::from(name)
    };
    for end in ["", "-wal", "-journal"] {
        let (from, to) = (beside(file, end), beside(scratch, end));
        let _ = std::fs::remove_file(&to);
        if end.is_empty() || from.is_file() {
            let copy = || io::copy(&mut File::open(&from)?, &mut private_file(&to)?);
            copy().map_err(|e| e.to_string())?;
        }
    }
    let whole = || -> rusqlite::Result<String> {
        let db = rusqlite::Connection::open(scratch)?;
        db.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
        db.query_row("PRAGMA quick_check", [], |r| r.get(0))
    };
    match whole() {
        Ok(ok) if ok == "ok" => Ok(scratch.to_path_buf()),
        Ok(bad) => Err(bad),
        Err(e) => Err(e.to_string()),
    }
}

/// Where the engine will look for it, for a conversation in `cwd`. `None`: nobody knows, or the name is not one it gives.
pub(super) fn place(agent: AgentKind, dir: &Path, cwd: &Path, token: &str, name: &str) -> Option<PathBuf> {
    if !is_token(token) {
        return None;
    }
    match agent {
        AgentKind::Claude if name.is_empty() => Some(dir.join("projects").join(claude_folder(cwd)?).join(format!("{token}.jsonl"))),
        AgentKind::Codex if is_codex_name(name, token) => Some(name.split('/').fold(dir.join("sessions"), |p, one| p.join(one))),
        AgentKind::Agy if name.is_empty() => Some(dir.join("conversations").join(format!("{token}.db"))),
        _ => None,
    }
}

/// Puts part `i` of the package at `to`, in the engine's folder `dir`. It has that name only when it is whole, and never over another.
pub(super) fn put(package: &mut Package, i: usize, dir: &Path, to: &Path, id: &str) -> Result<(), Refused> {
    let failed = |e: io::Error| Refused::Failed(format!("the file of the engine was not written: {e}"));
    let folder = to.parent().ok_or_else(|| failed(io::ErrorKind::InvalidInput.into()))?;
    std::fs::create_dir_all(folder).map_err(failed)?;
    // A link on the way could lead out of the engine's folder.
    if !folder.canonicalize().map_err(failed)?.starts_with(dir.canonicalize().map_err(failed)?) {
        return Err(Refused::Failed("the folder of the engine leads out of it".into()));
    }
    let half = folder.join(format!(".moe-{id}"));
    let _ = std::fs::remove_file(&half);
    let done = (|| {
        let mut file = private_file(&half).map_err(failed)?;
        package.copy(i, &mut file)?;
        file.sync_all().map_err(failed)?;
        std::fs::hard_link(&half, to).map_err(|e| if e.kind() == io::ErrorKind::AlreadyExists { Refused::EngineFileThere } else { failed(e) })
    })();
    let _ = std::fs::remove_file(&half);
    done
}

/// Takes back what [`put`] put, when nobody wrote in it since.
pub(super) fn take_back(at: &Path, sha256: &str, id: &str) {
    if let Some(folder) = at.parent() {
        let _ = std::fs::remove_file(folder.join(format!(".moe-{id}")));
    }
    if File::open(at).and_then(|mut f| measure(&mut f)).is_ok_and(|(_, is)| is == sha256) {
        let _ = std::fs::remove_file(at);
        // The folder, when it was made for it.
        let _ = at.parent().map(std::fs::remove_dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0b6c1f7e-1111-4222-8333-944445555666";

    #[test]
    fn a_file_is_found_by_its_id_and_by_what_it_says() {
        let dir = moe_tmp::TempPath::dir("moe-1610-find");
        let put = |at: &str, text: &str| {
            let at = dir.join(at);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        };
        let line = |id: &str| format!("{{\"type\":\"user\",\"sessionId\":\"{id}\"}}\n");
        put(&format!("projects/-a/{ID}.jsonl"), &format!("{}{}{{\"type\":\"summary\"}}\n", line("older"), line(ID)));
        put("projects/-a/other.jsonl", &line(ID));
        assert_eq!(find(AgentKind::Claude, &dir, Path::new("/a"), ID).unwrap().0, dir.join(format!("projects/-a/{ID}.jsonl")));
        assert!(find(AgentKind::Claude, &dir, Path::new("/a"), "other").is_none(), "it says another id");
        assert!(find(AgentKind::Claude, &dir, Path::new("/a"), "../a/other").is_none());
        let name = format!("2026/12/30/rollout-2026-12-30T10-11-12-{ID}.jsonl");
        put(&format!("sessions/{name}"), &format!("{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{ID}\"}}}}\n{{}}\n"));
        assert_eq!(find(AgentKind::Codex, &dir, Path::new("/a"), ID), Some((dir.join("sessions").join(&name), name)));
        assert!(find(AgentKind::Codex, &dir, Path::new("/a"), "0000").is_none());
        put(&format!("conversations/{ID}.db"), "not a database");
        assert!(find(AgentKind::Agy, &dir, Path::new("/a"), ID).is_none());
    }

    #[test]
    fn the_place_is_the_one_the_engine_looks_in_or_none() {
        let (dir, cwd) = (Path::new("/e"), Path::new("/private/tmp/a b.é/x_1"));
        let at = |a, name: &str| place(a, dir, cwd, ID, name);
        assert_eq!(at(AgentKind::Claude, ""), Some(format!("/e/projects/-private-tmp-a-b---x-1/{ID}.jsonl").into()));
        assert_eq!(at(AgentKind::Agy, ""), Some(format!("/e/conversations/{ID}.db").into()));
        let good = format!("2026/12/30/rollout-2026-12-30T10-11-12-{ID}.jsonl");
        assert_eq!(at(AgentKind::Codex, &good), Some(Path::new("/e/sessions").join(&good)));
        for bad in [String::new(), format!("../{good}"), format!("2026/12/../rollout-1-{ID}.jsonl"), format!("2026/12/30/x-{ID}.jsonl"), format!("2026/12/30/rollout-../../-{ID}.jsonl"), format!("/{good}"), "2026/12/30/rollout-1-another.jsonl".into()] {
            assert_eq!(at(AgentKind::Codex, &bad), None, "{bad}");
        }
        assert_eq!(at(AgentKind::Claude, "x"), None);
        for token in ["", "..", "a/b", "a.b"] {
            assert_eq!(place(AgentKind::Claude, dir, cwd, token, ""), None, "{token}");
        }
        assert_eq!(place(AgentKind::Claude, dir, Path::new(&format!("/{}", "x".repeat(200))), ID, ""), None, "one Claude would shorten");
    }

    /// A conversation of Antigravity whose last words are still in the file beside.
    #[test]
    fn a_database_goes_as_one_file_with_all_it_had() {
        let dir = moe_tmp::TempPath::dir("moe-1610-agy");
        let db = rusqlite::Connection::open(dir.join("a.db")).unwrap();
        db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).unwrap();
        db.execute_batch("PRAGMA wal_autocheckpoint = 0; CREATE TABLE said(t); INSERT INTO said VALUES('blue');").unwrap();
        assert!(dir.join("a.db-wal").is_file());
        let one = ready(AgentKind::Agy, &dir.join("a.db"), &dir.join("copy.db")).unwrap();
        assert!(!dir.join("copy.db-wal").exists());
        let said: String = rusqlite::Connection::open(one).unwrap().query_row("SELECT t FROM said", [], |r| r.get(0)).unwrap();
        assert_eq!(said, "blue");
    }
}
