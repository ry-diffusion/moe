# The unit prune keeps what a recent unit depends on (amends ADR 0072)

Status: accepted
Date: 2026-12-23
Card: #1005

## Context

ADR 0072 keeps the 3 newest hashes per package and removes the others once they are older than an age (2 days; 0 when the disk is almost full). The age is the time a unit was compiled: cargo does not touch a unit it reuses. In cargo's per-unit layout one package has more than 3 units in use (host and target lib, the build script compiled and run, several feature sets). Measured on 2026-12-22: the urgent prune took 4.6 to 8.4 GB out of one integrate target five times in a day. After one of them a new worktree cloned from it recompiled 229 dependencies; 279 rebuilt units were in the clone with the same hash, stale only because something below them was gone.

## Decision

A unit is also kept when a recent unit reaches it through the dependencies in cargo's fingerprint files. Recent means compiled within the prune's age, and never less than one day, so the urgent prune has the same protection. The 3 newest hashes per package still stay. Units nobody recent reaches go as before.

## Options considered

Raise the number of hashes kept: the right number differs per package and any guess breaks a chain. Never prune the integrate target: units of old lockfiles would pile up. Use access times: APFS does not update them reliably. Do nothing: the next integrate writes the same gigabytes again.

## Consequences

The urgent sweep frees less (0.87 GB instead of 10.3 GB in one measured target), so with a full disk a gate can wait longer for space; what it no longer frees was being compiled again by the next build. The prune reads cargo's fingerprint JSON, which is not a stable format: a unit it cannot read has no known dependencies and only the old rule protects them.
