# Test programs are linked without their symbol table

Status: accepted
Date: 2026-12-25
Card: MOE-1214

## Context

With one test binary per crate a check still wrote 5.43 GB on the build host, 2.3 GB of it 45 test programs. About a third of each is the symbol table, which the gates never read.

## Decision

[profile.test] in Cargo.toml has strip = "symbols". It covers every program cargo builds for a test run, in the gates and for workers. The dev and release profiles are not touched, so what cargo build and the bundle make, the user's app included, is as before.

## Options considered

Strip in the dev profile: it would reach the user's debug builds. A linker argument from build.rs: does not reach the unit test programs, the largest ones. strip = "debuginfo": the gates already build without debug info, so it removes nothing there.

## Consequences

Measured: 4.71 GB per check instead of 5.43, test programs 1.5 GB instead of 2.3. The bins step writes 0.3 GB more, since the app's programs of the test run are no longer the ones it needs; the total above counts it. No library was compiled twice. What is lost: a backtrace of a failed test has no function names, nor lines in builds with line tables. The panic message keeps its file and line. CARGO_PROFILE_TEST_STRIP=none builds with names again.
