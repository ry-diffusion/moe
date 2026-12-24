# A card gate proves the whole suite, so an up-to-date card enters without a second gate (amends ADR 0094 and 0105)

Status: accepted
Date: 2026-12-24
Card: MOE-1187

## Context

ADR 0094 skips the integrate's gate when the merge has the tree the card's gate passed on. It never happened for a card that touched only some crates: that gate ran only the tests of the crates that depend on them (ADR 0105), a partial result. The integrate of MOE-1181 took 428 s to run 254 tests in 11 s; the rest was compiling and waiting.

The partial selection also had a hole that only the integrate covered: 11 test programs read files of crates they do not depend on.

## Decision

1. The card gate's test step takes every test of the workspace and lets the memory of the passed tests (ADR 0154) leave out the ones already proved for these sources. It compiled every test program before too, so this costs no build.
2. `scripts/gate-card.sh` then says `mode=changed`, which Moe does not take for a partial gate: the tree is logged, and ADR 0094's skip applies when the card already contained the base. `mode=subset` (no nextest) and `mode=none` (only documentation) are still partial. The rule in Moe does not change, so other projects' scripts keep their meaning.
3. The other steps (wasm, linux, daemon, bins) still follow the affected crates: they are builds, and a build depends only on its crates.

The suite itself fills the machine: tests that must run alone go first, long ones next, and up to 6 headless-UI tests run together on Linux.

## Consequences

An up-to-date card enters with a merge and no gate. A card behind the base still gets its gate, on what the merge changed. The base is trusted: something wrong that got into it is found by the next card whose sources it changes, not by every integrate.

The exception is wasm, linux and daemon: an up-to-date card enters without the ones its own gate skipped. They run again for a card whose diff touches a crate they cover (`scripts/affected.py`; for daemon, `moe-daemon` among the affected), for any diff the script is unsure of (`mode=full`), and in the integrate gate of a card behind the base when its merge is not documentation only.
