//! The audit log of remote access (ADR 0049 section 7.10): a table and a rotating file, both append-only.
//!
//! A line says when, which device, from where, what kind of command, against what target, with what result, and a digest of the payload.
//! It never holds the payload's text, a token or a code. There is no function here (or in `moe-db`) that changes or removes a line.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;

use moe_db::AuditRow;

/// The file rotates when it reaches this size.
const ROTATE_AT: u64 = 1024 * 1024;
/// Rotated files kept (`audit.log.1` is the newest).
const KEEP: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditResult {
    Ok,
    Denied,
    RateLimited,
    BadAuth,
    Error,
    /// The connection ended before the host answered.
    Unanswered,
}

impl AuditResult {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Denied => "denied",
            Self::RateLimited => "rate_limited",
            Self::BadAuth => "bad_auth",
            Self::Error => "error",
            Self::Unanswered => "unanswered",
        }
    }
}

/// What the caller knows; the time is added when it is written.
#[derive(Clone, Debug)]
pub struct AuditEntry {
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub addr: Option<String>,
    pub kind: String,
    pub target: Option<String>,
    pub result: AuditResult,
    /// SHA-256 of the payload bytes.
    pub digest: Option<String>,
}

impl AuditEntry {
    pub fn new(kind: &str, result: AuditResult) -> Self {
        Self { device_id: None, device_name: None, addr: None, kind: kind.into(), target: None, result, digest: None }
    }
}

/// The rotating file. `None` path: no file (tests that only look at the table).
pub struct AuditFile {
    path: Option<PathBuf>,
    lock: Mutex<()>,
}

impl AuditFile {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self { path, lock: Mutex::new(()) }
    }

    pub fn append(&self, row: &AuditRow) {
        let Some(path) = &self.path else { return };
        let _g = self.lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Err(e) = self.write(path, row) {
            tracing::warn!(error = %e, "audit file write failed (the table has the line)");
        }
    }

    fn write(&self, path: &std::path::Path, row: &AuditRow) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if std::fs::metadata(path).is_ok_and(|m| m.len() >= ROTATE_AT) {
            rotate(path)?;
        }
        let mut opts = std::fs::OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let line = serde_json::json!({"at": row.at, "device_id": row.device_id, "device": row.device_name, "addr": row.addr, "kind": row.kind, "target": row.target, "result": row.result, "digest": row.digest});
        writeln!(opts.open(path)?, "{line}")
    }
}

fn rotate(path: &std::path::Path) -> std::io::Result<()> {
    let numbered = |n: usize| PathBuf::from(format!("{}.{n}", path.display()));
    let _ = std::fs::remove_file(numbered(KEEP));
    for n in (1..KEEP).rev() {
        if numbered(n).exists() {
            std::fs::rename(numbered(n), numbered(n + 1))?;
        }
    }
    std::fs::rename(path, numbered(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_rotates_and_keeps_a_bounded_number() {
        let dir = moe_tmp::TempPath::dir("audit-rot");
        let f = AuditFile::new(Some(dir.join("audit.log")));
        let row = AuditRow { id: 1, at: 1, device_id: None, device_name: None, addr: None, kind: "k".into(), target: None, result: "ok".into(), digest: None };
        for _ in 0..(KEEP + 2) {
            std::fs::write(dir.join("audit.log"), vec![b'x'; usize::try_from(ROTATE_AT).unwrap()]).unwrap();
            f.append(&row);
        }
        assert!(dir.join("audit.log.1").exists() && dir.join("audit.log.5").exists());
        assert!(!dir.join("audit.log.6").exists());
        let live = std::fs::read_to_string(dir.join("audit.log")).unwrap();
        assert_eq!(live.lines().count(), 1, "the live file starts again after a rotation");
    }
}
