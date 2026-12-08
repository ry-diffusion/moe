# Gate results are tied to the HEAD they tested and councils share one budget

Status: accepted
Date: 2026-12-08
Card: #277

## Context

A card bounced validating → building → validating while a gate thread (up to 20 min) still ran got a second run, two reviewers, a double heal bump and a stale pass applied to new code. Councils had the same shape: `inflight` was never compared to anything and the day's spend is written only when a council ends, so concurrent escalations all passed the budget check; the spend update was read-then-write; and the codex output file name was the same for every council.

## Decision

- Moe records the worktree HEAD when a card's gates start and passes it to `gates_done`. If HEAD moved, the result is logged and dropped, and, if the card is validating, the gates run again on the new code. At most one gate run per card is in flight (in-memory set); a second start is skipped.
- A council starts only if `spent_today + inflight * CALLS * CALL_ESTIMATE + CALLS * CALL_ESTIMATE <= budget`.
- The spend is added with one SQL upsert (`add_to_setting`), never read-then-write.
- The codex answer file is `moe-council-{pid}-{counter}-{role}.txt`, one path per call, used for write, read and delete.

## Options considered

Persist the HEAD in the database: rejected, a restart already re-runs the gates. Cancel the running gate thread: rejected, the thread holds a slot and cannot be killed cleanly.

## Consequences

A stale gate run still burns its slot until it ends. The budget check is conservative for the moment between a council's spend write and its in-flight decrement. Extends ADR 0023.
