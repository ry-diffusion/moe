//! Images as files named by content hash (ADR 0045), like git objects:
//! `<root>/<first 2 hex>/<sha256>.<ext>`. A file is written to a temp name in the same directory,
//! fsynced, then renamed, so a name that exists always holds the whole content. A read checks the
//! content against the name where a wrong answer would lose data (`get_verified`).

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest as _, Sha256};

static N: AtomicU64 = AtomicU64::new(0);

/// Extensions a stored object can have; a read looks for each in turn.
const EXTS: [&str; 6] = ["png", "jpg", "gif", "webp", "svg", "bin"];

/// Temp files older than this are leftovers of a crash and are swept by the GC.
const STALE_TMP_SECS: u64 = 3600;

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().fold(String::with_capacity(64), |s, b| s + &format!("{b:02x}"))
}

/// True for a lowercase 64-digit hex string, the only thing allowed in a file name here.
pub fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn ext_of(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        _ => "bin",
    }
}

#[derive(Clone, Debug)]
pub struct Objects {
    root: PathBuf,
}

fn invalid(msg: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, msg.to_string())
}

impl Objects {
    pub fn new(root: PathBuf) -> Self {
        Objects { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path(&self, hash: &str, mime: &str) -> std::io::Result<PathBuf> {
        if !is_hash(hash) {
            return Err(invalid("object name is not a sha256 hex digest"));
        }
        Ok(self.root.join(&hash[..2]).join(format!("{hash}.{}", ext_of(mime))))
    }

    /// Stores `bytes` under `hash` (which must be their sha256).
    pub fn put(&self, hash: &str, mime: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.put_with(hash, mime, bytes, || Ok(()))
    }

    /// `put`, with `before_rename` run after the temp file is fsynced and before it takes its name:
    /// tests use it to stop the write at the crash point.
    pub(crate) fn put_with(&self, hash: &str, mime: &str, bytes: &[u8], before_rename: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
        if sha256_hex(bytes) != hash {
            return Err(invalid("bytes do not match the object hash"));
        }
        let path = self.path(hash, mime)?;
        if self.get_verified(hash).is_some() {
            return Ok(());
        }
        let dir = path.parent().ok_or_else(|| invalid("object path has no directory"))?;
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".tmp-{hash}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let written = (|| {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
            before_rename()?;
            std::fs::rename(&tmp, &path)
        })();
        if let Err(e) = written {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        // Make the new name durable too (best effort: not every platform can open a directory).
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
        Ok(())
    }

    /// The bytes stored under `hash`, or None when there is no file. Not re-hashed: the name is
    /// written only by an atomic rename of fsynced content, and a load of many images would pay
    /// a sha256 per image. `get_verified` checks the content.
    pub fn get(&self, hash: &str) -> Option<Vec<u8>> {
        if !is_hash(hash) {
            return None;
        }
        let dir = self.root.join(&hash[..2]);
        EXTS.iter().find_map(|ext| std::fs::read(dir.join(format!("{hash}.{ext}"))).ok())
    }

    /// The first `most` bytes of an object: what says how large a picture is.
    pub fn head(&self, hash: &str, most: u64) -> Option<Vec<u8>> {
        use std::io::Read as _;
        if !is_hash(hash) {
            return None;
        }
        let dir = self.root.join(&hash[..2]);
        let file = EXTS.iter().find_map(|ext| std::fs::File::open(dir.join(format!("{hash}.{ext}"))).ok())?;
        let mut out = Vec::new();
        file.take(most).read_to_end(&mut out).ok()?;
        Some(out)
    }

    /// Like `get`, but None when the content does not hash to the name (a damaged file). Used where
    /// a wrong answer would lose data: before a row is deleted, and before a write is skipped.
    pub fn get_verified(&self, hash: &str) -> Option<Vec<u8>> {
        let bytes = self.get(hash)?;
        if sha256_hex(&bytes) == hash {
            Some(bytes)
        } else {
            tracing::warn!(hash, "object file does not match its hash; ignored");
            None
        }
    }

    /// Every stored object as `(hash, path)`.
    pub fn list(&self) -> Vec<(String, PathBuf)> {
        let mut out = vec![];
        let Ok(shards) = std::fs::read_dir(&self.root) else { return out };
        for shard in shards.flatten() {
            let Ok(files) = std::fs::read_dir(shard.path()) else { continue };
            for f in files.flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                if let Some((stem, _)) = name.split_once('.')
                    && is_hash(stem)
                {
                    out.push((stem.to_string(), f.path()));
                }
            }
        }
        out
    }

