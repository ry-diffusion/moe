//! Writes the list of machines that run tasks (`task-hosts.toml`, card #917, ADR 0124) for Settings → Machines.
//!
//! This is not in the Host on purpose: the MCP tools the agents call are there, and they cannot depend on this crate, so no agent tool can
//! reach a function that writes the list. The file stays the only truth. Each change is applied to what is on disk at that moment, keeps the
//! comments and the order of the other lines, and is checked by [`parse_hosts`], the reader's own rule. A file that rule refuses is never
//! written.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use moe_host::run_task::remote::{Hosts, parse_hosts};
use toml_edit::{DocumentMut, Item, Key, Value};

/// One line of the list, as the screen showed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub name: String,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Add(Machine),
    Edit { from: Machine, to: Machine },
    Remove(Machine),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WriteError {
    /// The file on disk does not parse: it is left alone.
    #[error("the file does not parse: {0}")]
    Broken(String),
    #[error("bad name")]
    Name,
    #[error("bad address")]
    Address,
    #[error("the name is taken")]
    Taken,
    /// The line being changed is no longer what the screen showed.
    #[error("the file changed meanwhile")]
    Changed,
    #[error("{0}")]
    Io(String),
}

/// Whether the reader would take this machine on a line of its own (its rule, asked about one part at a time to know which is wrong).
fn check(m: &Machine) -> Result<(), WriteError> {
    let takes = |name: &str, target: &str| {
        let mut doc = DocumentMut::new();
        doc.insert(name, toml_edit::value(target));
        parse_hosts(&doc.to_string()).is_ok()
    };
    if !takes(&m.name, "x") {
        return Err(WriteError::Name);
    }
    if takes(&m.name, &m.target) { Ok(()) } else { Err(WriteError::Address) }
}

/// The text of the file after `change`.
fn apply(text: &str, change: &Change) -> Result<String, WriteError> {
    let mut want = parse_hosts(text).map_err(WriteError::Broken)?;
    let (from, to) = match change {
        Change::Add(to) => (None, Some(to)),
        Change::Edit { from, to } => (Some(from), Some(to)),
        Change::Remove(from) => (Some(from), None),
    };
    if let Some(from) = from
        && want.remove(&from.name).as_ref() != Some(&from.target)
    {
        return Err(WriteError::Changed);
    }
    if let Some(to) = to {
        check(to)?;
        if want.insert(to.name.clone(), to.target.clone()).is_some() {
            return Err(WriteError::Taken);
        }
    }

    let mut doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| WriteError::Broken(e.message().to_string()))?;
    let names: Vec<String> = doc.iter().map(|(k, _)| k.to_string()).collect();
    let lines: Vec<(Key, Item)> = names.iter().filter_map(|n| doc.remove_entry(n)).collect();
    // The comment lines above a removed machine stay: they go to the line after it.
    let mut above = String::new();
    for (key, mut item) in lines {
        let hit = from.is_some_and(|f| key.get() == f.name);
        let prefix = above.clone() + raw(key.leaf_decor().prefix());
        above.clear();
        let mut key = match to {
            Some(to) if hit => {
                if let Some(v) = item.as_value_mut() {
                    let decor = v.decor().clone();
                    *v = Value::from(to.target.as_str());
                    *v.decor_mut() = decor;
                }
                if key.get() == to.name { key } else { Key::new(&to.name).with_leaf_decor(key.leaf_decor().clone()) }
            }
            None if hit => {
                above = prefix;
                continue;
            }
            _ => key,
        };
        key.leaf_decor_mut().set_prefix(prefix);
        doc.insert_formatted(&key, item);
    }
    let mut tail = above + doc.trailing().as_str().unwrap_or_default();
    if let Change::Add(to) = change {
        // A new machine goes to the end, under the comments that are there.
        if !tail.is_empty() && !tail.ends_with('\n') {
            tail.push('\n');
        }
        let mut key = Key::new(&to.name);
        key.leaf_decor_mut().set_prefix(std::mem::take(&mut tail));
        key.leaf_decor_mut().set_suffix(" ");
        doc.insert_formatted(&key, toml_edit::value(to.target.as_str()));
    }
    doc.set_trailing(tail);

    let new = doc.to_string();
    match parse_hosts(&new) {
        Ok(got) if got == want => Ok(new),
        got => Err(WriteError::Broken(got.err().unwrap_or_else(|| "the result was not the change asked for".into()))),
    }
}

fn raw(s: Option<&toml_edit::RawString>) -> &str {
    s.and_then(toml_edit::RawString::as_str).unwrap_or_default()
}

/// The copy of the file as it was before this screen first changed it.
pub fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("toml.bak")
}

/// Applies `change` to the file and returns the new list. A temporary file in the same folder takes the place of the old one, mode 0600.
/// It blocks on the disk: call it off the UI thread.
pub fn save(path: &Path, change: &Change) -> Result<Hosts, WriteError> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    moe_db::forbid_real_data_dir(path);
    let io = |e: std::io::Error| WriteError::Io(e.to_string());
    // A link to a file kept elsewhere stays a link.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let old = match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(io(e)),
    };
    let new = apply(old.as_deref().unwrap_or_default(), change)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    if let Some(old) = &old {
        match write_new(&backup_path(path), old) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(io(e)),
            _ => {}
        }
    }
    let tmp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    write_new(&tmp, &new).map_err(io)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(io(e));
    }
    tracing::info!("the list of machines that run tasks was changed in Settings");
    parse_hosts(&new).map_err(WriteError::Broken)
}

