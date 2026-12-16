# The unit prune only touches parked needs_you worktrees and integrate targets, never building or validating (amends ADR 0072)

Status: accepted
Date: 2026-12-15
Card: #717

## Context

On 2026-12-15 gates failed with "can't find crate", "extern location does not exist" and missing test binaries. The moe.log at 22:34:35 shows the unit prune removing 19 GB from card-715's target while it was in validating. prune_pass excluded only ready, inbox, done and wontdo, so building and validating entered it. Its only guard was alive() (lsof and cargo lock), which is false between two steps of a gate. Its age rule uses the newest mtime of a unit, and a target cloned with cp -cRp (ADR 0072) keeps the source's mtimes, so units the next step still needs look old. Under the URGENT policy (gates waiting for disk) prune_after is short.

## Decision

1. The unit prune (ADR 0072 item on old unit hashes) applies to worker worktrees only in lane needs_you (parked, as ADR 0065 defines), plus the Moe-private integrate targets when no integrate runs. building and validating are never pruned, whatever alive() says and whatever the mtimes: a gate in the queue or running is a validating card. ready, inbox, done and wontdo belong to sweep(), which removes the whole target. 2. sweep() already never touches building or validating (ADR 0065 lane table); this is now locked by a test under the URGENT policy too. 3. The ADR 0065 needs_you and integrate rules and the low-disk urgent path for ready, done and wontdo are unchanged.

## Options considered

Keeping building/validating in the prune and only lengthening prune_after: rejected, a cloned target's mtimes are the source's, so no age is safe. Checking the gate queue explicitly: not needed, a card with a gate queued or running is in validating.

## Consequences

A building or validating card keeps its unit hashes until it leaves those lanes, so it holds more disk for a while; the ready/done/needs_you sweeps and the low-disk path still free it afterwards. Gates stop losing units mid-run.
