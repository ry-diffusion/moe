//! What each Host keeps of a conversation that goes to another computer (MOE-1610, ADR 0238, docs/state-machines/move.md). A row is one side
//! of a move; the conversations it locks are read from here. Every write is on the disk before it returns: a proof leaves after it.

use rusqlite::{OptionalExtension as _, Row, params};

use crate::{Db, Result, SessionRow, codec, now};

/// The side of the origin, and the one of the destination.
pub const OUT: &str = "out";
pub const IN: &str = "in";

pub const PACKING: &str = "packing";
pub const PACKED: &str = "packed";
pub const MOVED: &str = "moved";
pub const SETTLED: &str = "settled";
pub const ARRIVING: &str = "arriving";
pub const WAITING: &str = "waiting";
pub const OPEN: &str = "open";
pub const UNDONE: &str = "undone";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Move {
    /// The same on both sides.
    pub id: String,
    /// [`OUT`] or [`IN`].
    pub side: String,
    /// The key the conversation has here.
    pub session_key: String,
    /// The one it has on the other computer; empty while it is not known.
    pub other_key: String,
    pub state: String,
    /// The Host's own JSON.
    pub body: String,
    /// Files of it may still be on the disk.
    pub leftovers: bool,
    pub started: i64,
    pub updated: i64,
}

// One conversation leaves once: a second move of it may begin only after the first was undone.
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS moves(
  id TEXT NOT NULL, side TEXT NOT NULL, session_key TEXT NOT NULL, other_key TEXT NOT NULL DEFAULT '', state TEXT NOT NULL,
  body TEXT NOT NULL DEFAULT '{}', leftovers INTEGER NOT NULL DEFAULT 0, started INTEGER NOT NULL, updated INTEGER NOT NULL,
  PRIMARY KEY(id, side));
CREATE UNIQUE INDEX IF NOT EXISTS moves_one_way_out ON moves(session_key) WHERE side = 'out' AND state <> 'undone';
";

const SELECT: &str = "SELECT id, side, session_key, other_key, state, body, leftovers, started, updated FROM moves";

fn row(r: &Row<'_>) -> rusqlite::Result<Move> {
    Ok(Move { id: r.get(0)?, side: r.get(1)?, session_key: r.get(2)?, other_key: r.get(3)?, state: r.get(4)?, body: r.get(5)?, leftovers: r.get(6)?, started: r.get(7)?, updated: r.get(8)? })
}

impl Db {
    /// One transaction that is on the disk when this returns, whatever the connection does for the other writes (ADR 0040).
    fn on_the_disk<T>(&mut self, f: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<T>) -> Result<T> {
        let was: i64 = self.conn.query_row("PRAGMA synchronous", [], |r| r.get(0))?;
        // macOS answers an fsync before the disk has it; the other systems ignore this.
        self.conn.execute_batch("PRAGMA synchronous = FULL; PRAGMA fullfsync = 1;")?;
        let done = (|| {
            let tx = self.conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let r = f(&tx)?;
            tx.commit()?;
            Ok(r)
        })();
        self.conn.execute_batch(&format!("PRAGMA synchronous = {was}; PRAGMA fullfsync = 0;"))?;
        done
    }

    /// Begins a side of a move. False when it began already, or when the conversation is leaving or gone in another one.
    pub fn move_start(&mut self, m: &Move) -> Result<bool> {
        self.on_the_disk(|tx| {
            if m.side == OUT && tx.query_row("SELECT 1 FROM sessions WHERE key = ?1", [&m.session_key], |_| Ok(())).optional()?.is_none() {
                return Ok(false);
            }
            let n = tx.execute(
                "INSERT OR IGNORE INTO moves(id, side, session_key, other_key, state, body, leftovers, started, updated) VALUES(?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7)",
                params![m.id, m.side, m.session_key, m.other_key, m.state, m.body, now()],
            )?;
            Ok(n == 1)
        })
    }

