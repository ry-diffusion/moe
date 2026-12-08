# Moe builds on gpui-pre 0.3.16 and gpui-component 0.13 (gpui-kit 0.13 stack), tests UI headless, requires Rust 1.100

Status: proposed
Date: 2026-12-08
Card: #322

## Context

Card #322: gpui 0.11 + gpui-component 0.11 lacked a headless test harness and the gpui-kit 0.13 line (gpui-pre 0.3.16, gpui-base, gpui-component 0.13) adds one (test-support, AccessKit). gpui-pre-macros 0.3.16 calls str::trim_prefix, which is stable only from Rust 1.100, so it failed to build on 1.99 (E0658). Migration cost was measured: one API break (open_window returns a Task), the 12 open_dialog sites compiled unchanged; syntect still exists as a feature. Rust 1.100 also adds clippy lints (collapsible_if, map_or_default, is_multiple_of, duration units) that fired on untouched code.

## Decision

1. Pin exactly gpui-pre and gpui-pre-platform =0.3.16, gpui-component =0.13.0 (feature syntect) and gpui-kit-assets =0.13.0 in the workspace Cargo.toml; gpui-fast stays off and gpui-pre stays the backend. 2. Workspace rust-version is 1.100 (was 1.85): older rustc gets a clear error. The toolchain is the machine's global stable (>=1.100); no rust-toolchain.toml is committed, by the user's choice of keeping only the newest Rust installed. 3. UI behaviour is tested headless: gpui with feature test-support as a moe dev-dependency, tests use #[gpui::test] with TestAppContext/VisualTestContext and debug_selector (first test: sidebar project icon). Tests render pieces that do not read the user's settings/DB; Moe::new is not hermetic. 4. Open point: the card text says depend on the gpui-kit meta-crate; the migration keeps the individual crates pinned (the same ones gpui-kit re-exports) to avoid import churn. Awaiting approval of that deviation.

## Options considered

Depend on the gpui-kit 0.13 meta-crate: matches the card, but touches imports crate-wide for no capability gain. Stay on 0.11: rejected, no test harness. rust-toolchain.toml pinning 1.100.1: rejected by the user (one Rust on the machine); rust-version still gives a clear error. Nightly or RUSTC_BOOTSTRAP: rejected, supply-chain and toolchain risk.

## Consequences

Every build, CI and worker needs Rust >= 1.100. Bumping gpui-pre again means re-reading the lock diff and re-running build/test/clippy. Headless tests are cheap to add for any view that can be built without the DB. open_window is async, so callers must await or detach the task and guard against double opens.