/// A new file only its owner reads; it is an error when it exists, and nothing is left when the write fails.
fn write_new(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(path)?;
    let done = f.write_all(text.as_bytes()).and_then(|()| f.sync_all());
    if done.is_err() {
        let _ = std::fs::remove_file(path);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(name: &str, target: &str) -> Machine {
        Machine { name: name.into(), target: target.into() }
    }

    const FILE: &str = "# my machines\n\n# the big one\n\"devbox-1\"   =   'user@example.com' # fast\n# old = \"gone\"\ndevbox-2 = \"example.org\"\n# the end";

    #[test]
    fn a_change_touches_only_its_own_line() {
        let add = apply(FILE, &Change::Add(m("devbox-3", "me@example.net"))).unwrap();
        assert_eq!(add, format!("{FILE}\ndevbox-3 = \"me@example.net\"\n"));
        let edit = apply(FILE, &Change::Edit { from: m("devbox-1", "user@example.com"), to: m("devbox-1", "me@example.com") }).unwrap();
        assert_eq!(edit, FILE.replace("'user@example.com'", "\"me@example.com\""));
        let rename = apply(FILE, &Change::Edit { from: m("devbox-1", "user@example.com"), to: m("fast", "user@example.com") }).unwrap();
        assert!(rename.starts_with("# my machines\n\n# the big one\nfast") && rename.contains("# fast\n# old = \"gone\"\ndevbox-2 = \"example.org\"\n# the end"), "{rename}");
        // Removing keeps the comment lines around it, on the first line, the last and the only one.
        let gone = apply(FILE, &Change::Remove(m("devbox-1", "user@example.com"))).unwrap();
        assert_eq!(gone, "# my machines\n\n# the big one\n# old = \"gone\"\ndevbox-2 = \"example.org\"\n# the end");
        let none = apply(&gone, &Change::Remove(m("devbox-2", "example.org"))).unwrap();
        assert_eq!(none, "# my machines\n\n# the big one\n# old = \"gone\"\n# the end");
        assert_eq!(apply(&none, &Change::Add(m("a", "b"))).unwrap(), format!("{none}\na = \"b\"\n"));
        assert_eq!(apply("", &Change::Add(m("a", "b"))).unwrap(), "a = \"b\"\n");
    }

    #[test]
    fn what_the_reader_refuses_is_not_written() {
        for bad in ["", "local", "a b", "a/b", "-x", "é"] {
            assert_eq!(apply(FILE, &Change::Add(m(bad, "example.com"))), Err(WriteError::Name), "{bad}");
        }
        for bad in ["", "-oProxyCommand=x", "a b", "a;b", "host:22"] {
            assert_eq!(apply(FILE, &Change::Add(m("new", bad))), Err(WriteError::Address), "{bad}");
        }
        assert_eq!(apply(FILE, &Change::Add(m("devbox-2", "x"))), Err(WriteError::Taken));
        assert_eq!(apply(FILE, &Change::Edit { from: m("devbox-1", "user@example.com"), to: m("devbox-2", "x") }), Err(WriteError::Taken));
        // Someone edited the file by hand while the screen was open.
        assert_eq!(apply(FILE, &Change::Remove(m("devbox-1", "other"))), Err(WriteError::Changed));
        assert_eq!(apply(FILE, &Change::Remove(m("nope", "x"))), Err(WriteError::Changed));
    }

    #[test]
    fn saving_is_private_whole_and_keeps_one_backup() {
        let dir = moe_tmp::TempPath::dir("machines-917-save");
        let path = dir.path().join("task-hosts.toml");
        // No file yet: it is made, and there is nothing to back up.
        save(&path, &Change::Add(m("devbox-9", "example.com"))).unwrap();
        assert!(!backup_path(&path).exists());
        std::fs::write(&path, FILE).unwrap();
        let hosts = save(&path, &Change::Add(m("devbox-3", "example.net"))).unwrap();
        assert_eq!(hosts.keys().collect::<Vec<_>>(), ["devbox-1", "devbox-2", "devbox-3"]);
        save(&path, &Change::Remove(m("devbox-3", "example.net"))).unwrap();
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), FILE, "the file as it was before the first change");
        #[cfg(unix)]
        for p in [&path, &backup_path(&path)] {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "no temporary file is left");
        // A file with anything the reader does not take is left as it is.
        for broken in ["devbox-1 = \"a\"\n[later]\nx = 1\n", "devbox-1 = 5\n", "what"] {
            std::fs::write(&path, broken).unwrap();
            assert!(matches!(save(&path, &Change::Add(m("n", "example.com"))), Err(WriteError::Broken(_))));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_stays_a_link() {
        let dir = moe_tmp::TempPath::dir("machines-917-link");
        let (real, link) = (dir.path().join("real.toml"), dir.path().join("task-hosts.toml"));
        std::fs::write(&real, "a = \"b\"\n").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        save(&link, &Change::Add(m("c", "d"))).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "a = \"b\"\nc = \"d\"\n");
    }
}
