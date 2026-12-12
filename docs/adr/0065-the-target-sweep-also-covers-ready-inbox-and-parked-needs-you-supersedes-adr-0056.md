# The target sweep also covers ready, inbox and parked needs_you cards (supersedes ADR 0056)

Status: accepted
Date: 2026-12-12
Card: #553

Supersedes [ADR 0056 "stale build targets"](0056-stale-build-targets-are-swept-by-age-and-never-while-a-build-is-alive-amends-adr-0041-item-2.md) (card #495); its items 1, 3 and 5 and the integrate-target rule stay as they are, items 2 and 4 are replaced by the lane table below. ADR 0056 itself is not edited. (A second file numbered 0056, from card #494, is in flight; that one is to be renumbered by its card before it merges.)

## Context

On 2026-12-12 the disk reached 0.2 GB. The sweep of ADR 0056 only looked at done/wontdo cards: #537 sat in ready with 8.6 GB because its exit clean was skipped (a build was alive) and nothing retried; #494, an ADR-only card parked in needs_you with its worker closed, held 4 GB for ever; and the urgent sweep ignored ready, inbox and needs_you.

## Decision

1. **Lane table**, applied by the hourly sweep and by the urgent (low-disk) sweep, per card worktree `target/`:
   - ready, inbox: due on every pass (the exit clean of ADR 0056 item 1, repeated). Both policies.
   - done, wontdo: after 6 h (routine), at once (urgent), as before.
   - needs_you: only when its worker is closed (session archived or removed, or no lease), and after 24 h of idleness (routine), at once (urgent). A needs_you card whose worker is open keeps its target. The 24 h clock is the later of the card's `updated_at` and the worker session's `last_activity`.
   - building, validating: never touched.
2. **Live builds are never deleted**, in any lane: the `lsof` and cargo-lock checks are unchanged. A kept candidate is retried on the next pass.
3. Every removal logs path and bytes; the sweep logs its totals, as today.

## Consequences

A card parked for more than a day with no worker rebuilds cold when touched again; `setup` re-warms it. The "worker closed" signal is derived from the store (card lease and session row), not from a new column; if the signal owned by card #551 changes, only `sweep_stale_targets` needs to follow.
