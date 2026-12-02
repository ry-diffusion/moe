# Session transcripts are stored in hashed slices (session_chunks)

Status: accepted
Date: 2026-12-02
Card: #202

## Context

Card #202. Every save of a session (turn end, start, archive) rewrote the whole transcript as one JSON blob in sessions.transcript. Today's orchestrator is 6.8 MB and another coordinator 4.5 MB; moe.db is 199 MB with a 77 MB WAL, and the checkpoint writes the same bytes again. With several workers ending turns, macOS reported 2147 MB written in 567 s (3.8 MB/s, Moe_2026-12-02-171134 .diag), and the writer held SQLite's write lock for hundreds of ms per save (about 950 ms for a 9 MB row in a debug build), which is a candidate for the main-thread stall when a board_move writes at the same time. The main-thread copy of the transcript is cheap (4 ms for 9 MB) and transcript_rows is under 1 ms, so they were not the cause. ADR 0002 keeps SQLite as the source of truth and left compression for later.

## Decision

A session's items are stored in the table session_chunks(key, idx, body) in slices of 50 items (JSON arrays); sessions.transcript keeps only the rest of the transcript (usage, title, commands...). The writer thread remembers a hash per slice and, in one transaction with the row and the image blobs, writes only the slices that changed and deletes slices past the new end. Before the first save in slices, moe.db is copied once to data_dir()/backups/moe-pre-chunks-<unix seconds>.db (VACUUM INTO; the setting chunks_backup records it); if the copy fails nothing is migrated and saves stay inline with a warning. On load, when a session has inline items and slices, the source with more items wins (a tie goes to the row, the newer write). Old inline rows load as before and migrate at their next save.

## Options considered

1) Keep the whole row per save: simplest, but 6-9 MB written per turn end plus the WAL checkpoint; this is the 3.8 MB/s. 2) Debounce saves on the writer: rejected, saves are not per event so it merges little, and it loses up to the wait window in a crash, against ADR 0002 ("counts only once written"). 3) Slices with per-slice hashes (chosen): a save with one new item writes about 1.3 KB instead of the whole row (159 KB to 1.3 KB in the test), no data held back. Also considered and left for later: zstd of the rows (ADR 0002), an append-only item log.

## Consequences

Disk and write-lock time per save drop to the changed slices; the first save of each session per run still writes all of its slices once (hashes are in memory). Downgrade: an older build reads a migrated session's row with no items; the pre-chunks backup is the way back, and if the older build saves the row inline, the new build's longer-source rule keeps whichever has more items (an older build that truncates the list loses to stale slices). Deleting a session deletes its slices; gc_blobs counts images referenced from slices as well as from rows; archiving rewrites only the row. Anything that reads sessions.transcript directly must also read the slices (only store.rs does today). A corrupt slice makes the session unreadable like a corrupt row: the original text, slices included, is backed up under corrupt-transcripts.
