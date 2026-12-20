# Heavy commands go only through run_task: declared tasks, a queue per kind, a detached runner, refusal in the adapters (amends ADR 0114, 0070, 0004)

Status: accepted
Date: 2026-12-20
Card: #824

## Context

ADR 0114 put the heavy work of every project on one machine-wide queue, but the agents still ran cargo/npm in their own shell: they blocked their turn, raced the gates for disk and CPU, lost their output when they stopped and gave the model nothing between start and end. The model had no way to know why a build waited, and Codex/AGY in bypass mode ask no permission at all, so a prompt rule alone is not enforcement.

## Decision

1. Tasks are declared in `.moe/tasks.toml` (`[[task]] name, cmd` with `${args}`, optional `queue`, `confirm`; top-level `enforce` and `defaults`). Moe ships defaults for Rust (build, check, clippy, test, nextest) and Node (build, test, lint); declared tasks win over defaults. The list goes into the worker prompt like memory.md, and a changed tasks.toml sends the model a short message with the new list.
2. The MCP tool `run_task {name, args?}` (plus action list/cancel) is the only way to run lint, format check, typecheck, build, test, bench, bundle, migrations and deploy. Each kind has its own queue built on ADR 0114's `Queue::named(<kind>)` (own cap and priority); deploy and migrate are per project (`deploy-<slug>`); the heavy kinds (typecheck, build, test, bench, bundle) then take the heavy queue at Worker priority, so gates and integrate still go first. Deploy keeps the confirmation rules: a Deny rule refuses it, and it needs bypassPermissions or a Bash Allow rule matching the rendered command.
3. A detached runner (`moe task-run`, setsid, own process group) waits in the queues and runs the command; it survives the agent and Moe. Files live under `$TMPDIR/moe-queues-<uid>/tasks/<project-slug>/`: `<id>.json` record, `<id>.txt` full ANSI-free log, `<id>.summary.txt` with the first errors; `status.txt` at the root has every queue; gate and integrate logs become `<id>-gate-<phase>-<folder>.txt` and the "gate falhou" note carries the path. Rotation keeps 50 runs or 7 days per project. Only data the user's commands produced is written (no account data, HTTP cache or conversation). Log retention is owned by the Host's run_task module (`rotate`, `disable_cleanup`).
4. A Host monitor (125 ms while a run is live) sends the model short state messages: queued (in the tool reply, with the reason and numbers), started (only if the turn is running), done/failed with at most 20 error lines plus the log path (always, steered or as a note), cargo/nextest progress throttled to 8 Hz for the UI. A `.delivered` marker prevents repeats after a restart. A live run renews its card's lease. A run whose agent stopped becomes a Moe terminal tab (`moe task-attach`).
5. Enforcement (amends ADR 0004): the Claude adapter adds a PreToolUse Bash hook (`moe task-guard`) via `--settings`, merged with the attribution settings, and denies in can_use_tool; the Codex adapter declines the commandExecution approval and steers the refusal, and in bypass mode steers it once per item after the fact; cargo, npm, pnpm, yarn and bun get PATH shims (`moe tool-shim`) that cover AGY and Codex bypass. All refuse with exactly "DO NOT RUN `<cmd>` directly anymore. Use run_task {name: \"…\", args: \"…\"}"; shell lines are split on && || ; | & newlines, subshells, $(), sh -c, env prefixes; commands that match no task run free, and the light list (git, ls, rg, cargo fmt, cargo metadata, …) lives in one file, `moe_core::tasks::LIGHT`. Everything is keyed on env MOE_TASK_GUARD=1, which the runner removes.
6. Switches: Settings › Advanced › run_task (on by default) and `enforce = false` in a project's tasks.toml. Turning it off cancels the queued runs and removes their logs and status.txt; already-connected agents keep their env until they reconnect.
7. Watchers (amends ADR 0070): run_task state messages are not ADR 0070 Watcher records; those still watch external targets (PRs). #586 (WakeToFix/OpenCard) is unaffected and builds nothing run_task needs.
8. The composer footer shows the session's tasks and the machine total (wait reasons with numbers, popover with cancel and open in terminal, Moe's gates included); the board header shows the queues apart (Build 2/3 · Test 1 na fila · Deploy livre).

## Options considered

Prompt rules only: lost, bypass modes ignore them. Running tasks inside the agent's own shell with a wrapper: dies with the agent and still blocks the turn. One queue for everything: a lint would wait behind a 10-minute test. Reusing ADR 0070 Watcher records for the state messages: they persist user-chosen targets; a run's lifetime is minutes and its record file is enough.

## Consequences

Agents end their turns while builds run and hear back with the first errors and a log path. Known limits: Codex in bypass mode can only be steered after the fact for declared commands that are not shimmed; AGY is covered by the shims only. Gate steps do not show "Clippy… 1/3" counts yet. Any new heavy tool needs a shim or a default task to be enforced. Logs live in $TMPDIR and may be cleared by the OS; that is acceptable since they are recent-run artifacts.
