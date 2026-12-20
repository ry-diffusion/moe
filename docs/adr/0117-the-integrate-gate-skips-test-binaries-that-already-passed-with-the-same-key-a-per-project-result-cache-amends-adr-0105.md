# The integrate gate skips test binaries that already passed with the same key (a per-project result cache, amends ADR 0105)

Status: accepted
Date: 2026-12-20
Card: #838

## Context

ADR 0105 makes the integrate gate run the whole suite on the merged tree, every time; ADR 0094 skips it only for a tree already tested and ADR 0106 only for a documentation-only merge. A merge that touches `moe-ui` still re-runs the tests of `moe-core`, `moe-db`, `moe-host`, `moe-daemon` and the rest, whose binaries are byte for byte what already passed. The user's words (2026-12-20): "ele n tem memoria dos testes que ja rodou". The gate has no memory of results.

## Decision

1. **The unit is the test binary**, the executable nextest runs (its `binary_id`: `moe-core`, `moe-ui::no_inline_curves`, ...). The integrate's nextest step goes through `scripts/test-cache.py` (same command after `--`). The script lists the binaries (`cargo nextest list --list-type binaries-only`), computes a key for each, and runs nextest with `-E '(<original filter>) & not (binary_id(=a) | binary_id(=b))'` for the ones whose key is in the cache. With every binary skipped it still passes (`--no-tests=pass`).
2. **The key** is the sha256 of: the binary file; every file of its crate (sources, fixtures and goldens, so a changed fixture changes the key even though the binary did not); the data directories tests read across crates (`wit`, `plugins`, `assets`, `scripts`, `bench`, `.config`, `.moe`, the root `Cargo.toml`, `Cargo.lock` and toolchain file); the nextest profile name and the content of `.config/nextest.toml`; the toolchain (`cargo -vV`); the binary id; and the script's version. A change in any of them is a miss.
3. **A binary never enters the cache, and is never skipped, when:** it holds a test of the run-alone group of `.config/nextest.toml` (the override with `threads-required = "num-test-threads"`: clock budgets, process and environment tests; the script reads that filter from the file and asks nextest which binaries match, so a test added to the group is protected without a change here); or its sources reach outside what the key covers (a `CARGO_MANIFEST_DIR/..` path to another crate or the workspace root, `ancestors()`/`parent()` from it, or `target/debug|release`; a path into a shared directory of item 2 is fine). Doubt means run: a source it cannot read, a nextest argument it does not know, no run-alone group in the file, an empty listing, or any failure of the cache logic runs the plain command.
4. **Only a clean pass is recorded.** After a run that exits 0, a binary is written when its JUnit suite (`[profile.full.junit]` in `.config/nextest.toml`, `target/nextest/full/junit.xml`) has at least one test, no failure and no error. **A test that passed in a retry (`flakyFailure`/`flakyError`) never enters the cache**; its binary runs next time. A failed run records nothing.
5. **Where:** the Moe data directory, per project: `<data dir>/gate-cache/<folder>-<fnv hash of the project path>/<key>.json`. Moe exports it as `MOE_GATE_CACHE_DIR` to every gate command (`cache_env`); without it the script uses the same layout under the user data directory. Rotation on every run: entries unused for 30 days go, then the oldest beyond 3000 (a hit refreshes the entry's age). Entries are tiny and can be deleted by hand at any time.
6. **Off:** the project setting `gate_test_cache = false` in `.moe/worktree.toml` (Moe then exports `MOE_GATE_NO_CACHE=1`), or `MOE_GATE_NO_CACHE=1` in the environment of one run. Either runs every binary and still records nothing it did not run.
7. **Report:** the script prints `[test-cache] N test binaries: S skipped by cache, R run` and, at the end, `summary: ... ran, ... skipped by cache, ... run-alone and ... not cacheable always run, ... recorded`, in the gate log and in the `.txt` tail of the run, and the skipped ids.
8. `scripts/test-cache.py` is part of the merged tree, like `scripts/gate-card.sh`; the integrate plan itself still lists the whole command in `.moe/worktree.toml` (read from the base checkout) and a Rust test asserts it. A card that edits the script changes `scripts/`, which is in every key, so the first integrate after such a change runs everything; it cannot make a stale entry match. It could still weaken the script in the same merge, which is the risk of any gate script that lives in the tree (a reviewer reads the diff).

## Options considered

- Skip by crate with the diff (like the card gate): a crate that depends on a changed one is a rebuilt binary anyway, so the binary hash already is the exact "did it change" signal, including changes the diff misses (a lock file bump).
- Key by the git tree of the crate: misses dependencies. The binary hash includes them.
- Skip run-alone binaries too: ruled out by the card, they measure the machine.
- Cache each test: nextest runs a process per test but the binary is what a build changes; per-binary keeps the key small and the filter short.

## Consequences

**Speed:** a merge that changes only `moe-ui` rebuilds `moe-ui` and everything above it (`moe-web-app`, `moe`); the binaries below it (`moe-core`, `moe-db`, `moe-proto`, `moe-host`, ...) keep their hash and are skipped, except those in the run-alone group or reading outside their crate. The measurement is in the card. **Risks:** a build that is not reproducible (embedded paths, timestamps) misses and runs as today, never wrongly hits; a test reading something the key does not cover and the scan does not see (an absolute path, an env var the file system changes) can be skipped while stale: the first answer is `MOE_GATE_NO_CACHE=1`, the lasting one is to add the directory to `SHARED` or to the run-alone group. The listing costs two `cargo nextest list` runs (binaries only, and the run-alone filter). The card gate (profile `card`) is unchanged and records nothing. **Tests:** `scripts/test-cache_test.py` (identical binary same key, changed fixture another key, flaky and failed suites not recorded, rotation, run-alone filter read from the real file, outside-reading scan, filter text) and `cache_env`/real-file tests in `gates.rs`.
