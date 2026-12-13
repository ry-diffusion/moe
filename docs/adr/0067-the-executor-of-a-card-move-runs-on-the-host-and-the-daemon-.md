# The executor of a card move runs on the Host, and the daemon applies a move's effects (amends ADR 0051 item 2, ADR 0062 items 5 and 6)

Status: accepted
Date: 2026-12-13
Card: #559

## Context

ADR 0051 left `plan_card_move` on the Host and its execution (`after_card_move_planned`: persona step, gates, lease renewal, send-back, target sweep, consequences, fence of a lost worker, coordinator notice, plugins) in the shell, on the entity. The daemon (ADR 0062) could therefore not move cards in a useful way: it counted `Done.card_moves` and logged them at warn, so a move to validating never ran the gates, and `board_move` and `stop_session end:true` were answered "not available in the daemon yet". The Host already had every piece the executor calls (`notify_coordinator`, `note_routine`, `send_system`, `consequences_before_integrate`, `stop_finished_agents`, `halt_fenced_worker`, `cancel_turn`, `spawn_reviewer`, `plugins.card_moved`), and `mailbox` lets background work post back to the actor.

## Decision

1. `Host::apply_move_plan` (`moe-host/src/orchestra/move_exec.rs`) executes a `MovePlan`, without GPUI. `move_card_planned` (a move with no epoch) and `card_landed` (a fenced write that already landed) both call it inside the same actor message, so every door ends in the same state.
2. The gates run on the Host's runtime: `run_card_gates` takes the one-run-per-card guard and a gate slot, and the verdict comes back as a mailbox message (`gates_done`, then `gate_failed_decide` after the awaited heal bump). The whole verdict path (pass to reviewer, no space, requeue, stuck infra, heal, escalation) moved with it, unchanged.
3. `CardMoved` shrinks to the card and its board view. What only a window does is the repaint and the board mirror: the desktop applies `Done.card_moves`, and the daemon feeds the same view to its hub. The daemon no longer counts and warns `card_moves`.
4. `board_move`, `stop_session` (with `end: true`) and `dismiss_task` are served by `moe_host::mcp_serve::serve_prepared` for both: the own-card and epoch rules (`move_precheck`), the fenced write (`move_write`, awaited on moe-io) and `Host::stop_planned`. The desktop's `move_step` and `stop_planned` use the same functions; a move comes back as `UiEffect::Moved`.
5. The daemon sets `Host::headless`: its Autopilot starts workers only for a project whose stored setting is `1`. The app's default ("on when an orchestrator is open") does not apply, so the claim of ADR 0062 holds in code. The explicit setting for a daemon is card #564.

## Options considered

Keep the executor in the shell and have the daemon call the shell: rejected, it links GPUI. Park the plan and execute it in the daemon's pump (a second executor): rejected, two executors drift; the app and the daemon must end in the same state (tested). Run the gates in a daemon-only thread: rejected, same reason.

## Consequences

Easier: one executor, tested by moving the same card through the daemon's handler, the app's fenced door and the app's click and comparing the database. A move the Host makes itself (gates, council, integrate, lease) now runs its effects at once, where before it waited for a window to drain `Done`. Harder: effects that need a person (a toast) still need a window; the daemon ignores `UiEffect`s. Lease expiry and the other parked effects of ADR 0062 item 6 (plugin ticks, integrate's ADR commits, retry sends) are still only counted in the daemon: they are the next cuts of the series. Rollback: revert the commits; the plan types did not change.
