# Integrate gates build in a Moe-private cargo target

Status: accepted
Date: 2026-12-05
Card: #249

Extends [ADR 0036](0036-worker-disk-rule-no-debuginfo-clean-the-target-and-free-space-before-work.md) (not rewritten): its items 1 (debug=0, no incremental) and 3 (free-space floor) stay and apply here; item 2 gains one more directory. Complements [ADR 0008](0008-worktrees-do-not-share-a-cargo-target.md): this is not a target shared between worktrees.

## Context

Integrate merges into the user's checkout and runs minutes of cargo gates there, so they shared `target/` with bundle.sh and the user's own cargo. Cargo blocks the second one ("Blocking waiting for file lock on build directory") in either direction, and the gate output was not in moe.log.

## Decision

1. **Integrate gates set `CARGO_TARGET_DIR`** to `<data dir>/integrate-targets/<project>-<hash>` (`integrate_target_dir`), for every command of the gates (one shell invocation, so one env), together with the ADR 0036 env (`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_INCREMENTAL=0`). Only cargo projects. The directory is persistent so the next integrate is warm. Gates in worker worktrees (validating) are unchanged and keep their own `target/`; bundle.sh and the user's cargo keep the project's `target/`.
2. **Cleanup.** It is outside `worktrees/`, so `clean_target` never touches it. It is deleted (`clean_integrate_target`) when an integrate stops for a full disk, so the room comes back; the next integrate builds cold. A project's directory is otherwise kept. [ADR 0039](0039-moe-sweeps-stale-cargo-targets-left-in-tmp.md)'s sweep does not cover it, on purpose: that sweep only looks at `moe-*` directories under the temp roots, and deleting this one by age would throw away the warmth that is its purpose. The cost is bounded: one directory per project that has integrated, reclaimed on ENOSPC, and counted in the integrate floor (item 3).
3. **Free-space floor.** The integrate floor is the ADR 0036 floor (`min_free_gb`, else 4+2 GB) plus a cold-build allowance (4 GB) while the private dir does not exist yet. The integrate checks both volumes (checkout and Moe's data dir) and uses the smaller free value; the ENOSPC retry rule compares against that same value.
4. **Gate output is logged** to moe.log (last 40 lines, info on pass, warn on failure).

## Consequences

One more target per project on disk, warm (several GB for this repo) and only reclaimed on ENOSPC or by hand. The first integrate after it is created or cleaned is a cold build.
