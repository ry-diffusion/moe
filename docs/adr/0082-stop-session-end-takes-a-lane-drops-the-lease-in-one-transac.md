# stop_session end takes a lane, drops the lease in one transaction, and Autopilot never restarts a card the orchestrator stopped until a later move or spawn (amends ADR 0051 and 0073)

Status: accepted
Date: 2026-12-14
Card: #615

## Context

Seen on #494 (2026-12-13): the orchestrator ended the worker of a parked card with stop_session end=true to free a slot. ADR 0051's stop sent the card to the inbox (a release write, then a separate move), and Autopilot, which starts any unblocked inbox card with a stored brief, relaunched it before the orchestrator could move it to needs_you. It happened twice. ADR 0073 keeps a coordinator-held building card out of the inbox, but a worker's card has no such shield once its lease is gone.

## Decision

1. stop_session (MCP and the protocol's Command::Stop) takes an optional lane, valid only with end: inbox (default, today's behaviour) or needs_you. An unknown lane is the typed error StopError::UnknownLane, another real lane is StopError::NotAStopLane, and a lane without end is StopError::LaneWithoutEnd; all are refused before anything is stopped. 2. Db::stop_worker_card runs the lease drop (holder and lease cleared, epoch bumped to fence the old worker), the lane change and the card_events rows in one SQLite transaction, so no Autopilot read sees the card in between; the host's cache change plus that single write replace the old release plus move. 3. The same transaction records a card_events row of kind stopped after the move row. Autopilot (TickReads.stopped, one query, Db::stopped_cards) does not start an inbox card whose newest move, lease or stopped event is stopped; any later move (user, orchestrator board_move) or lease (spawn_worker) writes a newer event and clears it. The rule is a recorded event, not memory, so it survives restarts and the daemon. 4. The change is not gated by cfg(debug_assertions): "debug builds only" in the card means we build and test in debug; a profile-gated fix would leave the shipped build with the bug. 5. The orchestrator prompt and the stop_session tool description document the lane argument. ADR 0073's coordinator hold is untouched: it covers building cards held by the coordinator session, while this rule covers inbox cards whose worker was ended; spawn_worker and board_move remain the explicit actions that clear it.

## Options considered

Only the lane argument: rejected, a stop without lane (the default) would still bounce to the inbox and be relaunched. A hold flag column on cards: rejected, a schema change for what card_events already records and orders. In-memory 'recently stopped' set in Autopilot: rejected, lost on restart and not shared with the daemon. Making Autopilot skip every card with a worker-ended note: rejected, a note is not ordered against later moves. A cfg(debug_assertions) gate: rejected, see decision 4. Allowing any lane for stop: rejected, validating would start gates and done would skip integrate.

## Consequences

The orchestrator can free a slot and park the card in one call. A card ended without a lane stays in the inbox but Autopilot will not start it until someone moves it or calls spawn_worker, so a forgotten inbox card now waits for the orchestrator instead of restarting itself; the move notice already tells it. Autopilot's tick reads one more query (six reads, still constant in the number of cards). Command::Stop gained an optional lane; the golden fixtures are unchanged because it is omitted when none. Expired leases (expire_leases) are not stops and still return cards to the inbox for Autopilot.
