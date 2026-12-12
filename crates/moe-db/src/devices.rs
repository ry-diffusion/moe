//! Paired devices and the audit log of remote access (ADR 0049 section 7, card #489, ADR 0064).
//!
//! A device row holds the SHA-256 of its token, never the token. `audit_log` is append-only: this module has no way to change or delete a
//! row, and triggers make SQLite refuse an `UPDATE` or `DELETE` from any other code.

use rusqlite::params;

use super::{Db, Result};

/// The tables of schema 7. Idempotent, so [`Db::memory`] and the migration share it.
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS devices (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE,
  scope TEXT NOT NULL CHECK (scope IN ('read', 'control')),
  created_at INTEGER NOT NULL, last_seen INTEGER NOT NULL, last_addr TEXT);
CREATE TABLE IF NOT EXISTS audit_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, device_id TEXT, device_name TEXT, addr TEXT,
  kind TEXT NOT NULL, target TEXT, result TEXT NOT NULL, digest TEXT);
CREATE TRIGGER IF NOT EXISTS audit_log_no_update BEFORE UPDATE ON audit_log BEGIN SELECT RAISE(ABORT, 'audit_log is append-only'); END;
CREATE TRIGGER IF NOT EXISTS audit_log_no_delete BEFORE DELETE ON audit_log BEGIN SELECT RAISE(ABORT, 'audit_log is append-only'); END;
";

/// A paired device. `token_hash` is lowercase hex SHA-256.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceRow {
    pub id: String,
    pub name: String,
    pub token_hash: String,
    pub scope: String,
    pub created_at: i64,
    pub last_seen: i64,
    pub last_addr: Option<String>,
}

// The hash is a credential-equivalent for offline guessing; keep it out of `{:?}`.
impl std::fmt::Debug for DeviceRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceRow").field("id", &self.id).field("name", &self.name).field("scope", &self.scope).finish_non_exhaustive()
    }
}

/// One line of the audit log. `digest` is a hash of the payload, never its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRow {
    pub id: i64,
    pub at: i64,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub addr: Option<String>,
    pub kind: String,
    pub target: Option<String>,
    pub result: String,
    pub digest: Option<String>,
}

fn device(r: &rusqlite::Row<'_>) -> rusqlite::Result<DeviceRow> {
    Ok(DeviceRow { id: r.get(0)?, name: r.get(1)?, token_hash: r.get(2)?, scope: r.get(3)?, created_at: r.get(4)?, last_seen: r.get(5)?, last_addr: r.get(6)? })
}

const DEVICE_COLS: &str = "id, name, token_hash, scope, created_at, last_seen, last_addr";

