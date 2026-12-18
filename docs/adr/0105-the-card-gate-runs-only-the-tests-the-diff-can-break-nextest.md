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
4. **The integrate is a phase.** Moe exports `MOE_GATE_PHASE=card|integrate` to every gate command (`GatePhase`, `GateConfig::read` vs `read_integrate`), and `.moe/worktree.toml` has a new key `integrate_gate_steps` (same shape as `gate_steps`, read from the base checkout before the merge, as ADR 0093 item 6 and ADR 0094 already do). Absent, the integrate uses `gate_steps` with `MOE_GATE_PHASE=integrate`, which `gate-card.sh` answers with the whole suite. Moe's own file writes the integrate plan out in full (clippy `--workspace`, wasm, linux, nextest `full`, daemon, bins), not through the script, so a card cannot weaken it by editing the script. A Rust test reads the real file and asserts that. A gate that ran a subset must not license the ADR 0094 skip (an integrate whose merge has the tree a card gate passed): `run_gates_with` marks a result whose output shows `mode=subset|none` with `[moe-gate-partial]`, and the `gates passed at <sha>` line is then written **without** the tree, so the integrate runs its gate (older lines without a tree never skip). A whole-suite card gate (`mode=full`, or the old `gates` command) still logs the tree and keeps the skip.
   **No phase means the whole suite.** `gate-card.sh` limits a run only when `MOE_GATE_PHASE` is exactly `card`; unset or any other value runs everything. Reason, the transition: a Moe binary built before this change ignores `integrate_gate_steps`, runs `gate_steps` for the integrate and exports no phase, in a develop checkout where the merge is done and the diff against the base is empty; a default of `card` would then end in `mode=none` and an integrate that runs nothing. The new Moe always exports `card` explicitly. Likewise an **empty diff is `mode=full`** ("no changes against the base"); `mode=none` is only for a non-empty diff made entirely of documentation. Tests: `scripts/gate-card.test.sh`, `scripts/affected_test.py`.
5. `gate_steps_on = false` returns to the single `gates` command (the old chain), kept as the fallback.

## Options considered

- Keep `cargo test` and only split the plan: no per-test retry, no groups, no filter by crate; the test step stays the longest.
- `cargo test -p <crates>` with the affected list: gives the saving but not the flaky report, the group or the retry, and has no `rdeps` filter that the tool itself checks.
- Tag tests with `#[ignore]`/features: renames or edits every test and changes what a plain `cargo test` does; module-name filters need no edit of any existing test.
- Skip the integrate when the card gate passed: ruled out by the task (integration bugs between parts are the main risk).

## Consequences

**Speed** (measurements to be completed below): the card gate of a change in a leaf crate no longer runs the other crates' tests, clippy or checks. A change in `moe-core` reaches almost every crate and still runs nearly everything. **Risk:** a breakage outside the filter's reach shows up only in the integrate gate; the rdeps filter follows Cargo dependencies, so tests that read another crate's files or the built binaries (the daemon's process tests, golden files under `crates/`) can miss; the daemon step runs only when it is affected. **ADR 0094:** unchanged in rule; a subset card gate no longer logs a tree, so the skip applies only to a whole-suite gate (tested: `gates_passed_line`, `was_partial`). **Flakes:** the two retried tests are listed in a follow-up card to fix the cause; remove the override when done. **Config rollout:** the new file takes effect for a card only when it is on the base branch; gates already running are not changed (ADR 0093 item 6). **Needs:** `cargo-nextest` on the machine (installed by `scripts/worktree-setup.sh`; without it the scripts fall back to `cargo test`).

### Measurements

Machine busy with other workers' builds, so absolute numbers are noisy; the shape is what matters. Test step only (warm build, running tests), from `sh scripts/gate-card.sh test` with the affected list the script computes for that kind of change.

| change | tests the card gate runs | test step after | test step before |
| --- | --- | --- | --- |
| only `moe-web-app` | 14 (its own) | 5 s (0.6 s of tests) | whole suite: 3-6 min idle, up to 18 min loaded (moe.log, `gate steps`, 2026-12-18, 9 runs) |
| only `moe-ui` | 717 (`moe-ui`, `moe-web-app` and the `moe` app, whose headless-UI tests dominate) | 184 s (176 s of tests, `headless-ui` group at 2 threads) | same |
| `moe-core` | 1900 of 1919 (99%, counted with `nextest list`, daemon apart) | about the same as before | same |

Not measured, and said so: clippy, wasm and linux per change (they are `-p` of the affected crates and are skipped when no touched crate is in their tree; the earlier per-step times in moe.log are 1 s-11 min); the effect of the `headless-ui` group on flakes (it needs many gate runs). Other crates under nextest (one process per test): `moe-host` 728 tests and `moe-daemon` 184 tests pass; `moe`'s `send_and_steer_give_the_same_answer_and_effect_through_both_doors` failed deterministically under nextest (and under `cargo test` run alone) because its id normalisation also rewrote the loop guard's "3 vezes" when a session had id 3; fixed in the test with the card.

The card's own gate runs the new path only after this file is on the base branch: Moe reads `.moe/worktree.toml` from the base checkout (ADR 0093 item 1), so this card's gate used the old plan. Roll the config out when no card is in validating.
