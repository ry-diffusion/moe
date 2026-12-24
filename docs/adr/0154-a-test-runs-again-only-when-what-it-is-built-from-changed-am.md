# A test runs again only when what it is built from changed (amends ADR 0117)

Status: accepted
Date: 2026-12-24
Card: MOE-1186

## Context

ADR 0117 gave the integrate gate a memory of the test binaries that passed. Measured on 2026-12-24, it left out 5 of 61 binaries:

- the card gate neither used it nor fed it;
- the two largest binaries (`moe`, `moe-host`) were never remembered, because their sources mention `target/debug`, always inside temporary folders;
- the key held the hash of the binary, which changes with the path of the checkout, so the two slots of the build host shared nothing;
- every version bump rebuilds everything, so every landing emptied it.

With warm folders a gate spent 1 to 2 minutes compiling and 4 to 9 minutes running about 2,470 tests.

## Decision

1. **The unit is the test.** Each one that passed at the first try is remembered under the key of its binary, also when another test of the run failed: nextest gives each test its own process. The next run leaves it out while the key is the same.
2. **The key says what the binary is built from and reads, not where it was built:** the sources of its crate and of the workspace crates it depends on, without the tests of the dependencies nor the other integration tests of the crate; the shared data folders, manifests, lock and `.config/nextest.toml`; the toolchain, cargo's configuration and the build arguments. A binary whose sources reach any other file of the repository is keyed by the whole tree. One that reads the workspace's `target/` always runs.
3. **`VERSION` is not in the key** of a crate that only gets it through `moe-core`. The tests of `moe-core` itself are keyed by the whole tree.
4. **Both gates use it**, and one folder serves every checkout of the machine. The integrate runs only what the card gate did not prove for the merged sources.
5. **No periodic full run**, and the tests that run alone (clock, network) are remembered like the others: the user's choice, for speed. `MOE_GATE_NO_CACHE=1` runs everything, by hand.
6. Any doubt or failure of the script runs the plain command. A test that needed a retry is never remembered.

## Consequences

- A second gate of the same sources runs almost nothing. A change in `moe-core` still runs almost everything, once.
- What the key does not see (the clock, the network, the machine, a file outside the repository) can break a test without anyone noticing until its sources change. A full run by hand finds it.
- The card gate trusts the script in the card's own tree, as it already trusts `gate-card.sh`: a reviewer reads a change to either.
