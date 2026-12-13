# The Done effects of an expired lease, an integrate's ADR commits, plugin sends, GitHub checks and the launch resume run on the Host (amends ADR 0062 item 6, ADR 0067)

Status: accepted
Date: 2026-12-13
Card: #562

## Context

ADR 0067 left the daemon counting and logging at warn the effects of Done that only a window applied: expired leases, the ADR commits after an integrate, plugin ticks, check results and the launch resume. A daemon therefore never told the coordinator of a lost lease, never committed an ADR, never sent a plugin's message, never polled GitHub watchers and never resumed a cut integrate or a card left in validating, so app and daemon ended in different states.

## Decision

1. Each effect is a Host method run inside the actor, called the same way by app and daemon: apply_expired (fence workers, free target, plugins hear building to inbox, coordinator notice; told once per lease epoch), run_deferred_adr_commits (drains the deferred list), plugin_tick_effects (a plugin's send goes out on the Host; clipboard, open and plugin views stay parked), check_tick/checks_landed (the Host's own timer probes due watchers and sends the notes; the daemon starts the timer), resume_on_launch (unbriefed workers, cut integrate, council, validating, idle nudge; once per Host). 2. Done keeps only what a window shows: leases_expired and checks are gone, integrated carries a count, plugin_ticks carries window-only commands. 3. Rollout switch: the setting daemon-done-effects = 0 makes a headless Host skip the new parts (lease notice and plugin hook, deferred ADR commits, plugin sends, check probes, launch resume); a window's Host ignores it. Fencing and target freeing of an expired lease stay on, as before. 4. Card #558 holds: a worker is resumed only when its own loaded transcript says the brief never went out, by app or daemon alike. Each effect is tested by running the same scenario on the app's Host and the daemon's (headless) Host and comparing the database and what the agents were sent, and by applying it twice.

## Options considered

Keep applying them in the shell and have the daemon call the shell: rejected, it links GPUI (ADR 0067). A second executor in the daemon pump: rejected, two executors drift. No switch: rejected, a daemon that starts committing and resuming on upgrade is hard to roll back.

## Consequences

Easier: one implementation per effect, tested for app/daemon parity. Harder: a daemon now sends messages and runs git on its own; the switch is the rollback. Still only in a window: toasts (UiEffect), clipboard/open/plugin views, the board repaint and watcher list refresh. The daemon does not re-read its board cache on board_dirty (a pre-existing gap, not part of this card). Rollback: set daemon-done-effects to 0, or revert the commits.
