# Autopilot, council, coordinator and consequences decide on Host; the shell only spawns and shows

Status: accepted
Date: 2026-12-10
Card: #452

## Context

Card #451 (ADR 0051) moved the cards, leases and integrate to `impl Host`. Autopilot, the council, the coordinator notices and the consequences gate were still `impl Moe` over `Context<Moe>`, mixing decisions with `cx.spawn`, toasts and repaints. The card spec named `Change` variants; the orchestrator decided (decision log, #452) to follow the #450/#451 pattern: sync decisions return outcome values, no `Change` variants for sync decisions, async stays on `cx.spawn` until card #454 moves it to the Runtime.

## Decision

1. Decisions live on `Host` and are sync. Coordinator: `queue_notice`, `hold_routine`, `routine_due`, `take_notices`, `forget_coordinator`. Council: `council_admit` (guardrails, once-only, per-card limit, budget counting councils still running, ADR 0043) returns `Admit`; `Run::deliberate` is the blocking model call and the spend upsert; `council_finished` stores the verdict and returns an `Action`; `resume_plan`; `overturn_check` and `overturned` (the flip itself stays one awaited `store::call` on moe-io, #351). Consequences: `consequences_begin`, `consequences_checked`, `consequences_computed`, `unreported_notice` and `consequences_gate_step` returning `GateStep` (ADR 0030). Autopilot: `autopilot_integrate_step`, `autopilot_spawn_gate`, `autopilot_spawn_pass`, `take_batch_toast`, `restart_step`, `bundle_finished`, `restart_now`, `quiet_base`.
2. The shell keeps what needs GPUI: `cx.spawn`, the toasts and macOS notifications, moving cards (`move_card`), answering a permission prompt, telling a worker, and the repaint.
3. Behavior is unchanged: the council budget, the atomic overturn, the consequences hold and the order of coordinator notices (urgent first, a waking notice carries the held digest before itself) are locked by tests in `moe-host`. The `pending_queues` write format and the council spend upsert (`add_spent`) are untouched.
4. Host tests do not depend on the machine: the claude CLI's presence is a parameter of the inner functions (`gate_step`, `spawn_pass`), settings live in the process's in-memory store under temp project paths.

## Options considered

Add `Change` variants for notices and council results: rejected, as in ADR 0051, no listener needs them before the host is an actor (#454). Move the council deliberation onto the Runtime now: rejected, it stays a background-executor task awaited by `cx.spawn` until #454; `Run::deliberate` is a plain blocking function so the move is one `runtime.spawn`.

## Consequences

`moe-host` owns the Autopilot, council, notice and gate decisions and their tests; a daemon can reuse them. The shell's `orchestra/{autopilot,council,consequences,coordinator}.rs` shrink to spawn-and-show code. Card #454 moves the remaining `cx.spawn` sites onto the Runtime.

### Update (card #745): the worker model

The model of a spawned worker is chosen by ADR 0106: the spawn_worker argument, the card's `model`, Opus for a design card, then the project's `worker_model`. A model named for another engine than the worker's is refused.
