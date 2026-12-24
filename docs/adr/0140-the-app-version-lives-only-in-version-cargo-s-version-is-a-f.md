# The app version lives only in VERSION; Cargo's version is a fixed 0.0.0 (amends ADR 0016)

Status: accepted
Date: 2026-12-24
Card: #1135

## Context

ADR 0016 kept the first three parts of the version in `[workspace.package] version`, inherited by every crate. Cargo makes a crate's version part of its identity, so each bump gave every moe-* crate a new hash and left the previous build of all of them dead in the build directory: 3 to 7 GB per bump, measured on 2026-12-24, and every change that lands bumps the version.

## Decision

The `VERSION` file is the only place the app version is written. `[workspace.package] version` is `0.0.0` and never changes; the test `version_file_agrees_with_cargo` now checks that, along with the four-part shape of VERSION. `scripts/release.sh` edits and commits VERSION alone. Code that says the app's version reads `moe_core::version` (re-exported as `moe_db::version` for the crates that reach moe-core only through moe-db), never `CARGO_PKG_VERSION`. The protocol handshakes (ACP client and agent, MCP server and client, Codex) keep sending the three-part version. This replaces the "Cargo takes three parts" and "updates VERSION, Cargo.toml and Cargo.lock" parts of ADR 0016; the scheme itself, the plugin API semver and where the version shows stay as they were.

## Options considered

Keep the version in Cargo and prune the build directory after each bump: treats the symptom, and still rebuilds everything into new files. Pass the version through an environment variable at build time: a second source, and builds without it would say the wrong thing.

## Consequences

A bump rebuilds moe-core and what depends on it in place, instead of adding a second copy. `cargo metadata` and Cargo.lock no longer say which release a tree is; VERSION, the tag and `--version` do. A new crate must inherit `version.workspace = true`, and must not use `CARGO_PKG_VERSION` for anything a person or another program reads.
