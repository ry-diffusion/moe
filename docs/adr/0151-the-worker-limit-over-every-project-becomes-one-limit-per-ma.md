# The worker limit over every project becomes one limit per machine (amends ADR 0114 and 0144)

Status: accepted
Date: 2026-12-24
Card: MOE-1175

## Context

ADR 0114 item 10 caps the workers of all projects together (setting global_wip), to protect the one computer that built everything. Since ADR 0134 a project may run its tasks and gates on another machine, so projects that share no core and no disk still competed for the same slots. The user asked for the limit to be per machine (2026-12-24).

## Decision

1. Each machine has its own worker limit: this computer and each machine of the user's list. The setting is machine_wip:<machine>, with "local" for this computer; 1 to 64, and 0 turns it off.
2. A card counts on the machine of its project's environment (env:<project>, ADR 0134), or on this computer when there is none. What counts does not change: cards in building with a worker. needs_you, gates and the cards the orchestrator holds do not.
3. A card starts only with a slot in its project (wip:<project>, unchanged) and on its machine. spawn_worker, the start queue and Autopilot use the same check. The refusal starts with "WIP limit reached" and names the machine: "devbox 6/6".
4. Migration: at each start, Moe gives every machine without a limit the number global_wip has (4 when it was never set, 0 when it was off). A machine that has a limit is not touched, so running it again changes nothing. global_wip is not deleted: it is the fallback of a machine with no limit of its own, such as one just added to the list. Removing that fallback needs a later card, once the migration is verified on the user's machines.
5. The user sets the limits in Settings → Machines. In the protocol, list_machine_workers (Read) and set_machine_worker_limit (LocalOnly) are new. set_global_worker_limit stays for older clients and sets the same number on every machine; global_worker_limit in the board settings is now the limit of the project's machine. PROTOCOL stays 1.
6. The board header shows the workers of the project's machine against its limit, and how many projects wait for a slot there.

## Options considered

Keep the global limit above the machines' limits: it would still make projects on different machines compete, which is what the user asked to end. Put the number in task-hosts.toml: this computer is not in that file, and the file is a list of addresses. Add fields to the board settings reply: it changes the recorded wire fixtures of an existing reply, and a separate command also serves the machines screen. Remove set_global_worker_limit: it breaks older clients.

## Consequences

Projects on different machines no longer wait for each other. Right after the migration the total may be higher than before, because each machine starts with the whole old number, until the user sets each one. Agents still run on this computer whatever the project's machine is, so many workers of a remote project still use this computer's memory; the limit counts where they build. Changing a project's machine moves its running workers to the other machine's count at once, and stops none. Renaming a machine in Settings carries its limit; renaming it by hand in the file makes it start from global_wip.