    /// From one of `from` to `m.state`, with the key and the body of `m`. False, and nothing changes, when it is in none of them.
    pub fn move_step(&mut self, from: &[&str], m: &Move) -> Result<bool> {
        self.on_the_disk(|tx| step(tx, from, m))
    }

    /// The conversation that arrived, whole, and the move that waits for the proof, or neither.
    pub fn move_arrived(&mut self, m: &Move, s: &SessionRow, slices: &[String], blobs: &[(&str, &str, &[u8])]) -> Result<bool> {
        let in_rows = self.put_objects(blobs);
        let slices = slices.iter().map(|b| codec::compress(b)).collect::<std::io::Result<Vec<_>>>()?;
        self.on_the_disk(|tx| {
            if !step(tx, &[ARRIVING], m)? {
                return Ok(false);
            }
            for (hash, mime, bytes) in &in_rows {
                tx.execute("INSERT OR IGNORE INTO blobs(hash, mime, bytes, created_at) VALUES(?1, ?2, ?3, ?4)", params![hash, mime, bytes, now()])?;
            }
            for (i, body) in slices.iter().enumerate() {
                tx.execute("INSERT INTO session_chunks(key, idx, body) VALUES(?1, ?2, ?3)", params![s.key, i as i64, body])?;
            }
            Self::insert_session(tx, s)?;
            Ok(true)
        })
    }

    /// The destination lets go of a conversation that waits: it and the move end together.
    pub fn move_dropped(&mut self, m: &Move) -> Result<bool> {
        self.on_the_disk(|tx| {
            if !step(tx, &[WAITING], m)? {
                return Ok(false);
            }
            for sql in ["DELETE FROM session_tokens WHERE key = ?1", "DELETE FROM session_chunks WHERE key = ?1", "DELETE FROM sessions WHERE key = ?1"] {
                tx.execute(sql, [&m.session_key])?;
            }
            Ok(true)
        })
    }

    /// An arrival that did not come to an end is as if it never was.
    pub fn move_forget(&mut self, id: &str) -> Result<bool> {
        self.on_the_disk(|tx| Ok(tx.execute("DELETE FROM moves WHERE id = ?1 AND side = 'in' AND state = 'arriving'", [id])? == 1))
    }

    /// Nothing of it is on the disk any more.
    pub fn move_clean(&self, id: &str, side: &str) -> Result<()> {
        self.conn.execute("UPDATE moves SET leftovers = 0 WHERE id = ?1 AND side = ?2", [id, side])?;
        Ok(())
    }

    pub fn move_of(&self, id: &str, side: &str) -> Result<Option<Move>> {
        Ok(self.conn.query_row(&format!("{SELECT} WHERE id = ?1 AND side = ?2"), [id, side], row).optional()?)
    }

    /// Every side of a move, the oldest first.
    pub fn moves(&self) -> Result<Vec<Move>> {
        Ok(self.conn.prepare(&format!("{SELECT} ORDER BY started, id, side"))?.query_map([], row)?.collect::<rusqlite::Result<_>>()?)
    }
}

