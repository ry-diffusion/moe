# Prepare every area first, then swap the Host's owner once in #502 (amends ADR 0055 stage (a) order)

Status: accepted
Date: 2026-12-11
Card: #501

## Context

ADR 0055 stage (a) put the sessions in an actor on the Runtime thread. Card #500 tried the actor and stopped: `Session` lives in `Host`, `Host` is a field of the `Moe` entity, and the shell reaches it through `.host.` (583 accesses in 61 files in ADR 0055's count). Moving only connect out would leave two owners of `Session`, the same half-handoff #462 refused. The on_event of `connect.rs` also mixes Host logic with UI effects, so connect cannot leave the entity before it is split.

## Decision

1. The order changes; the end state of ADR 0055 does not. All areas are prepared while the Host stays in the entity, then the owner changes once.
   - #501: split on_event into a Host part (`apply_agent_event`, permission rules, `profile_limits`, no GPUI, in moe-host) and UI effects (`ask_autofocus`, the quota_hit toast, notifications) emitted as typed Events the shell consumes; send, steer (now/next/later), queue and retry go through `SessionEdit` or typed Commands (ADR 0058). Still on the entity.
   - #503: the session areas of the shell (connect, migrate, retry, load, host_sessions, read, write, send, queue) stop touching `self.host` and use read-models and Commands.
   - #463: the same for orchestration (coordinator, cards, council, autopilot).
   - #464: the same for settings, plugins and MCP.
   - #502: the swap. The Host leaves the entity for the Runtime with a mailbox, `pump_in_process` goes away, connect, reattach, migrate and retry run in the actor with the generation (ADR 0031/0033) and reattach (ADR 0042) tests on the actor, quit under 0.5 s, the measurements, the final design ADR.
2. A ratchet counts `.host.` in the shell's non-test code (`crates/moe/src`) and only goes down. It reaches 0 by #464; #502 does not start before that.
3. At no point is there a second owner of `Session`. Until #502 the entity owns it; at #502 the actor owns it. No card in between moves a part of it.
4. `pending_queues` (ADR 0038) and `session_chunks` (ADR 0035/0045) keep their bytes; the `pre-card-500.db` fixture proves it on every card of the sequence.

## Options considered

Move connect first into an actor with the Host still in the entity: rejected, two owners of `Session`. Swap the owner and fix the 583 accesses in the same card: rejected, too large to review or gate. Keep the order of ADR 0055 and the #500 split: rejected, #500 showed it cannot be finished without this preparation.

## Consequences

Easier: each preparation card is small, behaviour-preserving and gated alone; the swap in #502 becomes mechanical. Harder: the sequence is longer and a card in the middle shows no user-visible gain; `.host.` stays in the shell until #464. Not done here: the actor, the mailbox and the performance numbers.
