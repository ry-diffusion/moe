# Conversation text is stored as zstd frames and images as hash-named files (amends ADR 0035's slice body format)

Status: accepted
Date: 2026-12-08
Card: #300

## Context

Card #300. The real moe.db is 199 MB: session_chunks bodies 64.9 MB of JSON, sessions.transcript 15 MB, 211 PNG blobs 93 MB (already compressed), about 15 MB free pages. ADR 0035 left zstd for later; ADR 0002 keeps SQLite the source of truth; ADR 0040 gates schema changes on user_version with a backup; ADR 0044 puts DB access on moe-io. Measured: zstd -3 per slice gives 16.9 MB from 64.9 MB; a trained dictionary saves only about 2 MB more and needs a stored, versioned dictionary, so it was dropped. Zed's thread store uses the same shape (a format marker and zstd level 3).

## Decision

Writers store `session_chunks.body` and `sessions.transcript` as one zstd frame (level 3, per slice, no dictionary) in a SQLite BLOB; the columns keep their TEXT declaration. The marker is the SQLite storage class: TEXT is a legacy uncompressed value and is read as is, a BLOB must start with the zstd magic or the read fails; nothing is guessed. Slice hashes (ADR 0035) are still taken on the uncompressed JSON, so dirty detection is unchanged. Compression and decompression run inside moe-db calls, i.e. on the moe-io / moe-io-read threads (ADR 0044), never on the UI thread.

Images are files at `<data dir>/objects/<first 2 hex of sha256>/<sha256>.<ext>`. A write goes to a temp name in the same directory, is fsynced, renamed, and the directory fsynced; a name that exists therefore holds whole content. Saves write the files before the transaction that references them (a crash leaves an unreferenced file, never a dangling reference); if a file write fails the image goes to the legacy `blobs` table instead. Reads look at the file first and then at `blobs`, forever. GC (the existing Job::Gc, moe-io) now decodes every row and slice, collects the 64-hex hashes they mention, and deletes the unreferenced `blobs` rows and object files (and stale `.tmp-*` files); it aborts without deleting if any value cannot be read.

Schema step 4 -> 5 (appended to MIGRATIONS, ADR 0040 update #306) only sets the setting `zstd_migration` to `pending`. The schema gate's pre-migration copy (`backups/moe-pre-user-version-<secs>.db`) is recorded in the setting `zstd_backup`. The data migration runs in the background (`Job::Migrate` on moe-io, started 20 s after launch, one small batch per job so saves interleave): it first makes sure `zstd_backup` names an existing file (taking `backups/moe-pre-zstd-<secs>.db` if not; failure stops it before anything destructive); then recompresses legacy TEXT slices and session rows, each batch in one transaction after a round-trip check; then moves `blobs` rows to files, deleting a row only after its file was written, fsynced and read back byte-identical with the same sha256. Rows that cannot be moved stay in `blobs` and the migration reports Incomplete and retries at the next launch. When nothing is left it sets `zstd_migration` = `done` and runs one VACUUM, logging sizes. It is resumable at any point: every row is readable in one format or the other after a crash.

Moe never deletes the backup; its path is in the setting `zstd_backup` and in the card note, and it can be removed by hand after a successful launch.

## Options considered

1) Marker column `format` on session_chunks (Zed style): explicit, but needs an ALTER on a 200 MB table's schema and every reader must select it; the SQLite storage class is already an explicit per-value marker that needs no schema change. 2) Magic prefix inside a TEXT value: would need base64 or invalid UTF-8; rejected. 3) One compressed blob per session: a save would rewrite the whole conversation, undoing ADR 0035. 4) A trained zstd dictionary: about 2 MB gain, extra versioned state; rejected. 5) Keep images in blobs: they are already compressed, 93 MB of the DB, and slow VACUUM and backups; files fix that. 6) A cache crate (cacache): std::fs is enough. 7) Blocking migration at open: would delay start by seconds on a big DB; background batches chosen.

## Consequences

DB goes from 199 MB (+16 MB WAL) to about 30 MB, images move to about 99 MB of files under objects/ (measured on a copy). Downgrade: a build before this ADR reads a BLOB in a TEXT column as an error, so migrated or newly saved sessions fail to load, and images stored as files are missing; the way back is the backup named in `zstd_backup` (replace moe.db, delete its -wal/-shm, run the old build); anything saved after the upgrade is lost by that. The release notes must say so; if downgrades matter, ship a reader-only build first. Reads accept both formats and both image locations forever, so the migration can stop at any time. Anything that reads moe.db or session_chunks directly must decompress BLOB values and look in objects/ (only moe-db does today; the backboard plugin opens it through moe-db). Backups (VACUUM INTO) copy only the DB, not objects/: a restore from one needs the objects directory too, which GC never removes while a session references it. GC now reads every slice (about 100-200 ms for the real DB, on moe-io, 3 minutes after launch).
