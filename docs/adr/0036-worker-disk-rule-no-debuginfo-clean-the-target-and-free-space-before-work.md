# Worker disk rule: no debuginfo, clean the target when the card leaves building, free space before work

Status: accepted
Date: 2026-12-02
Card: #204

Complements [ADR 0008](0008-worktrees-do-not-share-a-cargo-target.md) and [ADR 0013](0013-projects-declare-worktree-setup-run-archive-scripts-in-moe-w.md); neither is rewritten. Extends the gates of [ADR 0023](0023-gate-auto-heal-is-bounded-by-heal-attempts-and-a-max-heal-at.md).

## Context

The disk filled three times (348 MB, 1.4 GB free) and card #145's integration gates failed with no message for lack of space. `du` shows 7 to 11 GB per worker worktree, but the target is an APFS clone of the main checkout's (ADR 0013), so `du` counts shared blocks: deleting the #192 worktree (7.5 GB in `du`) freed 0.7 GB. What a worker really costs is what it writes after the clone. Sharing one CARGO_TARGET_DIR is still ruled out (ADR 0008).

Measured on 2026-12-02 (see the card note for the full numbers): the main target holds 7.8 GB in `deps` (1.8 GB of binaries and test executables, 1.8 GB rlib, 1.65 GB rmeta that clippy and `check` write apart from the build). A cold-cloned worker build (`cargo build --workspace`) wrote 0.85 GB of new files (df showed 1.55 GB, other workers were writing too) before the disk-space watchdog stopped it at under 1 GB free; 0.33 GB of that were `.o` files that `split-debuginfo=unpacked` leaves next to every crate when debuginfo is on. On three small crates built cold (`test --no-run`), `debug=0` against `line-tables-only` gave 141 MB against 148 MB (-5%) and `.o` files 2.1 MB against 6.0 MB: the debuginfo cut is small, the target deletion (item 2) is what frees the GBs.

## Decision

1. **No debuginfo in worker builds and gates.** Moe sets `CARGO_PROFILE_DEV_DEBUG=0` (was `line-tables-only`) with `CARGO_INCREMENTAL=0`. Workers read panics from the message, not a debugger; the user's own builds keep the profile in Cargo.toml.
2. **The target is deleted when the card leaves building/validating for ready, done or inbox.** Integration runs in the project checkout, not the worktree. Only `target/` of a cargo worktree inside Moe's worktrees root is removed (`clean_target`). A card sent back to building warms its target again: `setup` re-runs when a reused cargo worktree has no `target/` (it is idempotent, ADR 0013).
3. **Space is checked before work.** Autopilot starts no worker and integrates nothing, and `spawn_worker` refuses, when free space on Moe's data volume is below `min_free_gb` of the project's `.moe/worktree.toml`, else a cold worker build (4 GB) plus 2 GB.
4. **A full disk is not a code failure.** A gate run that hits ENOSPC returns "sem espaço em disco: X GB livres". In validating the card goes to needs_you with that note and no heal attempt is counted; on integrate the merge is undone and the card stays ready, so Autopilot retries when there is room.

## Options considered

Sharing the target between worktrees: rejected by ADR 0008. Deleting the target on every lane change: rejected, building and validating still need it. Making clippy reuse the build's artifacts: not possible, clippy writes its own metadata under a different fingerprint; the cut is done by deleting the target after validation. Counting only `du -A`: still counts clones as full size.

## Consequences

A card that returns to building after a failed integration pays one warm-up and rebuilds its crates (sccache helps). The threshold is a guess from a partial measurement: raise `min_free_gb` if workers still hit ENOSPC.
