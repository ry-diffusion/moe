# A gate's disk cost is what the gate wrote (amends ADR 0088)

Status: accepted
Date: 2026-12-23
Card: #1013

## Context

ADR 0088 starts a gate only when the disk holds its estimate plus min_free_gb. The estimate is the last gate's cost, measured as every byte the card's target holds beyond the checkout's target. That counts what was on the disk before the gate, and since card #978 worktrees are cloned from the integrate target, so it also counts shared blocks. Measured on 2026-12-23: 13.7 to 23.0 GB for three cards, so the estimate sat at its 16 GB ceiling and gates waited for 22 GB with 18 to 20 GB free and nothing else running, twice in one night.

## Decision

The cost of a gate is the size of the files in the card's target written since the gate started. The project's estimate is the larger of that and half the previous estimate, so one warm gate does not hide what a cold one needs. The bounds (1 to 16 GB), the 8 GB default and min_free_gb stay. The cost of a worker is measured against the folder its target was cloned from.

## Options considered

Free disk before and after: other builds and the user write to the same disk. Growth of the folder's size: a rewritten file that was a clone takes new blocks without growing it. An estimate per card: a new card has none, and that is the case that matters. A lower min_free_gb: it hides the error and removes the real margin.

## Consequences

A gate on an already built target asks for little, so the line moves with less free disk. A cold gate after several warm ones can be underestimated; min_free_gb covers part of it, and a gate that hits a full disk still goes back to the queue.
