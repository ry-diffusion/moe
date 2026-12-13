# A card the orchestrator moves to building with no worker is held by its coordinator session, not by a lease clock (amends ADR 0051)

Status: accepted
Date: 2026-12-13
Card: #567

## Context

The prompt tells the orchestrator to board_move a card to building when it does the work itself. Such a card has no worker, no holder and no lease, so expire_leases (UNHELD_GRACE, 120 s) sent it back to the inbox ~2.5 min later with an URGENT notice, and Autopilot tried to spawn a worker for work already in progress (seen on #566). Worker leases and the silent-worker timeout must stay as they are (ADR 0051).

## Decision

In move_write, when the coordinator moves a card into building and nobody holds it, Db::hold_for_coordinator makes the project's live coordinator session the holder (session_key, no lease_until) and logs "held by the orchestrator". expire_leases skips building cards whose holder is a live (non-archived) coordinator session, and sends back to the inbox a building card with a holder but no lease whose session is archived or gone. plan_card_move starts no lease clock for a coordinator holder, and spawn_refusal ignores the coordinator when checking for a live worker session, so spawn_worker can still hand the card to a worker (Db::lease replaces the holder). Autopilot picks only inbox cards, so it never starts a held card.

## Options considered

A lease for the coordinator renewed by its turns: rejected, the coordinator idles between turns for far longer than the lease, so it would still expire. A new column or flag on cards: rejected, a schema change for what session_key plus the sessions table already say. Exempting by move note or by missing holder alone: rejected, it would also shield forgotten hand moves (#486).

## Consequences

The orchestrator can work a card itself without it bouncing. A held card is orphaned only when the coordinator session is closed or archived; then it returns to the inbox as before. Worker leases are untouched. The hold is taken only on the coordinator's board_move; UI/user moves behave as before.
