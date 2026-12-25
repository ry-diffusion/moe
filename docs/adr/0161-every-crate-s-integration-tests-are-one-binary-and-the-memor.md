# Every crate's integration tests are one binary, and the memory of passed tests has a key per module (amends ADR 0118 and 0154)

Status: accepted
Date: 2026-12-25
Card: MOE-1214

## Context

The build host's disk is the bottleneck of compiling. A whole check after a change in moe-core, with the libraries ready, wrote 6.86 GB, most of it linked test programs: 69 of them, 3.9 GB. ADR 0118 merged the integration tests of moe-host and moe-daemon only, and kept apart the files that read outside their crate because the memory of passed tests had one key per binary: one such file would have put the whole binary under the key of the whole tree, and an edit of one test file would have run all of them again.

## Decision

1. The integration tests of moe-rune, moe-rune-app, moe-ui, moe-proto and moe-kit are modules of tests/it/, one binary per crate. 2. scripts/test-cache.py gives a key to each module of such a binary: its own files and those of the modules it names by crate:: or super::, directly or through them, plus everything a binary's key already had (sources of the crate and its dependencies, fixtures, shared folders, build). In doubt a module has the files of all. This holds only while main.rs has nothing but comments, #[cfg(...)] and `mod x;` lines; otherwise the binary is one unit, as before. 3. So a file that reads outside its crate is merged too: only its module is keyed by the whole tree. This replaces that part of item 2 of ADR 0118. 4. A test that runs its own binary again by --exact is merged when it gives its name with the module. 5. Still apart: a file that changes an environment variable of its own process, owns the store or other global state, or is in nextest's run-alone group (moe-host quit_506, mailbox_506, snapshot_ui_816, snapshot_ui_817; moe-daemon daemon, ports_607). 6. When the script looks for what a dependency reads outside its crate, a test module in a file of its own (#[cfg(test)] mod tests;) does not count, like one written in place: only the crate's own tests have it.

## Options considered

Merge with one key per binary: writes the same, but one edited test file runs every test of the crate again. Keep the outside readers apart: one more program per crate for no gain. Merge moe's two files: they link little (8 MB), nothing to gain.

## Consequences

Measured on the build host: 5.43 GB instead of 6.86 per check, 45 programs instead of 69, the same number of tests. The time did not change beyond the noise of the other builds there. Test names gain the module (headless::every_state_is_drawn), so filters by exact name must have it. moe-host and moe-daemon gain the key per module too. Item 6 repairs a loss: since MOE-1195 a test of moe-core that reads the repository had put almost every binary under the key of the whole tree. Every test runs once more after this lands. Under plain cargo test the modules share a process.
