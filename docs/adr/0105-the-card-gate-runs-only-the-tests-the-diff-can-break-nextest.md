# The card gate runs only the tests the diff can break (nextest, reverse deps), and the integrate gate is its own phase that always runs everything (amends ADR 0093 and ADR 0094)

Status: accepted
Date: 2026-12-18
Card: #736

## Context

A gate of a Moe card ran `cargo test --workspace`, clippy for the whole workspace, the wasm and linux checks, and the integrate ran all of it again on the merged tree (ADR 0093, 0094). Recorded gate runs (moe.log, "gate steps", 2026-12-18, warm card targets): test step 3-6 min when the machine is idle and up to 18 min under load; the whole gate 8-20 min. Two layout tests (`characterization::frame_691`, `panels_703`) fail now and then for no reason of the change and send the card back. `.moe/worktree.toml` had one plan for both phases, so the card gate could not be lighter than the integrate. The task's text called the `cargo test -p moe-daemon` step a duplicate; it is not (ADR 0093 item 5: `--workspace` unifies `moe-host/test-support` into the daemon, and its process tests need a build without it), so the step stays, but the workspace test step no longer runs the daemon's tests a second time.

## Decision

1. **cargo-nextest** runs the tests, with `.config/nextest.toml`: profiles `card` and `full` (and `default`), a test group `headless-ui` (max 2 threads) for `characterization::` tests, and `retries = 1` only for the two known flakes, with the flaky report on (`final-status-level = "flaky"`) so a retry that passes is still printed. The conventions for module-name "tags" are in docs/testing.md.
2. **The card gate is selected by impact.** `scripts/affected.py` maps `git diff` (against the merge-base with the base branch, including uncommitted and untracked files) to workspace crates with `cargo metadata`, and adds the reverse dependencies. `scripts/gate-card.sh <step>` turns that into: nextest `-E 'rdeps(..)'` with profile `card`; clippy `-p <affected> --all-targets`; the wasm check only if a touched crate is in the tree of the wasm crates; the linux check only if a touched crate is in the tree of `moe-host`/`moe-daemon`; the daemon step only if the daemon is affected; a docs-only diff runs nothing.
3. **When in doubt, everything.** A file outside every crate that is not documentation (root manifests, lock file, toolchain, `.moe/`, `.config/`, `.github/`, `scripts/`, `wit/`, `assets/`, `plugins/`), a failed `git diff` or `cargo metadata`, a missing base ref, an unknown or empty answer: the whole suite with profile `full`. Tests cover each case (`scripts/affected_test.py`, `scripts/gate-card.test.sh`).
4. **The integrate is a phase.** Moe exports `MOE_GATE_PHASE=card|integrate` to every gate command (`GatePhase`, `GateConfig::read` vs `read_integrate`), and `.moe/worktree.toml` has a new key `integrate_gate_steps` (same shape as `gate_steps`, read from the base checkout before the merge, as ADR 0093 item 6 and ADR 0094 already do). Absent, the integrate uses `gate_steps` with `MOE_GATE_PHASE=integrate`, which `gate-card.sh` answers with the whole suite. Moe's own file writes the integrate plan out in full (clippy `--workspace`, wasm, linux, nextest `full`, daemon, bins), not through the script, so a card cannot weaken it by editing the script. A Rust test reads the real file and asserts that. ADR 0094 is untouched: an integrate whose merged tree equals the tree a card gate passed still skips its gate; what changes is that a card gate on a subset no longer proves "the whole suite passed on this tree", so item 3 of ADR 0094 (the skip) now holds only when that card gate ran in `full` mode. **See the follow-up in Consequences.**
5. `gate_steps_on = false` returns to the single `gates` command (the old chain), kept as the fallback.

## Options considered

- Keep `cargo test` and only split the plan: no per-test retry, no groups, no filter by crate; the test step stays the longest.
- `cargo test -p <crates>` with the affected list: gives the saving but not the flaky report, the group or the retry, and has no `rdeps` filter that the tool itself checks.
- Tag tests with `#[ignore]`/features: renames or edits every test and changes what a plain `cargo test` does; module-name filters need no edit of any existing test.
- Skip the integrate when the card gate passed: ruled out by the task (integration bugs between parts are the main risk).

## Consequences

**Speed** (measurements to be completed below): the card gate of a change in a leaf crate no longer runs the other crates' tests, clippy or checks. A change in `moe-core` reaches almost every crate and still runs nearly everything. **Risk:** a breakage outside the filter's reach shows up only in the integrate gate; the rdeps filter follows Cargo dependencies, so tests that read another crate's files or the built binaries (the daemon's process tests, golden files under `crates/`) can miss; the daemon step runs only when it is affected. **ADR 0094:** the "same tree, skip the integrate gate" shortcut must only trust a card gate that ran the whole suite: this change keeps the behaviour of today's code (Moe's gate event does not record the mode), so until a follow-up records `mode` in the gate result, a card gate that ran a subset can wrongly license that skip. The follow-up card is opened with this change. **Flakes:** the two retried tests are listed in a follow-up card to fix the cause; remove the override when done. **Config rollout:** the new file takes effect for a card only when it is on the base branch; gates already running are not changed (ADR 0093 item 6). **Needs:** `cargo-nextest` on the machine (installed by `scripts/worktree-setup.sh`; without it the scripts fall back to `cargo test`).

### Measurements

(see below)