fn step(tx: &rusqlite::Transaction<'_>, from: &[&str], m: &Move) -> Result<bool> {
    let Some(is) = tx.query_row("SELECT state FROM moves WHERE id = ?1 AND side = ?2", [&m.id, &m.side], |r| r.get::<_, String>(0)).optional()? else { return Ok(false) };
    if !from.contains(&is.as_str()) {
        return Ok(false);
    }
    tx.execute("UPDATE moves SET state = ?3, other_key = ?4, body = ?5, updated = ?6 WHERE id = ?1 AND side = ?2", params![m.id, m.side, m.state, m.other_key, m.body, now()])?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(id: &str, key: &str) -> Move {
        Move { id: id.into(), side: OUT.into(), session_key: key.into(), state: PACKING.into(), body: "{}".into(), ..Move::default() }
    }

    fn with_session(key: &str) -> Db {
        let db = Db::memory().unwrap();
        db.save_session(&SessionRow { key: key.into(), agent: "claude".into(), transcript: "{}".into(), ..SessionRow::default() }).unwrap();
        db
    }

    #[test]
    fn a_conversation_leaves_once_and_again_only_after_it_was_undone() {
        let mut db = with_session("k");
        assert!(!db.move_start(&out("0", "nobody")).unwrap(), "there is no such conversation");
        assert!(db.move_start(&out("1", "k")).unwrap());
        assert!(!db.move_start(&out("2", "k")).unwrap(), "two that ask: one begins");
        assert!(!db.move_start(&out("1", "k")).unwrap());
        assert!(db.move_step(&[PACKING], &Move { state: UNDONE.into(), ..out("1", "k") }).unwrap());
        assert!(db.move_start(&out("2", "k")).unwrap());
        assert!(db.move_step(&[PACKING], &Move { state: MOVED.into(), ..out("2", "k") }).unwrap());
        assert!(!db.move_start(&out("3", "k")).unwrap(), "what moved does not leave from here again");
    }

    #[test]
    fn a_step_is_taken_from_where_it_may_and_leaves_the_rest_as_it_was() {
        let mut db = with_session("k");
        db.move_start(&out("1", "k")).unwrap();
        let moved = Move { state: MOVED.into(), other_key: "there".into(), body: "{\"a\":1}".into(), ..out("1", "k") };
        assert!(!db.move_step(&[PACKED], &moved).unwrap());
        assert_eq!(db.move_of("1", OUT).unwrap().unwrap().state, PACKING);
        assert!(!db.move_step(&[PACKING], &Move { side: IN.into(), ..moved.clone() }).unwrap(), "the other side has its own row");
        assert!(db.move_step(&[PACKING, PACKED], &moved).unwrap());
        let is = db.move_of("1", OUT).unwrap().unwrap();
        assert_eq!((is.state.as_str(), is.other_key.as_str(), is.body.as_str(), is.leftovers), (MOVED, "there", "{\"a\":1}", true));
        db.move_clean("1", OUT).unwrap();
        assert!(!db.moves().unwrap()[0].leftovers);
    }

    #[test]
    fn what_arrives_comes_whole_with_its_move_or_not_at_all() {
        let mut db = Db::memory().unwrap();
        let arriving = Move { id: "1".into(), side: IN.into(), session_key: "new".into(), state: ARRIVING.into(), ..Move::default() };
        let waiting = Move { state: WAITING.into(), ..arriving.clone() };
        let s = SessionRow { key: "new".into(), agent: "codex".into(), title: "door".into(), transcript: "{}".into(), ..SessionRow::default() };
        let slices = ["[1]".to_string(), "[2]".to_string()];
        assert!(!db.move_arrived(&waiting, &s, &slices, &[]).unwrap(), "nothing was arriving");
        assert!(db.sessions().unwrap().is_empty());
        assert!(db.move_start(&arriving).unwrap());
        assert!(db.move_arrived(&waiting, &s, &slices, &[]).unwrap());
        assert_eq!(db.transcript_parts(&["new".into()]).unwrap(), [("new".to_string(), "{}".to_string(), slices.to_vec())]);
        assert!(!db.move_forget("1").unwrap(), "only an arrival is forgotten");
        assert!(db.move_dropped(&Move { state: UNDONE.into(), ..arriving.clone() }).unwrap());
        assert!(db.sessions().unwrap().is_empty() && db.all_chunks().unwrap().is_empty());
        assert_eq!(db.move_of("1", IN).unwrap().unwrap().state, UNDONE);
    }

    /// The other writes stay as fast as ADR 0040 left them.
    #[test]
    fn a_write_of_a_move_gives_the_setting_of_the_connection_back() {
        let dir = moe_tmp::TempPath::dir("moe-1610-sync");
        let mut db = Db::open(&dir.join("moe.db")).unwrap();
        let of = |db: &Db| db.conn.query_row("PRAGMA synchronous", [], |r| r.get::<_, i64>(0)).unwrap();
        let before = of(&db);
        assert!(!db.move_start(&out("1", "nobody")).unwrap());
        assert_eq!((before, of(&db)), (1, 1));
    }
}
