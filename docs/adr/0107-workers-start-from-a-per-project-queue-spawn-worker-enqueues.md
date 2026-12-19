# Workers start from a per-project queue: spawn_worker enqueues (end, next, now with a safe pause) instead of refusing, behind a flag (amends ADR 0082 and 0092)

Status: accepted
Date: 2026-12-19
Card: #737

## Context

With every worker slot taken, spawn_worker was refused with "WIP limit reached" (ADR 0092). To impose an order the orchestrator had to stop a worker to free a slot, or add false depends_on, and Autopilot started whichever unblocked inbox card was oldest (urgent first), not the one the user wanted next. ADR 0082 makes Autopilot skip a card whose worker the orchestrator stopped, so freeing a slot by stopping also parks the victim until someone moves it by hand.

## Decision

1. The ready inbox cards of a project (no open blocker, not bundle members) form its start queue, saved in cards.queue_pos (migration 10 to 11; NULL sorts after queued cards by age, the old order). Autopilot, when the queue is on, always takes the first of that order: the order replaces "urgent first, then oldest" (a blocked, briefless or held card is skipped so one stuck card does not stall the line). 2. The queue is behind the per-project setting queue:<project> = 1, off by default. With it off nothing changes, including the WIP refusal text, which stays the API fallback. 3. With it on and the slots full, spawn_worker never errors: its new `queue` argument is end (default, ENQUEUE(-1)), next (top of the line) or now (ENQUEUE(POP_FIRST)); the reply is {queued, position, message}. A free slot always starts at once. The brief is stored so Autopilot can start the card later. board_move takes queue_position (inbox cards) to reorder; board_list shows queue_position and paused. The board's inbox lane shows the line with the place, a drag reorders it and the card menu has Start now, Next and End of the line. 4. now with full slots pauses ONE worker: only a card in building, with a session, not urgent (never validating, ready, integrating, needs_you or urgent); the youngest such card is the lowest priority. The pause (Db::pause_worker_card, one transaction) puts the card back in the inbox at the top of the queue, drops the lease and bumps the epoch, keeps the worktree, branch and session (halted, not archived) and writes a `paused` event in the card log. If nobody can be paused the new card takes the top of the line and the reply says why. 5. Amends ADR 0082: a pause is not a `stopped` event, so Autopilot does start the paused card again (it is first in line). The orchestrator's stop_session end still parks the card as ADR 0082 says. 6. Amends ADR 0092: when the queue is on, a full WIP count answers with a place in line instead of a refusal; the counting rule (workers in building or needs_you with a session) is unchanged. 7. When the paused card is started again, the same session is told to continue from where it stopped with its new lease epoch, without a brief; if that session is gone, the card starts fresh in the same worktree.

## Options considered

Keep refusing and let the orchestrator manage order: rejected, it is the workaround that caused this card. Fake depends_on to force order: rejected, it hides real dependencies. Preempt by stop_session end: rejected, it archives the session (context lost) and ADR 0082 parks the card. Pick the victim by queue position: building cards have none, so age is the stable proxy. Urgent cards jumping the queue: rejected for Autopilot, the explicit order is the user's; they are only protected from being paused.

## Consequences

Orchestrators can enqueue without a retry loop and can order work; the user sees and reorders the line. Turning the flag on changes Autopilot's order (urgent no longer first); the orchestrator uses next or now for urgent work. A paused worker loses its running turn (cancelled) but not its conversation. Remote clients (web, daemon commands) get the place in CardView.queue_place and the MCP tools; QueueCard and QueueReorder protocol commands are not added yet, so reordering by drag is desktop-only for now. Anything parsing the old WIP refusal keeps working while the flag is off.
