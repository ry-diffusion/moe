# Real disk cost of builds: unshared bytes, one effective debug profile, pruning of old unit hashes (amends ADR 0041, 0036, 0056)

Status: accepted
Date: 2026-12-13
Card: #573

## Context

Measured on 2026-12-13: `du` of a worker target (#571: 16 GB) counts the APFS clone blocks in full, while its really new units were about 2.3 GB (257 of 1930 units in target/debug/build). Deleting #563's target (20 GB in du) freed about 9 GB. The biggest real cost is the private integrate target of ADR 0041 (19 GB: debug + wasm32 + x86_64-linux), and the checkout's target/ (14 GB) piles several hashes per package (534 package dirs in build/) which every clone carries. The profiles also differ: gates set CARGO_PROFILE_DEV_DEBUG=0 (ADR 0036), the worker prompt said line-tables-only, bundle.sh used the Cargo.toml profile with incremental on, so the checkout's workspace units never match the ones the gates build.

## Decision

1. **Real cost is the unshared bytes.** A clone's files that keep the size and mtime of the same path in the origin target/ are shared blocks (`cp -cRp` keeps the mtime); `unshared_bytes` sums the rest. The Autopilot default floor (no `min_free_gb`) uses the largest unshared size measured on a live worker target, clamped between 1 GB and the 4 GB cold cost, plus the 2 GB margin. `min_free_gb`, when set, keeps its ADR 0036 meaning unchanged.
2. **The integrate target is born as a clone** of the checkout's target/ (already so since card #249 follow-ups, now with `-p` so mtimes and fingerprints hold, and with the cloned `incremental/` dirs dropped). It is not `worktree-setup.sh`: the integrate runs at the checkout's own path, so workspace fingerprints stay valid and are kept. The separation of ADR 0041 stands (its own CARGO_TARGET_DIR, bundle.sh and the user's cargo do not block). The wasm32 and x86_64-linux units are not in the checkout's target, so they are cold once.
3. **Pruning old unit hashes.** In a target, per package, the newest 3 hashes always stay (a package has a lib, a build-script pair and a test unit alive at once); any other hash whose newest file is older than 2 days (any age when urgent; measured on 2026-12-13 a 7-day rule found 0 GB because every hash was rebuilt within the week, 1 day found 8 GB in the integrate target) is a candidate (`deps/`, `build/`, `.fingerprint/`, any profile/triple). Applied only to worker worktree targets (not being deleted) and integrate targets, never while a build is alive (ADR 0056 item 3 checks) and never in an integrate-busy window. The user's checkout target/ and bundle.sh output are never pruned: they are only listed in the dry run. The prune first ships as a dry run: it logs candidates and sizes and deletes nothing until MOE_PRUNE_UNITS=1 is set, after the user has seen the list.
4. **One effective debug profile.** bundle.sh (debug profile only), the worker prompt and the gates all use CARGO_INCREMENTAL=0, CARGO_PROFILE_DEV_DEBUG=0 and RUSTC_WRAPPER=sccache when present (each respects a value already in the environment). The release profile of bundle.sh is untouched.

## Options considered

Counting `du -A` or st_blocks: still counts clones in full. Asking APFS for shared extents: no public API. Pruning the checkout target too: needs the user's approval, so listed only. Running worktree-setup.sh for the integrate clone: drops workspace fingerprints that are valid at the same path.

## Consequences

The user's own debug app builds from bundle.sh lose line tables for the workspace crates (override with the environment variable). Worker and checkout units finally share hashes, so clones are reused more. A target older than its newest hash by 7 days loses the extra hashes, which costs one rebuild if something needs them.
