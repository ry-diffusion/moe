//! Temp paths for tests that clean up after themselves (card #305).
//!
//! Before this, tests wrote `moe-*-<pid>` files and dirs into `$TMPDIR` and never removed them, and
//! every `cargo test --workspace` run added more (9 GB by 2026-12-08). A [`TempPath`] removes what
//! it names on Drop, so a failing assert cleans up too. Use it as a dev-dependency only.

use std::ops::Deref;
use std::path::{Path, PathBuf};

/// SQLite sidecar files and other siblings removed together with the main path.
const SIBLINGS: [&str; 3] = ["-wal", "-shm", "-journal"];

/// A path under `std::env::temp_dir()` that this process owns. Dropping it deletes the file or
/// directory (recursively) and its `-wal`/`-shm`/`-journal` siblings. Only the path it created
/// is ever removed.
#[derive(Debug)]
pub struct TempPath(PathBuf);

impl TempPath {
    /// `$TMPDIR/<stem>-<pid><suffix>`, cleared of any leftovers first. Nothing is created.
    pub fn new(stem: &str, suffix: &str) -> Self {
        let p = std::env::temp_dir().join(format!("{stem}-{}{suffix}", std::process::id()));
        let t = TempPath(p);
        t.clear();
        t
    }

    /// Like [`TempPath::new`] with no suffix, and the directory is created.
    pub fn dir(stem: &str) -> Self {
        let t = Self::new(stem, "");
        std::fs::create_dir_all(&t.0).expect("create temp dir");
        t
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// A sibling name such as `<path>-wal`.
    pub fn sibling(&self, suffix: &str) -> PathBuf {
        let mut s = self.0.clone().into_os_string();
        s.push(suffix);
        PathBuf::from(s)
    }

    fn clear(&self) {
        if self.0.is_dir() {
            let _ = std::fs::remove_dir_all(&self.0);
        } else {
            let _ = std::fs::remove_file(&self.0);
        }
        for x in SIBLINGS {
            let _ = std::fs::remove_file(self.sibling(x));
        }
    }
}

impl Drop for TempPath {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Deref for TempPath {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempPath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_removes_dir_file_and_sqlite_siblings() {
        let d = TempPath::dir("moe-tmp-selftest-dir");
        std::fs::write(d.join("a"), "x").unwrap();
        let f = TempPath::new("moe-tmp-selftest-file", ".db");
        for x in ["", "-wal", "-shm"] {
            std::fs::write(f.sibling(x), "x").unwrap();
        }
        let (dp, fp) = (d.path().to_path_buf(), f.path().to_path_buf());
        drop((d, f));
        assert!(!dp.exists() && !fp.exists());
        assert!(!PathBuf::from(format!("{}-wal", fp.display())).exists());
        assert!(!PathBuf::from(format!("{}-shm", fp.display())).exists());
    }

    #[test]
    fn cleans_up_when_the_test_panics() {
        let p = std::panic::catch_unwind(|| {
            let d = TempPath::dir("moe-tmp-selftest-panic");
            let p = d.path().to_path_buf();
            std::fs::write(p.join("a"), "x").unwrap();
            std::panic::panic_any(p);
        })
        .unwrap_err()
        .downcast::<PathBuf>()
        .unwrap();
        assert!(!p.exists());
    }
}
