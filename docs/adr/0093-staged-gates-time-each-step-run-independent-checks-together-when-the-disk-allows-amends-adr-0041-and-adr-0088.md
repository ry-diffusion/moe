# Staged gates time each step and run independent checks together when the disk allows (amends ADR 0041 and ADR 0088)

Status: accepted
Date: 2026-12-15
Card: #714

## Context

A gate of the Moe project took about 39 min in the last seven days, one long `a && b && c` chain with no per-step time anywhere. While it runs the card is in validating. ADR 0041 made the gate one shell command; ADR 0088 queues gates by disk and by slot.

## Decision

Behind `gate_steps_on = true` in the project's `.moe/worktree.toml` (read from the project root, so a worker cannot edit it; default false keeps the single `gates` command):
1. **`gate_steps` is a list of groups of `"name: command"` steps.** Groups run in order; a step may be `name@dir: command` to build in `<target>/<dir>`. A group has at most one step without a dir (cargo locks one target dir per run). Moe turns the plan into **one `sh` line**, so the timeout, the process-group kill, the `# moe-gate` marker and the gate guard of ADR 0088 item 5 work unchanged. A bad plan falls back to `gates` with a warning.
2. **Every step is timed.** It prints `[moe-gate-step] name secs exit`; the gate result starts with `steps: clippy 7m · test 18m · ...`, so the card's gate event and moe.log (`gate steps`) carry it. A failing step fails the gate with its exit code and later groups do not run (as `&&` did).
3. **Parallel only with room (ADR 0088).** The steps of a group run together only when free disk is at least twice the gate estimate (the ADR 0088 item 2 rule, `admission(.., running = 1) == Go`), decided when the run starts. Otherwise they run one after the other, all in the main target, exactly as today. The `@dir` sub-dirs live inside the target, so they are counted by the gate cost measurement (`measure_gate_cost`), reclaimed by `clean_target`, and kept warm in the integrate target (ADR 0041).
4. **Moe's plan** (kept in the file, off for now): `clippy ‖ wasm ‖ linux → test → daemon → bins`. Clippy goes first because compile errors and lints are the usual reason a gate bounces, and they show in minutes instead of after the tests.
5. **What was cut, and what was not.** The separate `cargo build --workspace` is replaced by `cargo build --workspace --bins`, last: the libraries are already built by test and clippy, so what is left is compiling and linking the binaries, which `cargo test` does not do for every package and `clippy` (a check) never links. `cargo test -p moe-daemon` **stays**: `--workspace` unifies `moe-host/test-support` into the daemon, and its process tests need a daemon built without it (comment in `.moe/worktree.toml`); the two runs are not the same tests. Every check of the old chain still runs (a unit test asserts it).
6. A gate in progress is never changed: the plan is read once when a run starts.

## Consequences

The saving is bounded by what can overlap: wasm and linux checks (about 100 s each measured on this machine, warm base, ~350% CPU each) hidden behind clippy/test, so on a loaded machine it is less than two cores' worth of speed-up, not a 30% guarantee; the build step moves, it does not vanish. The sub-dirs start cold in a worker worktree (cost: disk, counted in the estimate, and CPU). The 30% goal is to be judged on the per-step times a real card's gate now records (two rounds), before `gate_steps_on` is turned on for the project; the numbers go in the card, not here.
