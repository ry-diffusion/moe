# The target sweep also covers ready, inbox and parked needs_you cards (amends ADR 0056)

Status: accepted
Date: 2026-12-12
Card: #553

Amends [ADR 0056 "stale build targets"](0056-stale-build-targets-are-swept-by-age-and-never-while-a-build-is-alive-amends-adr-0041-item-2.md) (card #495) item 2 and item 4: it adds lanes to the sweep. The age rule for done/wontdo, the integrate idle rule, the never-under-a-live-build rule and the visibility rule all stay. ADR 0056 is not edited and stays accepted.

## Context

On 2026-12-12 the disk reached 0.2 GB. The sweep of ADR 0056 only looked at done/wontdo cards: #537 sat in ready with 8.6 GB because its exit clean was skipped (a build was alive) and nothing retried; #494, an ADR-only card parked in needs_you with its worker closed, held 4 GB for ever; and the urgent sweep ignored ready, inbox and needs_you.

## Decision

1. **Lane table**, applied by the hourly sweep and by the urgent (low-disk) sweep, per card worktree `target/`:
   - ready, inbox: due on every pass (the exit clean of ADR 0056 item 1, repeated). Both policies.
   - done, wontdo: after 6 h (routine), at once (urgent), as before.
   - needs_you: after 24 h of idleness (routine), at once (urgent). The clock is the later of the card's `updated_at` and the worker session's `last_activity`; an active worker keeps touching it, so its target stays. A closed session that was never archived (the #494 case) is idle like any other. If the session comes back, `setup` re-warms the target (ADR 0013).
   - building, validating: never touched.
2. **Live builds are never deleted**, in any lane: the `lsof` and cargo-lock checks are unchanged. A kept candidate is retried on the next pass.
3. Every removal logs path and bytes; the sweep logs its totals, as today.

## Consequences

A card parked for more than a day with no worker rebuilds cold when touched again; `setup` re-warms it. The idleness clock is derived from the store (card and session rows), with no new column.
