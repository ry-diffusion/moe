# The user chooses, per project, the machine its tasks and gates run on (amends ADR 0124, 0088 and 0114)

Status: accepted
Date: 2026-12-23
Card: #1085

## Context

ADR 0124 lets one task run on another machine, but the card gate and the integrate gate always ran on this computer. A project whose stack only works on Linux could not be verified here at all, and heavy gates of several projects compete for the same cores and disk.

## Decision

A setting per project (`env:<project>`) names one of the user's machines, or none for this computer. Only the user sets it, in the composer's machine menu. Tasks, the card gate and the integrate gate of that project run there; the choice is above the task's own `on`, and an agent cannot send the run elsewhere. Deploys, migrations and tasks declared `on = "local"` stay here. A remote gate waits in that machine's queue (one at a time) and takes no gate slot, load check or disk reservation of this computer. The remote command prints an end line with its exit code; the result judges the code only when that line arrives and matches. Otherwise the machine failed: the first time the gate is queued again, the second time in a row the card goes to needs_you and the coordinator is told.

## Options considered

Only the task's `on` in tasks.toml: the gate would still run here, and the choice is the user's, not the repository's. Fall back to this computer when the machine is down: it would give wrong results for projects that only work there. Treat a lost connection as a failed gate: it would send a worker to fix code that is fine.

## Consequences

This computer is freed from whole projects. The machine gets one commit without history, so a gate that compares with the base branch does not work there. A run does not survive a dropped connection (card #1035). The machine needs the project's toolchain, services and private files, which the user sets up.
