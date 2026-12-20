# A crate's integration tests build as one test binary, except run-alone and outside-reading ones (amends ADR 0008, 0036, 0072)

Status: accepted
Date: 2026-12-20
Card: #820

## Context

Measured on 2026-12-20 with the unshared-bytes rule of ADR 0072: a Moe worker target holds 3.8 to 5.3 GB of its own bytes, the integrate target 6.7 GB. Of card #817's 4.1 GB in debug/build, 2.1 GB is moe-host alone: 37 integration test files under crates/moe-host/tests, each its own test binary of ~60 MB that statically links moe-host and every dependency, plus 18 such binaries in moe-daemon. Every `cargo nextest run -p moe-host` in a worker, every card gate and every integrate links all of them, which is also a large share of the wall time of a small change. The APFS clone of ADR 0011/0013 already shares compiled dependencies; these binaries are rebuilt per worktree because they depend on the worktree's own crates.

## Decision

1. The integration tests of moe-host and moe-daemon live in tests/it/ (one module per former file, tests/it/main.rs lists them), so each crate links one test binary instead of 33 and 16. Test names gain the former file name as module prefix (spawn_533::name).
2. A file stays its own binary only when the test cache of ADR 0117 could not keep it: a test in nextest's run-alone group (moe-host quit_506 and mailbox_506, moe-daemon daemon.rs) sources that read outside the crate or target/ (pre_card500_db, snapshot_ui_816), or a file that re-runs its own binary by file name with an `--exact` test filter (moe-daemon ports_607). Otherwise one uncacheable module would make the whole merged binary always run.
3. A new integration test file goes in tests/it/ and is added to main.rs, unless rule 2 applies.
4. nextest filters that named a merged binary now name its module: `test(/^quit_506::/)` style; `binary(...)` only for the files kept apart.
5. ADR 0008 is unchanged: every worktree keeps its own target; nothing is shared. ADR 0036 and 0072 keep their rules; their per-target cost drops. No per-project flag: nothing is shared, and git revert restores the old layout.

## Options considered

(a) sccache with a capped local cache: ADR 0089 keeps it off, and it caches compiled crates, not linked test binaries, which are the cost here. (b) Clone the develop target at spawn: already done by scripts/worktree-setup.sh since ADR 0013. (c) incremental=false and the unit-hash prune: already in place (ADR 0072). (d) Delete the worker target when the card goes to validating: the card gate builds in the worktree's target, so it would rebuild cold. A shared CARGO_TARGET_DIR between worktrees: ruled out by ADR 0008. Merging every file including run-alone ones: simpler, but it makes the merged binary uncacheable under ADR 0117.

## Consequences

Each target needs about 2 GB less for moe-host test binaries and a test build links 2 binaries per crate instead of dozens. Under plain `cargo test` (the fallback when nextest is missing) the merged modules run as threads of one process, so tests that set env vars or the cwd can race; the gates and workers run nextest, which runs each test in its own process. The test cache of ADR 0117 keys the merged binary as one unit, which changes little because every former binary already linked the whole crate.
