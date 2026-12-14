# A sensitive ready card integrates only after the orchestrator records that it read the diff (amends ADR 0052, ADR 0066)

Status: accepted
Date: 2026-12-14
Card: #618

## Context

On 2026-12-13 Autopilot integrated #546, #605, #606 and #602 within seconds of the automatic review approving them, before the orchestrator read the code. Card #618. Autopilot and the MCP integrate tool both end in Host::request_integrate, on the desktop and in the daemon alike.

## Decision

1. Host::request_integrate holds a ready card whose reasons list is not empty; Autopilot passes it by and takes the next. Reasons come from the existing consequences report only (moe_core::consequences::read_hold_reasons), fail closed: no report; no sensitive flag in it; review score >= 4; its auth, net, secrets or remote-exec mark (a new optional `sensitive` key in the report). No second classifier over paths or keywords (the orchestrator ruled that out). 2. An older report has no flag, so it counts as sensitive. 3. The release is a structured decision: board_decide text 'leu o diff #<card>: <decision>', written by the orchestrator (role coordinator) for that card, logged after the card's last move. A record from a worker or for another card is refused. 4. A held card stays in ready with the log note 'esperando o orquestrador ler'. The orchestrator is told through the coordinator queue (ADR 0066, so an idle one wakes) once, and again every 30 minutes while the card sits (checked by the minute tick). 5. Cards #586, #607, #608 and #612 are not grandfathered: they pass the same gate. Their stored reports have no sensitivity flag, so they are held explicitly until a record is written, whatever order they land in. Common cards integrate directly as before.

## Options considered

Trust the model flag alone: rejected, one cheap call decides and a missing flag would pass. Land #586/#607/#608/#612 first and gate after: rejected, it repeats the incident for the cards that need the gate most. Block in the daemon only: rejected, the gate is one function both paths call.

## Consequences

Old reports (no flag) hold their ready cards until a record or a recomputed report. The orchestrator must board_decide before a manual integrate of a sensitive card too. The flag comes from one cheap model call; the review >= 4 rule and fail closed cover its misses only in part.
