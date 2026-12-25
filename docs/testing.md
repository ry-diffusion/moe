# Testing and gates

Moe runs its Rust tests with [cargo-nextest](https://nexte.st). The **card gate** runs only what the diff can break; the **integrate gate** and CI always run everything, except an integrate whose merge only changes documentation (ADR 0105, ADR 0106).

## Install

```sh
cargo install cargo-nextest --locked     # or a prebuilt binary: https://nexte.st/docs/installation/pre-built-binaries/
```

`scripts/worktree-setup.sh` installs it when it is missing. Without it the gate falls back to plain `cargo test` (slower), so install it.

Doctests: the workspace has none, and nextest does not run them. If you add one, run `cargo test --doc -p <crate>` too.

## Profiles (`.config/nextest.toml`)

| profile | used by | runs |
| --- | --- | --- |
| `card` | the card gate | the whole workspace, less the tests the memory (`scripts/test-cache.py`, ADR 0154) proved for the same sources; an up-to-date card then enters without a second gate (ADR 0155) |
| `full` | the integrate gate, CI, and the card gate when it is unsure | the whole workspace |
| `default` | `cargo nextest run` by hand | the whole workspace |

All profiles share the same rules:

- **test group `headless-ui`**: tests whose name contains `characterization::` open a headless GPUI window each; at most 2 run at once on the Mac and 6 on Linux (the build host).
- **no retries.** A flaky test fails the gate; the flaky report (`final-status-level = "flaky"`) stays on so a future flake is visible. Do not add a retry: fix the cause.
- **tests with a wall-clock budget run alone** (`threads-required = "num-test-threads"`): quit_506, mailbox_506, open_long, last_view_625 and the like. They run before everything else (`priority`), so they never wait for a long test to end; a test that takes over 10 s goes in the filter with `priority = 50`. Add a test that asserts a time limit to the filter in the config, and give any wait on a real process (a shell) a generous deadline (30 s), because the gate also runs clippy and wasm beside the tests.

## Which crates does the card gate run? (`scripts/affected.py`)

`git diff` against the merge-base with `develop` (committed, staged, unstaged and untracked files), mapped to workspace crates with `cargo metadata`, then widened to the reverse dependencies.

- a file inside `crates/<name>/` → that crate and everything that depends on it;
- an empty diff (a branch already merged, a wrong base) → the whole suite;
- only documentation (`docs/`, `design/` with the FigCraft files, top-level `*.md`, `LICENSE`, `VERSION`) → nothing runs;
- **anything else outside a crate** (`Cargo.toml`, `Cargo.lock`, `rust-toolchain*`, `.moe/`, `.config/`, `.github/`, `scripts/`, `wit/`, `assets/`, `plugins/`) → the whole suite;
- a moved file counts at both its old and its new path;
- a failed `git diff`, a failed `cargo metadata`, no base branch, an empty answer → the whole suite.

On another machine (ADR 0134) the card gate gets the merge-base's tree as the parent of the commit it tests, and Moe exports
`MOE_GATE_BASE=HEAD^1`, so the selection is the same as here. Without a base there, and in every integrate there, the whole suite runs.

The same list drives the other steps: clippy runs `-p <affected>` with `--all-targets`; the wasm check runs only when a **touched** crate is in the tree of `moe-core`, `moe-proto`, `moe-i18n`, `moe-ui` or `moe-web-app`; the Linux check only when a touched crate is in the tree of `moe-host` or `moe-daemon`. `cargo test -p moe-daemon` is the daemon's own step (its process tests need a build without `moe-host/test-support`, ADR 0093 item 5); the main test step leaves the daemon out, so no test runs twice.

`sh scripts/gate-card.sh plan` prints what your branch would run. Tests of the selection: `python3 -I scripts/affected_test.py` and `sh scripts/gate-card.test.sh`.

## Running some packages (`run_task`)

The tasks `nextest`, `test`, `check` and `build` go through `scripts/cargo-task.sh` (ADR 0160): with `-p`, it also selects `moe-features`, a crate
that is never compiled and makes cargo use the libraries the gates already built, whatever the set of `-p`. On the Linux build host `check` and
the tests also compile Moe's crates incrementally. A new crate must be listed in `crates/moe-features/Cargo.toml` (a test of moe-core says so).
Cargo's warning about `moe` missing a lib target is expected. Tests of the script: `sh scripts/cargo-task.test.sh`.

## Integration tests: one binary per crate (ADR 0118, 0161)

Each `tests/*.rs` file is its own binary that links the whole crate, so the integration tests are modules of `tests/it/`, listed in
`tests/it/main.rs`. Put a new integration test there and add its `mod` line. The memory of the passed tests keeps a key per module: editing
one runs again only that one and the modules that name it by `crate::` or `super::`. For that, `main.rs` has nothing but comments,
`#[cfg(...)]` and `mod x;` lines; with anything else in it the whole binary is one unit.

Keep a file directly in `tests/` only when it changes an environment variable of its own process, owns the store or other global state, or
is in the run-alone group of `.config/nextest.toml`. The modules share one process under plain `cargo test`; nextest gives each test its own.
A test that runs its own binary again with `--exact` gives its name with the module (`real_host::the_name`).

Test programs have no symbol table (ADR 0162), so `RUST_BACKTRACE=1` shows no names; add `CARGO_PROFILE_TEST_STRIP=none` to get them.

## Tags: the module name is the tag

Nextest filters match the test path, so a **module name is a tag**. Do not rename existing modules (open branches and filters depend on them); put a new test under the right name:

| tag (substring of the test path) | meaning | effect |
| --- | --- | --- |
| `characterization::` | slow headless-UI test (GPUI window) | test group `headless-ui` (2 at a time, 6 on Linux) |
| `wire_`, `golden` | protocol: wire encoding and golden files | nothing yet; select with `cargo nextest run -E 'test(wire_) \| test(golden)'` |

To mark a new test: put it in a module named with the tag (`mod characterization { ... }` or `mod wire_upload { ... }`). To add a tag, add a `[[profile.default.overrides]]` with `filter = 'test(<tag>)'` in `.config/nextest.toml`, and a row here.

Handy filters: `cargo nextest run -E 'test(characterization::)'`, `cargo nextest run -E 'rdeps(moe-proto)'`, `cargo nextest run -p moe-ui`.

## The new app: behaviour without a window, the screen with assertions (ADR 0158)

For `moe-kit`, `moe-rune` and `moe-rune-app` only; the current app does not change.

| what | where | how |
| --- | --- | --- |
| what the app decides: state, commands, refusals, undo, connection, loading | `moe-rune/tests/it/*.rs`, `src/model_tests.rs` | `moe_rune::bare::Bare`, the window with nothing drawn, over the made-up `TestHost` (it can be late, fail or lose the link) |
| that the Host takes it | `moe-rune-app/tests/it/actions.rs` | every action of the registry once, over the real Host in memory; a new action has to be added there |
| what every screen respects: no text cut, nothing to press out of sight, small, unnamed or unknown, one focus, one menu open, no skeleton beside old content, no key twice | `moe_kit::check` | `every_state_is_drawn` (all scenes) and `tests/it/walk.rs` run it; a new screen is a new scene |
| focus, pointer, motion and measures | `moe-rune/tests/it/*.rs` | `headless_runtime`, as few as it takes |

A button that is not in the registry goes in `moe-rune/src/parts.rs`; a text cut on purpose is under `trace_name(moe_kit::check::CUT)`.
In the person's window a broken rule is one `ERROR` line per place, with words of the source only. Before a test of the screen is deleted,
break the code on purpose and see what takes its place fail.
`Bare` reads the words before they are drawn, so it does not see a part of the screen that is missing: the words of a state (why it failed, what is
lost, what is slow) are looked at in its scene, in `every_state_is_drawn`. Break one part at a time; one break for many parts hides which has no test.

## The gate in `.moe/worktree.toml`

- `gate_steps` is the **card** plan: every step is `sh scripts/gate-card.sh <step>`.
- `integrate_gate_steps` is the **integrate** plan: the whole workspace, written out in the file, not through the script, so a card cannot weaken it by editing the script. Moe reads both from the base checkout.
- Moe exports `MOE_GATE_PHASE=card|integrate` to every gate command; `scripts/gate-card.sh` limits the run only when it is exactly `card`; unset (an older Moe, a manual run) or anything else runs everything.

## Adopting this in another Rust project

1. Copy `.config/nextest.toml`; keep the `card`/`full` profiles and replace the test group filter and the known-flake list with your own.
2. Copy `scripts/affected.py`, `scripts/affected_test.py`, `scripts/gate-card.sh`, `scripts/gate-card.test.sh`. Edit the two lists at the top of `affected.py` (`WASM_PACKAGES`, `LINUX_PACKAGES`: which crates the extra checks cover) and `DOC_DIRS`. Needs `python3` and `git`; nothing else.
3. Put the gates line in `.moe/worktree.toml`: card steps `sh scripts/gate-card.sh clippy|wasm|linux|test|daemon|bins`, integrate steps with the plain `--workspace` commands, `gate_steps_on = true`. Outside Moe: run the same steps in CI with `MOE_GATE_PHASE=integrate` (CI) or let a pre-push hook run them with the default `card`.
4. Install `cargo-nextest` in your setup script and CI image.
5. Drop the steps you do not have (wasm, linux, daemon) from the script.
