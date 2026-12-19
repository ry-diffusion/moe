# A worker's model is chosen by one pure function: spawn argument, card model, Opus for design cards, project pick (amends ADR 0051 and 0052)

Status: accepted
Date: 2026-12-19
Card: #745

## Context

The worker's model came only from the project's `worker_model` (role_pick). Design card #742 ran on Sonnet 5.5 and the orchestrator had no way to choose. The owner asked on 2026-12-18 that the design agent be Opus. The orchestrator's policy table (design, UI and sensitive work on Opus 5.5; ordinary work on Sonnet 5.5; Fable 5.2 only on explicit request) needs a per-card place to live.

## Decision

1. `cards.model` and `cards.agent` (nullable TEXT) are added by migration 10 -> 11 (ADR 0040: ordered MIGRATIONS entry, user_version stamped, moe.db copied to backups before the first gated open). Existing cards keep NULL and behave as before.
2. `board_add` and `board_move` accept `model` and `agent` (board_move: orchestrator only; an empty string clears); `board_list` shows both. `spawn_worker` accepts `model`.
3. `orchestra::model_pick::choose_worker_model` is the only place with the order: the spawn_worker argument, the card's model, the design default, the project's `worker_model`, then the engine's default. The design default is the constant `DESIGN_MODEL` ("opus"), applied only to Claude workers, to a card with FigCraft frames linked or a title starting with "Design" (any case) and no model of its own. It sits before the project pick because the owner asked for design cards to be Opus whatever the project's general worker model is; a card or spawn model still overrides it (so design-direction cards can ask for Fable 5.2).
4. An explicit model (argument or card) is named for the engine the caller declared (`agent` argument or the card's `agent`), else the orchestrator's engine. It counts only when that is the worker's engine (`allow_orch_choice_for_worker_model`, ADR 0051); otherwise spawn_worker is refused with the typed `WorkerModelError::OtherAgent` ("model_engine_mismatch: ..."). No session or worktree is made.
5. Autopilot spawns from the stored brief and reads the card, so it uses the card's model with no extra field. Each spawn logs the model and where it came from (tracing and a card event). The sidebar's worker rows and the board's cards show the model as a small chip.
6. The orchestrator prompt states the order and the engine rule.

## Options considered

Putting the design default after the project pick: rejected, a project that sets a worker model would keep running design cards on it, which is the #742 case. Storing the effective model on the card at each spawn: rejected, it would pin the card to the model of its first spawn and defeat later changes of the project pick; the choice is logged on the card instead. A model without an engine check: rejected, a Claude model id sent to Codex fails at the first turn, after the worktree and lease exist.

## Consequences

Design cards start on Opus by default, which costs more per turn; one constant changes it. The medium-term measurement (gate returns, time to done and tokens per model, escalation after two returns) and the Fable fallback of the policy are not part of this change: spawn now logs the model, which is the data they need. A card with `agent` unset and a model set is read as the orchestrator's engine, so a Codex model on a Claude orchestrator needs `agent=codex`.
