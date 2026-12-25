# Tasks of some packages use the libraries' features of the whole workspace, and compile Moe's own crates incrementally on the build host

Status: accepted
Date: 2026-12-25
Card: MOE-1195

## Context

Cargo.lock fixes the versions of the libraries, not their features: cargo picks those from the packages of the command. Each set of -p compiled its own copies: in 26 hours 34 of 282 remote runs compiled libraries again, and those runs took 101 of 387 minutes. 75 libraries had more than one set of features over 14 usual sets of -p. resolver.feature-unification = "workspace" would solve it and is still unstable in cargo 1.100.1. Separately, incremental compilation is off on the build host for every project, since its disk was smaller.

## Decision

1. crates/moe-features depends on every other crate of the workspace and is never compiled: its only target needs a feature that is never on. Selected next to other packages, it makes cargo count the features of the whole workspace, which are those the gates build, and compile nothing more. The features are found by cargo; the file lists only our crates, and a test of moe-core fails when one is missing.
2. No crate may depend on moe-features (the same test). The app, the daemon and the browser build stay exactly as they were.
3. The tasks nextest, test, check and build run through scripts/cargo-task.sh, which adds `-p moe-features` when packages are named. A run with no -p, with --target or with --manifest-path is left alone. tasks.toml keeps the plain commands as second entries of the same names, so Moe still refuses them in the shell.
4. In those runs, for check, test and nextest in the dev profile on Linux, the script sets CARGO_INCREMENTAL=1 unless it is already set. The gates do not go through the script and stay without it. Macs stay without it too: their disk is short (ADR 0036, 0072).

## Options considered

cargo-hakari (a generated workspace-hack every crate depends on): it also leaves one set of features, but the dependency is real. Generated and compared with cargo tree, it took the wasm tree of moe-core from 59 to 441 packages, put gpui in the daemon's tree, and turned gpui's test-support on in the app; it also needs a tool and a generated file kept up to date. Workers always using --workspace with a filter: compiles every test binary for a change in one crate. A few fixed sets of -p: a list kept by hand, and one more copy per set. feature-unification with -Z on stable: not supported.

## Consequences

Measured on the build host: 15 sets of -p in a row compiled no library again. After a one-line edit, tests of the interface crates compile in 16 s instead of 42 (moe-core) and 9 instead of 18 (moe-rune); check in 8 instead of 28 and 2 instead of 7. A worker's run and a gate in the same slot do not undo each other: they keep separate copies of our crates, about 4 GB more per slot once the usual sets have run, 2 GB of it in `incremental`. Whatever prunes the host must delete old folders in `incremental` of every slot's build folder. A new crate goes in crates/moe-features/Cargo.toml. Cargo prints a warning on every command because `moe` is a program with no library; its features still count. When feature-unification is stable, it replaces the crate and the script.