impl Db {
    pub fn add_device(&self, d: &DeviceRow) -> Result<()> {
        self.conn.execute("INSERT INTO devices(id, name, token_hash, scope, created_at, last_seen, last_addr) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![d.id, d.name, d.token_hash, d.scope, d.created_at, d.last_seen, d.last_addr])?;
        Ok(())
    }

    /// Every device, oldest first.
    pub fn devices(&self) -> Result<Vec<DeviceRow>> {
        let mut st = self.conn.prepare(&format!("SELECT {DEVICE_COLS} FROM devices ORDER BY created_at, id"))?;
        Ok(st.query_map([], device)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn device(&self, id: &str) -> Result<Option<DeviceRow>> {
        use rusqlite::OptionalExtension as _;
        Ok(self.conn.query_row(&format!("SELECT {DEVICE_COLS} FROM devices WHERE id = ?1"), [id], device).optional()?)
    }

    pub fn touch_device(&self, id: &str, at: i64, addr: &str) -> Result<()> {
        self.conn.execute("UPDATE devices SET last_seen = ?2, last_addr = ?3 WHERE id = ?1", params![id, at, addr])?;
        Ok(())
    }

    /// `false` when there is no such device.
    pub fn set_device_scope(&self, id: &str, scope: &str) -> Result<bool> {
        Ok(self.conn.execute("UPDATE devices SET scope = ?2 WHERE id = ?1", params![id, scope])? > 0)
    }

    /// Deletes the hash: the token stops working. `false` when there is no such device.
    pub fn delete_device(&self, id: &str) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM devices WHERE id = ?1", [id])? > 0)
    }

    pub fn delete_all_devices(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM devices", [])?)
    }

    /// Appends one line. The only write the audit log has.
    pub fn append_audit(&self, a: &AuditRow) -> Result<i64> {
        self.conn.execute("INSERT INTO audit_log(at, device_id, device_name, addr, kind, target, result, digest) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)", params![a.at, a.device_id, a.device_name, a.addr, a.kind, a.target, a.result, a.digest])?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The newest `limit` lines, oldest first.
    pub fn audit(&self, limit: usize) -> Result<Vec<AuditRow>> {
        let mut st = self.conn.prepare("SELECT id, at, device_id, device_name, addr, kind, target, result, digest FROM (SELECT * FROM audit_log ORDER BY id DESC LIMIT ?1) ORDER BY id")?;
        let rows = st.query_map([i64::try_from(limit).unwrap_or(i64::MAX)], |r| {
            Ok(AuditRow { id: r.get(0)?, at: r.get(1)?, device_id: r.get(2)?, device_name: r.get(3)?, addr: r.get(4)?, kind: r.get(5)?, target: r.get(6)?, result: r.get(7)?, digest: r.get(8)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, hash: &str) -> DeviceRow {
        DeviceRow { id: id.into(), name: format!("n-{id}"), token_hash: hash.into(), scope: "control".into(), created_at: 1, last_seen: 1, last_addr: None }
    }

    #[test]
    fn devices_round_trip_and_a_hash_is_unique() {
        let db = Db::memory().unwrap();
        db.add_device(&row("a", "h1")).unwrap();
        assert!(db.add_device(&row("b", "h1")).is_err(), "two devices cannot share a token hash");
        db.add_device(&row("b", "h2")).unwrap();
        assert_eq!(db.devices().unwrap().len(), 2);
        assert!(db.set_device_scope("a", "read").unwrap());
        assert_eq!(db.device("a").unwrap().unwrap().scope, "read");
        assert!(db.set_device_scope("a", "root").is_err(), "the schema refuses an unknown scope");
        assert!(db.delete_device("a").unwrap());
        assert!(!db.delete_device("a").unwrap());
        assert_eq!(db.delete_all_devices().unwrap(), 1);
    }

    #[test]
    fn debug_of_a_device_row_never_shows_the_hash() {
        let s = format!("{:?}", row("a", "secrethashvalue"));
        assert!(!s.contains("secrethashvalue"), "{s}");
    }

    #[test]
    fn the_audit_log_is_append_only_even_for_raw_sql() {
        let db = Db::memory().unwrap();
        let line = AuditRow { id: 0, at: 5, device_id: Some("a".into()), device_name: None, addr: None, kind: "send".into(), target: None, result: "ok".into(), digest: Some("d".into()) };
        let id = db.append_audit(&line).unwrap();
        db.append_audit(&line).unwrap();
        assert_eq!(db.audit(10).unwrap().len(), 2);
        assert_eq!(db.audit(1).unwrap()[0].id, id + 1, "limit keeps the newest");
        assert!(db.conn.execute("DELETE FROM audit_log", []).is_err());
        assert!(db.conn.execute("UPDATE audit_log SET result = 'x'", []).is_err());
        assert_eq!(db.audit(10).unwrap().len(), 2);
    }

    #[test]
    fn schema_7_is_applied_to_a_file_database_after_a_backup() {
        let dir = moe_tmp::TempPath::dir("db-dev");
        let path = dir.join("moe.db");
        {
            let db = Db::open(&path).unwrap();
            db.save_session(&crate::SessionRow { key: "s".into(), agent: "claude".into(), cwd: "/x".into(), perm_mode: "default".into(), role: "chat".into(), transcript: "{}".into(), ..Default::default() }).unwrap();
            // Pretend this database was last opened by a build without devices.
            db.conn.execute_batch("DROP TRIGGER audit_log_no_update; DROP TRIGGER audit_log_no_delete; DROP TABLE audit_log; DROP TABLE devices; PRAGMA user_version = 6;").unwrap();
        }
        let db = Db::open(&path).unwrap();
        db.add_device(&row("a", "h")).unwrap();
        let backups: Vec<_> = std::fs::read_dir(dir.join("backups")).unwrap().collect();
        assert!(!backups.is_empty(), "the data was copied to backups/ before the gated open (ADR 0040)");
    }
}
