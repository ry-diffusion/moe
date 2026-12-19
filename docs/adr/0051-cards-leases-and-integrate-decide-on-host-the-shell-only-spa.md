# Cards, leases and integrate decide on Host; the shell only spawns and shows

Status: accepted
Date: 2026-12-09
Card: #451

## Context

ADR 0050 left the orchestra's card, lease and integrate logic as `impl Moe` over `Context<Moe>` in the shell. Card #450 set the pattern for sessions: sync `impl Host` methods decide and return outcome values; the shell executes them. Card #451 applies it to the cards (`orchestra/cards`), the leases and the integrate. The card spec also named `Change` variants and running the integrate on the Host Runtime; the orchestrator decided (decision log, #451) that async stays on `cx.spawn` until card #454 moves it to the Runtime.

## Decision

1. Decisions live on `Host` and are sync: `plan_card_move` returns a `MovePlan` (persona step, gates, lease renewal, send-back, target to free, stop worker, coordinator notice); `spawn_refusal`, `lease_beats`, `idle_compactions_due`, `halt_idle_agents`, `expired_leases`, `stop_finished_agents`, `worker_resumed`, `request_integrate` and `integrated` return values the shell acts on. The card rules (`tool_allowed`, fencing, gate-failure rule, refusals) and the merge logic (`integrate_with`, conflict retry) moved to `moe-host` with their tests, unchanged.
2. The shell (`impl Moe`) keeps what needs GPUI: `cx.spawn`, the gates and reviewer sessions, the agent stops, the warm-up, the notices and the repaint.
3. Lease and epoch writes stay one awaited check-and-set on moe-io (#314): `lease_tick_job` (heartbeats, then expiry, in one job) and `release_orphaned_job` are async functions in the host, never `store::send`.
4. The integrate is an `IntegrateJob` the host hands out after `request_integrate` agreed (lane, blockers, serial merges, assessed revision) and marked `integrating`. `IntegrateJob::run` runs the merge and the gates on a gate slot thread and is awaited, so it never blocks the UI; a slow-gate test proves the caller stays responsive. The gate config is read before the merge, as before.
5. No new `Change` variants were added: the sessions pattern (#450) does not use them for decisions, and a variant with no listener would be decoration. The board already repaints through `board_changed`. They come with the actor in #454.

## Options considered

Add `Change::Board`/`Change::Lease` now: rejected, no listener needs them before the host is an actor (#454). Run the integrate on the host Runtime now: rejected by the orchestrator for this card; `IntegrateJob::run` is a future so the move is one `runtime.spawn` in #454. Keep the logic in `impl Moe`: rejected, it blocks the daemon split (ADR 0049).

## Consequences

`moe-host` now owns the decisions and their tests; a daemon can reuse them. The shell's `orchestra/{cards,leases,integrate}.rs` shrink to spawn-and-show code. Card #454 moves the `cx.spawn` sites onto the Runtime. Moving files was safe because #354 and #450 had landed. Tests: `plan_tests`, `host_tests` (leases) and the integrate tests in `moe-host`; the #449 lease round trip, the #348 stale-epoch tests and `host_runs_without_gpui` are unchanged. Known flake, not from this card: store tests that share the process-wide writer (`a_quit_whose_writes_fail...`, `an_edit_after_load...`) fail now and then when other tests write through `store::save` in parallel; the new lease tests avoid that on purpose.

### Update (card #745): the worker model

The model of a spawned worker is chosen by ADR 0106: the spawn_worker argument, the card's `model`, Opus for a design card, then the project's `worker_model`. A model named for another engine than the worker's is refused.
