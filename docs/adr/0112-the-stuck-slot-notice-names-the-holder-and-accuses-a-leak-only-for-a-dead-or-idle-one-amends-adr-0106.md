# The stuck-slot notice names who holds the slot and says "leaked" only for a dead or idle holder (amends ADR 0106 item 3)

Status: accepted
Date: 2026-12-19
Card: #798

## Context

On 2026-12-19 "gate slots look stuck … a slot may be held by a process that never ended" fired several times and every time was false: a live gate was compiling or running nextest, the line was long (gates of several projects share one slot), or the disk was full. ADR 0106 item 3 fixed only the disk case.

## Decision

1. At the wait limit the card gets a watcher (`gate_stuck::watch`) that looks at the slot holder every 2 min (gate trees are found by the `# moe-gate` marker in the process list) and tells the coordinator **once per card and cause** (queue, disk, leak).
2. **Advancing** means the holder's process tree used at least 1 % of one core over a 3 s sample at the check. Output is not used: the runner buffers it until the gate ends.
3. Live and advancing: "gate slot busy, not leaked", naming the holder (card, directory, step, age) and how many gates wait in front. Disk wait: ADR 0106's text. The old phrase ("a slot may be held by a process that never ended") stays only for a holder not advancing for 10 consecutive minutes of checks, or no gate process found for that long, with the pid when there is one. A first look never accuses.
4. Where the process list carries no marker (Windows) the notice states the facts and does not rule a leak in or out.
5. The keys are separate from ADR 0088's ENOSPC notice (`first_enospc`, own set and text); a test checks they do not suppress each other.

## Consequences

A real leak is told about 10 min later than before (the idle clock), a fair price for no false alarms. A gate blocked on I/O with no CPU for 10 min is called a leak (it is not advancing). Live output tracking would need the runner to stream; not done.
