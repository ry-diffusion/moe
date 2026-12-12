# A notice for the orchestrator waits for a ready coordinator, and every landing wakes it (amends ADR 0038)

Status: accepted
Date: 2026-12-12
Card: #557

## Context

Card #557. On 2026-12-12 a card went to needs_you through the consequences gate and the orchestrator never heard of it; the card sat for hours. ADR 0038 stores the queues and says a restored notice is flushed "when the coordinator is idle", but two holes let a notice sit or vanish:

1. `take_notices` called a coordinator idle when it was not running and not connecting. After a restart the coordinator is reattaching to its held agent (no client yet), and the launch flush ran in that window. The notice left the queue, found no client, was buffered as a prompt and the Host opened a second connect.
2. Nothing flushed a coordinator's notices when its connect or reattach landed, when its transcript finished loading, or after a user message. Only a turn end did. A notice queued before the link existed waited for a turn that might never come.

The log of the incident shows it: at the 16:16 restart the orchestrator's session was told "coordinator notified" 22 ms after "reattaching to held agent", then "refusing to spawn a holder: a reattach is in flight; the message stays queued", then "agent exited". It got no prompt and no later notice was flushed to it for 32 minutes (no "coordinator notified" for it at 16:33:29) until the 16:48 restart.

## Decision

This supersedes only the delivery rule of ADR 0038 for coordinator notices; the storage rule (one `pending_queues` setting, JSON unchanged, cleared after the hand-over) stands.

1. A coordinator is ready when no turn, connect or reattach is in flight and its transcript is loaded. Until then every notice, urgent or routine, stays in `coord_queue` and in the stored setting.
2. `Host::send_queued` is the single place every readiness event goes through (connect landed, reattach landed or failed, transcript loaded, turn ended). For a coordinator it ends by flushing its notices, so any of those events wakes an idle orchestrator that has something waiting. Flushing with nothing queued, or while it works, does nothing.
3. A notice leaves the stored copy only after the hand-over, as before; a restored digest is still folded once into the queue, so it goes out once.

## Options considered

1) Flush from each landing site (connect, reattach, load): three call sites to keep in step. 2) A timer that retries: forbidden by the card, and it hides the cause. 3) One flush in `send_queued` (chosen): the sites already call it.

## Consequences

The `pending_queues` format does not change, so an older build reads the rows the new one writes and the reverse. A coordinator that never becomes ready keeps its notices stored instead of losing them. The keep-awake assertion counts working sessions; an idle coordinator is not one, so this change does not hold the Mac awake.
