//! The folders of uploaded files, `<data dir>/uploads/<session key>/` (ADR 0103, amended by card #731): their name and their removal.
//!
//! Removal is irreversible, so every step is narrow: only a folder whose name has the shape of a session key, only directly under the
//! canonical `uploads` folder, never through a symlink (a link is removed as a link, its target is left alone), and the startup sweep
//! does nothing unless the database answered with at least one session.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A session key is `store::new_key`: the creation time in nanoseconds, in hex. Upload folders accept only that shape.
pub const KEY_LEN: usize = 16;

/// True for a name that is safe to use as the upload folder of a session: exactly `KEY_LEN` characters of `[0-9a-f]`.
pub fn is_key(name: &str) -> bool {
    name.len() == KEY_LEN && name.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `<dir>/uploads`.
pub fn root(dir: &Path) -> PathBuf {
    dir.join("uploads")
}

/// What happened to one entry under `uploads`.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Removed,
    /// Left alone, with the reason (also logged).
    Skipped(&'static str),
}

/// Removes `<dir>/uploads/<name>` when `name` is a key. A symlink is removed as a link. A folder is removed only when its canonical path
/// is a direct child of the canonical `uploads` folder.
pub fn remove_folder(dir: &Path, name: &str) -> Outcome {
    let skip = |why: &'static str| {
        tracing::warn!(name, why, "upload folder skipped");
        Outcome::Skipped(why)
    };
    if !is_key(name) {
        return skip("name is not a session key");
    }
    let Ok(root) = std::fs::canonicalize(root(dir)) else {
        return Outcome::Skipped("no uploads folder");
    };
    let path = root.join(name);
    let Ok(meta) = std::fs::symlink_metadata(&path) else {
        return Outcome::Skipped("nothing there");
    };
    if meta.file_type().is_symlink() {
        // The link itself, never what it points to.
        return match std::fs::remove_file(&path) {
            Ok(()) => {
                tracing::info!(path = %path.display(), "upload link removed (target untouched)");
                Outcome::Removed
            }
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "upload link not removed");
                Outcome::Skipped("link not removed")
            }
        };
    }
    if !meta.is_dir() {
        return skip("not a folder");
    }
    match std::fs::canonicalize(&path) {
        Ok(real) if real.starts_with(&root) && real.parent() == Some(root.as_path()) => {}
        _ => return skip("outside the uploads folder"),
    }
    match std::fs::remove_dir_all(&path) {
        Ok(()) => {
            tracing::info!(path = %path.display(), "upload folder removed");
            Outcome::Removed
        }
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "upload folder not removed");
            Outcome::Skipped("remove failed")
        }
    }
}

/// A deleted session takes its folder with it. Archiving never calls this: the transcript still points at the files.
pub fn remove_session(dir: &Path, key: &str) {
    remove_folder(dir, key);
}

