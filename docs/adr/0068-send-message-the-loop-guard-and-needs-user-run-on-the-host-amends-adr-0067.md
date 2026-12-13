# `send_message`, the loop guard and `needs_user` run on the Host (amends ADR 0067, ADR 0062 item 5)

Status: accepted
Date: 2026-12-13
Card: #560

## Context

ADR 0067 moved the executor of a card move to the Host. `send_message` stayed in the shell: its delivery (`deliver_planned`, the steer) used the entity, the loop guard lived on the entity, and `needs_user` (the fourth identical message reaches the user's card) was a second copy of `Host::needs_user`. The daemon therefore answered "not available in the daemon yet".

## Decision

1. `LoopGuard` is a field of `Host`. `Host::guard_repeat` is the only guard; the entity has none.
2. `Host::deliver_planned` (`moe-host/src/relay.rs`) delivers a decided message (send, steer, queue, interrupt), asks `Host::steer` to steer, and saves `pending_queues`. The shell's `deliver_planned`, `guard_repeat`, `needs_user`, `steer` and `steer_blocks` are gone; the app's click path (`Send`/`Steer` commands) and the MCP tool both call it.
3. `send_message` is in `mcp_serve::SERVED`: the desktop and the daemon answer it with `serve_prepared`. A session brought back from the archive comes back as `UiEffect::Repaint`.
4. `needs_user` is `Host::needs_user` for the guard and the round limit: the card moves to `needs_you` with the question and the council is asked; with no card a toast effect is parked.
5. No format change: the queue is saved by the same `persist_pending`, so `pending_queues` is byte-identical and nothing migrates.

## Consequences

Easier: one path for a message between sessions; the loop guard blocks the same loop in both programs and the question reaches the same card. Harder: the app's `Send` command now waits for the Host's answer inside the write queue (it did not before for the delivery itself), so a slow actor delays the next write command, not the UI thread. Rollback: revert the commits; no data changed.
