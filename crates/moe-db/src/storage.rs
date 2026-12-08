//! The background migration of card #300 (ADR 0045): recompress legacy TEXT rows with zstd, move
//! `blobs` rows to object files, then VACUUM once. One `storage_migration_step` is one small batch,
//! so the caller (the moe-io thread) can interleave saves between batches. Every batch is safe to
//! stop anywhere: a row is converted in its own transaction (text) or deleted only after its file is
//! written, fsynced and read back identical (images), so every row stays readable in one format or
//! the other, and the next call resumes from what is left.

use super::*;

/// What a step left to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Call again.
    More,
    /// Everything is converted (and the file vacuumed).
    Done,
    /// Some image rows could not be moved (file error, hash mismatch); they stay readable in the
    /// database and the next launch tries again.
    Incomplete,
}

const CHUNK_BATCH: i64 = 16;
const ROW_BATCH: i64 = 4;
const BLOB_BATCH: i64 = 4;

impl Db {
    pub fn storage_migration_step(&mut self) -> Result<Progress> {
        if self.objects.is_none() || self.setting("zstd_migration")?.as_deref() == Some("done") {
            return Ok(Progress::Done);
        }
        self.ensure_zstd_backup()?;
        if self.compress_text_batch()? > 0 {
            return Ok(Progress::More);
        }
        match self.move_blob_batch()? {
            true => Ok(Progress::More),
            false => {
                let left: i64 = self.conn.query_row("SELECT count(*) FROM blobs", [], |r| r.get(0))?;
                self.blob_cursor.clear();
                if left > 0 {
                    tracing::warn!(left, "some images could not be moved to files; they stay in the database");
                    return Ok(Progress::Incomplete);
                }
                self.set_setting("zstd_migration", "done")?;
                self.vacuum_after_migration();
                Ok(Progress::Done)
            }
        }
    }

    /// The pre-migration copy (ADR 0040 pattern): the one the schema gate took, else a new one.
    /// Nothing destructive runs before this returns Ok. It is never deleted by Moe; its path is in
    /// the setting `zstd_backup`.
    fn ensure_zstd_backup(&self) -> Result<()> {
        if self.setting("zstd_backup")?.is_some_and(|p| Path::new(&p).is_file()) {
            return Ok(());
        }
        let Some(root) = self.objects.as_ref().and_then(|o| o.root().parent()) else { return Ok(()) };
        let dir = root.join("backups");
        std::fs::create_dir_all(&dir)?;
        let file = dir.join(format!("moe-pre-zstd-{}.db", now()));
        self.backup_to(&file)?;
        self.set_setting("zstd_backup", &file.display().to_string())?;
        tracing::info!(path = %file.display(), "database copied before the zstd migration");
        Ok(())
    }

    /// Converts up to a batch of legacy TEXT slices and session rows to zstd; returns how many.
    fn compress_text_batch(&mut self) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut n = 0;
        let chunks: Vec<(String, i64, String)> = tx
            .prepare("SELECT key, idx, body FROM session_chunks WHERE typeof(body) = 'text' LIMIT ?1")?
            .query_map([CHUNK_BATCH], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (key, idx, body) in chunks {
            let z = codec::compress(&body)?;
            if codec::decompress(&z)? != body {
                return Err(std::io::Error::other("zstd round trip changed a slice; migration stopped").into());
            }
            n += tx.execute("UPDATE session_chunks SET body = ?3 WHERE key = ?1 AND idx = ?2 AND typeof(body) = 'text'", params![key, idx, z])?;
        }
        let rows: Vec<(String, String)> = tx
            .prepare("SELECT key, transcript FROM sessions WHERE typeof(transcript) = 'text' LIMIT ?1")?
            .query_map([ROW_BATCH], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (key, text) in rows {
            let z = codec::compress(&text)?;
            if codec::decompress(&z)? != text {
                return Err(std::io::Error::other("zstd round trip changed a session row; migration stopped").into());
            }
            n += tx.execute("UPDATE sessions SET transcript = ?2 WHERE key = ?1 AND typeof(transcript) = 'text'", params![key, z])?;
        }
        tx.commit()?;
        Ok(n)
    }

    /// Moves a batch of `blobs` rows to files, deleting a row only after its file was written,
    /// fsynced and read back with the same bytes (and hash). Returns false when no row is left
    /// past the cursor.
    fn move_blob_batch(&mut self) -> Result<bool> {
        let Some(objs) = self.objects.clone() else { return Ok(false) };
        let rows: Vec<(String, String, Vec<u8>)> = self
            .conn
            .prepare("SELECT hash, mime, bytes FROM blobs WHERE hash > ?1 ORDER BY hash LIMIT ?2")?
            .query_map(params![self.blob_cursor, BLOB_BATCH], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let Some(last) = rows.last().map(|r| r.0.clone()) else { return Ok(false) };
        for (hash, mime, bytes) in rows {
            let moved = objs.put(&hash, &mime, &bytes).is_ok() && objs.get_verified(&hash).is_some_and(|back| back == bytes);
            if moved {
                self.conn.execute("DELETE FROM blobs WHERE hash = ?1", [&hash])?;
            } else {
                tracing::warn!(hash, "image not moved to a file; its row stays");
            }
        }
        self.blob_cursor = last;
        Ok(true)
    }

    fn vacuum_after_migration(&self) {
        let size = || self.conn.path().and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len());
        let before = size();
        let r = self.conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);");
        match r.map_err(DbError::from).and_then(|()| self.set_setting("zstd_vacuum", "done")) {
            Ok(()) => tracing::info!(before_bytes = before, after_bytes = size(), objects_bytes = self.objects.as_ref().map_or(0, objects::Objects::size), "database vacuumed after the zstd migration"),
            Err(e) => tracing::warn!(error = %e, "vacuum after the zstd migration failed; the file keeps its free pages"),
        }
    }
}