/// Startup sweep: removes the key-named folders whose key is not in `keys`. `keys` is `None` when the database could not be read, and a
/// read that brought no session at all is treated the same (a database that is not answering looks like that): nothing is removed.
/// Numeric folders from before keys (card #728) and anything else that is not a key are logged and left. Returns the removed names.
pub fn sweep(dir: &Path, keys: Option<&HashSet<String>>) -> Vec<String> {
    let Some(keys) = keys.filter(|k| !k.is_empty()) else {
        tracing::warn!("upload sweep skipped: the session list could not be trusted");
        return vec![];
    };
    let Ok(rd) = std::fs::read_dir(root(dir)) else { return vec![] };
    let mut removed = vec![];
    for entry in rd {
        let Ok(entry) = entry else {
            tracing::warn!("upload sweep: an entry could not be read; it is left alone");
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_key(&name) {
            tracing::info!(name, "upload sweep: not a session key, left alone");
            continue;
        }
        if keys.contains(&name) {
            continue;
        }
        if remove_folder(dir, &name) == Outcome::Removed {
            removed.push(name);
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "17a1b2c3d4e5f607";
    const B: &str = "17a1b2c3d4e5f608";

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moe-upl731-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(root(&d)).unwrap();
        d
    }

    fn folder(dir: &Path, name: &str) -> PathBuf {
        let p = root(dir).join(name);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("1-a.txt"), b"x").unwrap();
        p
    }

    fn set(keys: &[&str]) -> HashSet<String> {
        keys.iter().map(|k| (*k).to_string()).collect()
    }

    #[test]
    fn key_shape_is_fixed_hex() {
        assert!(is_key(A));
        for bad in ["", "7", "17A1B2C3D4E5F607", "17a1b2c3d4e5f60", "17a1b2c3d4e5f6070", "../17a1b2c3d4e5", "17a1b2c3d4e5f60g"] {
            assert!(!is_key(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_deleted_session_takes_its_folder_and_only_its_own() {
        let d = tmp("del");
        let a = folder(&d, A);
        let b = folder(&d, B);
        remove_session(&d, A);
        assert!(!a.exists());
        assert!(b.join("1-a.txt").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn an_archived_session_keeps_its_folder_because_the_sweep_sees_its_row() {
        let d = tmp("arch");
        let a = folder(&d, A);
        // Archiving keeps the row, so the key is in the list: nothing to remove.
        assert_eq!(sweep(&d, Some(&set(&[A, B]))), Vec::<String>::new());
        assert!(a.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_sweep_removes_orphans_and_keeps_known_sessions() {
        let d = tmp("orphan");
        let a = folder(&d, A);
        let b = folder(&d, B);
        assert_eq!(sweep(&d, Some(&set(&[A]))), vec![B.to_string()]);
        assert!(a.exists());
        assert!(!b.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_failed_or_empty_read_removes_nothing() {
        let d = tmp("doubt");
        let a = folder(&d, A);
        assert_eq!(sweep(&d, None), Vec::<String>::new());
        assert_eq!(sweep(&d, Some(&set(&[]))), Vec::<String>::new());
        assert!(a.join("1-a.txt").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn nothing_outside_uploads_is_touched() {
        let d = tmp("outside");
        let outside = d.join(A);
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep"), b"x").unwrap();
        folder(&d, B);
        sweep(&d, Some(&set(&["17a1b2c3d4e5f609"])));
        remove_session(&d, A);
        assert_eq!(remove_folder(&d, &format!("../{A}")), Outcome::Skipped("name is not a session key"));
        assert!(outside.join("keep").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_in_uploads_is_removed_as_a_link_and_its_target_survives() {
        let d = tmp("link");
        let target = d.join("precious");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("keep"), b"x").unwrap();
        std::os::unix::fs::symlink(&target, root(&d).join(A)).unwrap();
        std::os::unix::fs::symlink(&target, root(&d).join(B)).unwrap();
        remove_session(&d, A);
        assert!(std::fs::symlink_metadata(root(&d).join(A)).is_err(), "the link is gone");
        sweep(&d, Some(&set(&["17a1b2c3d4e5f609"])));
        assert!(std::fs::symlink_metadata(root(&d).join(B)).is_err());
        assert!(target.join("keep").exists(), "the target is intact");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_inside_a_session_folder_does_not_take_its_target() {
        let d = tmp("inner");
        let target = d.join("precious");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("keep"), b"x").unwrap();
        let a = folder(&d, A);
        std::os::unix::fs::symlink(&target, a.join("link")).unwrap();
        remove_session(&d, A);
        assert!(!a.exists());
        assert!(target.join("keep").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn non_key_folders_are_ignored_including_old_numeric_ones() {
        let d = tmp("numeric");
        let n = folder(&d, "7");
        let w = folder(&d, "notes");
        assert_eq!(sweep(&d, Some(&set(&[A]))), Vec::<String>::new());
        assert!(n.exists() && w.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
