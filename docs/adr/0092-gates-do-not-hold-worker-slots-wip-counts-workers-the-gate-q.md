# Gates do not hold worker slots: WIP counts workers, the gate queue has its own limit (amends ADR 0088)

Status: accepted
Date: 2026-12-15
Card: #711

## Context

Over 7 days a card waited 4.8 h on average for a worker to start; the work took 0.7 h. A gate takes about 39 min and each one held one of the 3 WIP slots (spawn_worker of #707 was refused with "1 workers + 2 gate runs busy, limit 3"), so while two gates ran only one worker could work. ADR 0088 already has a gate queue (FIFO, disk estimate, serialising under 2x) that bounds how many gates run at once, so the WIP count was a second, redundant limit on the same builds.

## Decision

1. The WIP limit counts only workers in building/needs_you with a session (Card::in_wip). spawn_worker and Autopilot look only at that; a running gate never refuses a spawn. The per-project worker limit keeps its value (setting wip:<project>, default 3).
2. Gates are limited only by the gate queue: DEFAULT_GATE_SLOTS = 1 (it was a constant 2 shared with the WIP count) until the disk cost of two gates is measured; the machine-wide setting `gate_slots` (1..=4) raises it. The 0088 rules are unchanged and sit on top of the cap: with gate_disk_queue on, a gate waits for estimate + min_free, and under 2x the estimate gates run one at a time even if the cap is higher. With gate_disk_queue off only the cap applies.
3. The refusal text keeps its prefix and tail and shows both counts separately: `WIP limit reached (workers W/L · gates G/C). Wait for one to finish, or do it yourself.` W = workers building, L = worker limit, G = gates running, C = gate cap. Only W >= L refuses. The board header reads "3/3 trabalhando · gates 1/1" and the tray "· gates G/C" (the gates part appears only while one runs).
4. Coordinators read the new accounting: gates no longer reduce worker slots; a card in validating waits in the gate queue, not for a worker slot.

## Options considered

Keep counting gates in WIP: rejected, it is the 4.8 h wait. Raise the gate cap to 2 now: rejected, disk for two gates is not measured (ADR 0088 measurement: 2.3 to 8.8 GB each) and gate_disk_queue is off by default; 1 is safe and `gate_slots` raises it. A per-project gate cap: rejected, the queue and the disk are machine-wide.

## Consequences

Workers fill all their slots while gates run, so cargo builds from workers and one gate overlap more (CPU and disk); with the cap at 1, validating cards queue longer than with the old 2, but they no longer block workers. Anything parsing the old refusal text "N workers + M gate runs busy, limit L" must read the new format. Raise gate_slots to 2 after measuring disk with gate_disk_queue on.
