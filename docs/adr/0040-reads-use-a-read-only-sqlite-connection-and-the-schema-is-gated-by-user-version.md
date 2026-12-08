# Reads use a read-only SQLite connection; the schema is gated by user_version

Status: accepted
Date: 2026-12-05

## Context

`store::with` held one global mutex around one connection for the whole closure, including SQLite's 5 s busy wait. When a write through it (heartbeat, log, set_setting) met the writer thread's transaction it waited with the mutex held, and every UI read queued behind it: 534 "slow database operation" log lines, and on 12-04 `cards` waited 38 s. In WAL, readers never block on the writer. Every `Db::open` also re-ran the whole schema and two ALTERs that fail on every open, and the WAL grew to 77 MB.

## Decision

Refines ADR 0002 (SQLite stays the source of truth; one file, WAL); it changes only the access model inside the app.

- `store::read` runs queries (cards, card, events, settings, frames, council, sessions load) on a second, read-only connection (`Db::open_read_only`) with its own mutex. `store::with` stays for writes on the shared connection and keeps `busy_timeout` 5 s. If the read-only connection cannot open, `read` falls back to `with`.
- `PRAGMA user_version` gates the schema and the column additions (`profile_id`, `heal_attempts`): they run once, in a `BEGIN IMMEDIATE` transaction, and only add a column that is missing. A database that already holds sessions is copied to `backups/moe-pre-user-version-<secs>.db` before its first gated open (the ADR 0035 pattern). This covers every `Db::open`, including the backboard plugin's.
- Every writable connection sets `synchronous=NORMAL` and `journal_size_limit` 16 MB.

## Consequences

Reads never wait for writes. A read sees only committed data, which is all the callers had before.

`synchronous=NORMAL` with WAL: commits are not fsynced one by one. A crash of the app loses nothing; a power loss or OS crash may lose the last few seconds of commits but cannot corrupt the file. Sessions are saved at each turn end, so this loses at most the last turn's save.

Future schema changes bump `SCHEMA_VERSION` and add their step in `Db::migrate`.

Schema 2 adds `cards.agent_secs` (card #273): the seconds of the card's worker and reviewer turns, summed at each turn end and exposed to plugins by `board.work`. It went through this gate (backup, then `add_column`).

### Update (card #306): migrations are an ordered list

`SCHEMA_VERSION` is no longer a hand-picked constant: `MIGRATIONS` in `moe-db` is an ordered slice and `MIGRATIONS[i]` takes a database from version i to i+1, so `SCHEMA_VERSION = MIGRATIONS.len()`. A new schema change appends one entry at the tail; never edit, reorder or remove an entry. Two branches that both append conflict textually on the tail, and the right resolution is to keep both, in merge order. Each step must be idempotent. The backup and the single `BEGIN IMMEDIATE` transaction are unchanged; `user_version` is stamped after each step inside it.

Rollback: before the first gated open of a database holding data, it is copied to `<data dir>/backups/moe-pre-user-version-<secs>.db`. To roll back, quit Moe, replace `moe.db` (and delete its `-wal`/`-shm` files) with that copy, and run the previous build.
