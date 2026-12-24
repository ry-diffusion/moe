//! Who owns the store (card #487, ADR 0062): one process at a time runs the Host over a data directory.
//!
//! The desktop app and the headless daemon both open `moe.db`, run holders' event streams and tick Autopilot. Two of them on one
//! data directory would both reattach the same holders and both spawn workers for the same card. Each takes an exclusive advisory
//! lock on `<data dir>/moe.owner` for as long as it runs; the file says who holds it. The kernel drops the lock when the process
//! dies, so a crash never leaves a stale owner behind.
//!
//! The rule for callers: nobody runs a Host without the lock. The daemon refuses to start when anyone holds it, and the desktop when a
//! daemon does; when another desktop does, it waits a little, brings that one to the front and exits (ADR 0152).

use std::fs::{File, OpenOptions};
use std::io::{Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};

/// The kind of process that holds the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Desktop,
    Daemon,
}

impl Owner {
    fn code(self) -> &'static str {
        match self {
            Owner::Desktop => "desktop",
            Owner::Daemon => "daemon",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OwnershipError {
    #[error("the store in {dir} is held by the {held_by} (pid {pid:?}); stop it first")]
    Held { dir: PathBuf, held_by: String, pid: Option<u32> },
    #[error("could not open the owner file {path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
}

impl OwnershipError {
    /// Whether the process that holds the store is a daemon.
    pub fn held_by_daemon(&self) -> bool {
        matches!(self, OwnershipError::Held { held_by, .. } if held_by == Owner::Daemon.code())
    }
}

/// The lock. Dropping it (or the process ending) releases the store.
#[derive(Debug)]
pub struct Ownership {
    dir: PathBuf,
    _file: File,
}

impl Ownership {
    /// The data directory whose store this process owns.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> OwnershipError + '_ {
    move |source| OwnershipError::Io { path: path.to_path_buf(), source }
}

/// Takes the store of `dir` for `me`, without waiting.
pub fn acquire(dir: &Path, me: Owner) -> Result<Ownership, OwnershipError> {
    let path = dir.join("moe.owner");
    std::fs::create_dir_all(dir).map_err(io(&path))?;
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path).map_err(io(&path))?;
    match file.try_lock() {
        Ok(()) => {
            file.set_len(0).map_err(io(&path))?;
            file.rewind().map_err(io(&path))?;
            file.write_all(format!("{} {}\n", me.code(), std::process::id()).as_bytes()).map_err(io(&path))?;
            file.flush().map_err(io(&path))?;
            tracing::info!(owner = me.code(), path = %path.display(), "store ownership taken");
            Ok(Ownership { dir: dir.to_path_buf(), _file: file })
        }
        Err(std::fs::TryLockError::WouldBlock) => {
            let mut text = String::new();
            let _ = file.read_to_string(&mut text);
            let mut parts = text.split_whitespace();
            let held_by = parts.next().unwrap_or("another Moe").to_string();
            let pid = parts.next().and_then(|p| p.parse().ok());
            Err(OwnershipError::Held { dir: dir.to_path_buf(), held_by, pid })
        }
        Err(std::fs::TryLockError::Error(source)) => Err(OwnershipError::Io { path, source }),
    }
}

// Unix only: on Windows the held lock file cannot be read, so the holder's name and pid are not known (shortcut: say so in the message there).
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn reacquire_within(dir: &Path, me: Owner, cap: std::time::Duration) -> Result<Ownership, OwnershipError> {
        let start = std::time::Instant::now();
        loop {
            match acquire(dir, me) {
                Err(OwnershipError::Held { .. }) if start.elapsed() < cap => std::thread::sleep(std::time::Duration::from_millis(20)),
                other => return other,
            }
        }
    }

    #[test]
    fn a_second_owner_is_refused_and_told_who_holds_the_store() {
        let dir = moe_tmp::TempPath::dir("moe-owner-487");
        let first = acquire(&dir, Owner::Desktop).expect("free store");
        let err = acquire(&dir, Owner::Daemon).expect_err("held");
        assert!(matches!(&err, OwnershipError::Held { held_by, pid: Some(p), .. } if held_by == "desktop" && *p == std::process::id()), "{err}");
        assert!(!err.held_by_daemon());
        drop(first);
        // A child another parallel test forked may hold a dup of the fd until its exec, so the lock can linger briefly after the
        // drop (card #600). Retry only this reacquire, for up to ~2 s; a real leak still fails the test after the cap.
        let again = reacquire_within(&dir, Owner::Daemon, std::time::Duration::from_secs(2)).expect("released with the lock");
        let err = acquire(&dir, Owner::Desktop).expect_err("held");
        assert!(err.held_by_daemon(), "the desktop must see a daemon");
        drop(again);
    }
}
