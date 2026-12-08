# DB access goes through the moe-io thread

Status: accepted
Date: 2026-12-08
Card: #301

## Context

The UI thread calls store::read and store::with synchronously. Writes wait up to busy_timeout (5 s) behind the writer; the log shows main-thread stalls of 100+ ms and heartbeat gaps up to 63 s. ADR 0040 gives reads a read-only connection; this ADR changes who uses the connections, not that rule.

## Decision

The writer thread is renamed "moe-io" and is the owner of the writer connection. store::call(what, closure) queues a closure on it, in order after every save and delete, and returns a future the UI awaits on the gpui executor. store::read_async runs reads on a second thread, "moe-io-read", that owns the read-only connection of ADR 0040, so a long write never delays a read. Every op logs what, ms and queue wait; an op or wait over 250 ms raises a "slow IO" toast until 10 s pass without one. A call is an ordering barrier for save coalescing. Quit calls store::flush, which drains the queue. The sync store::read/with stay until each UI call site is migrated (later phases), then the UI thread stops using them; background threads may keep them. Schema unchanged.

## Options considered

One thread for reads and writes: simpler, but a big save would delay reads. A pool of readers: more threads for no gain. Keeping sync calls on the UI thread: the stalls remain.

## Consequences

Call sites on the UI thread become async (cx.spawn + await) and see results one tick later. Ordering of writes is the queue's order. Quit must flush. Remaining phases: move UI hot paths, the remaining call sites, then name all std::thread::spawn and add the clippy lint.

### Update (card #302): db_op spans, rolling stats and the "Slow I/O" indicator

`iostats::run` wraps every op of `moe-io`, `moe-io-read` and a sync `store::with`/`read` from another thread in a `db_op` span (what, thread, queue_ms, run_ms, bytes/rows when known): DEBUG normally, WARN when queue + run pass 500 ms (`SLOW_OP`). The last 200 ops per thread stay in memory (p50/p95, slowest labels). The 250 ms one-shot toast (`store::slow_io`, `sync_slow_io_toast`, key `slow-io` as a toast) is replaced by a title-bar indicator: on when the p95 of queue + run over the last 30 s is above 2 s, or a queued job has waited more than 5 s; off only after 30 s with p95 under 1 s and nothing stuck. Clicking it opens a popover with the slowest labels (ms, count). It reads memory only, on the plugin tick. The constants are named in `iostats.rs`. Setting `io_warning` (Settings, "Slow I/O warning") gates it and is **off by default** until the thresholds are checked on a real slow disk.

Removed log messages (one path now): "slow database operation (lock or busy wait)" and "slow database read" (>100 ms, in `store::with`/`read`), and "slow IO" / "database op" from `note_io`. Search the log for "slow database op" (WARN) or the `db_op` span (DEBUG) instead. Log volume: one DEBUG line per op, the same count as the old `note_io` debug line.

### Update (card #333): quit saves only what changed, rows in one transaction

Measured on a restart: 894 `save session row` ops queued behind one 5.2 MB `save session`, about 11 s from first save to the new process. Now `store::save_dirty` (quit, restart and the MCP/autopilot `save_all`) keeps a fingerprint per session of what its last save sent (`LAST`: row columns plus the transcript header; the items are compared with `SENT`). Unloaded sessions whose row changed go in ONE `store::call` (`Db::update_session_rows`, one transaction, writes a row only when a column differs, all or nothing) queued first; each changed loaded session then goes as a full snapshot, whose unchanged slices the writer still skips (ADR 0035/0045), in its own transaction, so a big transcript never sits in the row transaction nor ahead of it. Fingerprints are recorded optimistically and dropped when a save fails or a session is deleted, so a failed or interrupted quit leaves the session dirty for the next one. `store::flush` still drains before exit. One log line, `quit save done` (ms, sessions, row_writes, full_saves). Switch back to saving every session whole: env `MOE_QUIT_SAVE_ALL=1` or setting `quit_save_all` = `1` (remove after one release).

### Update (card #335): a restart saves each session once, and a full save of unchanged slices is not re-encoded

Measured on a restart after #333: `quit save done ms=5358`, almost all of it the 22M-token orchestrator session saved twice (1.7 s and 2.2 s for ~93 KB written). Two causes. (1) `restart_app` (MCP) and the autopilot called `save_all` and then `restart` called `save_sessions`, so a session that changed in between was saved again; the earlier calls are gone, `restart` / `save_sessions` is the only save of a quit. (2) The writer's full save serialized and hashed every slice and, worse, re-hashed (twice) and re-checked every image file of the whole transcript on every save (`objects.put`). The quit save is now `Snapshot::Hinted`: the whole transcript (still complete, so nothing depends on earlier saves) plus, per slice, whether the main thread's `SENT` copy says it changed. The writer skips encoding, hashing and image writes for a slice that is not dirty AND whose hash it holds; any other slice is encoded as before, so lost or stale state costs time, never data. Coalescing marks slices of a skipped earlier partial save dirty in the later hinted save (and the reverse), so the hint cannot keep a stale slice. Slices past the new end are still deleted (`DELETE ... idx >= total`). Test: 20k items with images, one appended, full-saved in about 2 ms (104 ms before) in debug; round trip of full save then load equals the transcript. Not changed: `MOE_QUIT_SAVE_ALL`, retry-on-failure (a failed save drops `SENT`/`LAST`, so the next hint is "all dirty").

Restoring from the pre-chunks backup (ADR 0035): `backups/moe-pre-chunks-<unix seconds>.db` in the data dir is a whole copy of moe.db from before slices. Quit Moe, move moe.db and its `-wal`/`-shm` aside, copy the backup to `moe.db`, start an old build (or this one: it re-migrates at the next save). Anything saved after the backup is lost; the backup does not hold `objects/` image files, which Moe never deletes while referenced.
