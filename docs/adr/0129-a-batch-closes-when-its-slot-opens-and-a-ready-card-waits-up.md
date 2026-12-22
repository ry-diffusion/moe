# A batch closes when its slot opens, and a ready card waits up to 10 minutes for one in review (amends ADR 0126)

Status: accepted
Date: 2026-12-22
Card: #979

## Context

ADR 0126 fixed the cards of a batch when the integrate entered the line for the gate slot. With one slot, a card that became ready during that wait (often 10 to 30 minutes) could not join, and in practice no batch formed. Measured over 7 days: another card of the project was in validating at the start of 39 of 98 integrates in Moe and 22 of 71 in Velvet; one became ready within 10 minutes in 9 and 15 of them.

## Decision

1. With integrate_batch above 1, every non-urgent card that may share a batch takes the batch path, even alone. When the first step wins its slot it asks the Host for the cards that became ready meanwhile; they join, up to the limit, and the restart marker is written again on every member before the first merge. A lone card that changes .moe/, scripts/ or the like takes nobody with it. The halves of a failed batch take nobody either.
2. While no gate runs, a ready card waits up to 10 minutes for another card of its project that is in review (its gate passed), or is ready and only misses its report. With the slot busy it queues at once. Urgent cards never wait.

## Options considered

Waiting for any card in validating: a gate takes long and often fails, so the ready card would wait for nothing. Waiting while holding the slot: it stops the gates of every project. Keeping the list fixed at the start: batches almost never form.

## Consequences

Cards share a gate more often; the gain is not measured yet. An idle machine may start an integrate up to 10 minutes later. A gate that starts during that wait goes first. A lone card's integrate now writes the batch marker. The gain estimated in ADR 0126 (10 to 25%) was too high; the later estimate is 5 to 10% in Moe and 3 to 5% in Velvet.