    /// Removes temp files a crashed write left behind. Returns how many.
    pub fn sweep_tmp(&self) -> usize {
        let mut n = 0;
        let Ok(shards) = std::fs::read_dir(&self.root) else { return 0 };
        for shard in shards.flatten() {
            let Ok(files) = std::fs::read_dir(shard.path()) else { continue };
            for f in files.flatten() {
                let stale = f.file_name().to_string_lossy().starts_with(".tmp-")
                    && f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() >= STALE_TMP_SECS);
                if stale && std::fs::remove_file(f.path()).is_ok() {
                    n += 1;
                }
            }
        }
        n
    }

    /// Total bytes of every object.
    pub fn size(&self) -> u64 {
        self.list().iter().filter_map(|(_, p)| p.metadata().ok()).map(|m| m.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> (Objects, moe_tmp::TempPath) {
        let dir = moe_tmp::TempPath::dir(name);
        (Objects::new(dir.path().join("objects")), dir)
    }

    #[test]
    fn the_path_comes_from_the_hash_and_nothing_else_is_accepted() {
        let (o, _d) = store("obj-path");
        let h = sha256_hex(b"abc");
        let p = o.path(&h, "image/png").unwrap();
        assert!(p.ends_with(format!("{}/{h}.png", &h[..2])));
        assert!(o.path("../../etc/passwd", "image/png").is_err());
        assert!(o.path(&h.to_uppercase(), "image/png").is_err());
    }

    #[test]
    fn put_then_get_round_trips_and_a_repeat_is_a_no_op() {
        let (o, _d) = store("obj-put");
        let h = sha256_hex(b"pixels");
        o.put(&h, "image/png", b"pixels").unwrap();
        o.put(&h, "image/png", b"pixels").unwrap();
        assert_eq!(o.get(&h).unwrap(), b"pixels");
        assert_eq!(o.list().len(), 1);
        assert!(o.put(&h, "image/png", b"other").is_err(), "bytes must match the hash");
    }

    #[test]
    fn a_crash_between_write_and_rename_leaves_no_referenced_file() {
        let (o, _d) = store("obj-crash");
        let h = sha256_hex(b"pixels");
        let r = o.put_with(&h, "image/png", b"pixels", || Err(std::io::Error::other("power cut")));
        assert!(r.is_err());
        assert!(!o.path(&h, "image/png").unwrap().exists(), "no file under the final name");
        assert!(o.get(&h).is_none());
        assert!(o.list().is_empty(), "a half file is never listed as an object");
        // The next put works.
        o.put(&h, "image/png", b"pixels").unwrap();
        assert_eq!(o.get(&h).unwrap(), b"pixels");
    }

    #[test]
    fn a_corrupt_file_fails_verification_and_a_put_replaces_it() {
        let (o, _d) = store("obj-corrupt");
        let h = sha256_hex(b"pixels");
        o.put(&h, "image/png", b"pixels").unwrap();
        std::fs::write(o.path(&h, "image/png").unwrap(), b"torn").unwrap();
        assert!(o.get_verified(&h).is_none());
        // A put heals it.
        o.put(&h, "image/png", b"pixels").unwrap();
        assert_eq!(o.get_verified(&h).unwrap(), b"pixels");
    }
}
