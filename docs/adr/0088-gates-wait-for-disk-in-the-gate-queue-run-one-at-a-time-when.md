# Gates wait for disk in the gate queue, run one at a time when it is tight, and go back to the queue on ENOSPC (amends ADR 0036 item 3, ADR 0041, ADR 0043)

Status: accepted
Date: 2026-12-14
Card: #629

## Context

On 2026-12-13 three gates (#607, #608, #612) ran together; the disk went from 7 GB to 0.1 GB and all three failed with ENOSPC. The cards went to needs_you ("the code was not judged") and a person freed disk and re-sent them. ADR 0036 only checks free space before a worker starts or an integrate runs, never before a gate. Measured in ADR 0072: a worker target really costs about 2.3 GB unshared, so three gates need roughly 7 GB.

## Decision

Behind a per-project setting `gate_disk_queue = true` in .moe/worktree.toml (read from the project root; default false keeps today's behaviour until verified):
1. A gate starts only when free disk (smaller of the checkout and Moe data volumes) is at least its estimate + min_free_gb. The estimate is the last measured gate of the project (unshared bytes of the worker target, clamped 1..16 GB, kept in memory), else 8 GB. Otherwise it stays in the gate slot queue, the card stays in validating, and a card log line "esperando disco: X GB livres, a gate precisa de Y GB" says why. It polls every 10 s; waiting holds no slot; FIFO is kept (only the head asks the disk).
2. While free disk is below 2x the estimate, a gate starts only when none runs, even if the slot cap is 2.
3. A gate that fails with ENOSPC goes back to the gate queue (still validating, no heal attempt counted, the code was not judged) instead of needs_you, and the orchestrator gets one notice per card (reset when the gates pass).
4. While at least one gate waits for disk, every autopilot tick runs the urgent target sweep (ADR 0056/0065), throttled to once per 2 minutes, instead of waiting for the hourly schedule.
Integrate keeps its own floor (ADR 0041 item 3) and is not changed.
5. **A gate never outlives its owner** (not behind the setting; it fixes a leak). A card that leaves validating bumps its gate generation and its running gate is killed (the shell is found in the process table by the `# moe-gate #<card>` marker and its process group gets SIGKILL); a queued run of an older generation starts nothing and frees its place in line, and the result of a stale run is dropped. At the first autopilot tick after a start, gate shells whose parent is init (their Moe died) are killed; their cards are still validating, so the gates run again under the new Moe. Seen 2026-12-14: a gate of card #624 ran 52 min on a 1200 s limit because the timeout lives in the thread that waits for the process, and that thread died with the restart.

## Options considered

Failing as before and relying on people: rejected, that is the incident. A global switch: rejected, per-project lets us verify first. A fixed 8 GB with no measurement: rejected, a measured cost self-corrects; 8 GB stays only as the first guess (it is conservative against the ~2.3 GB measured in ADR 0072, so the first gate may wait longer than needed). Waiting inside needs_you: rejected, validating is where a card that only waits belongs.

## Consequences

A card can sit in validating for a long time with a full disk; the note on the card and the urgent sweep make it visible and fix it. The estimate resets on restart (the 8 GB default applies again). If a gate really needs more than the estimate and the disk is just above it, ENOSPC can still happen, and then the card goes back to the queue instead of needs_you; it waits until the disk has room, so a permanently full disk keeps it waiting (the single orchestrator notice says so). Default off: enable per project once seen working.

## Measurement (2026-12-14, card #629)

`measure_gate_cost` (the function that feeds the estimate; run with the ignored test `measure_real_gate_cost`) on the worker targets of cards whose gates had really run on this machine, with the checkout's own `target/` absent (so unshared = plain size, a cold build): #630 8.8 GB, #629 7.6 GB, #628 5.8 GB, #633 3.9 GB, #635 2.6 GB, #619 0.5 GB (a young target). With a warm clone of the checkout's target (ADR 0072) the unshared part of a worker target was about 2.3 GB, which matches the incident: three gates took the disk from 7 GB to 0.1 GB, about 2.3 GB each.

- **8 GB default:** kept. It sits at the top of the cold range (5.8 to 8.8 GB for the full workspace gate) and it is only used until the first gate of a project is measured; the warm case then lowers it by itself (the estimate is the last measured gate, clamped 1 to 16 GB). Too high costs a wait, too low costs ENOSPC, and ENOSPC is now only a requeue.
- **2x rule:** kept. Under 2x the estimate (16 GB at the default, 4.6 GB at a warm 2.3 GB) two gates could not both fit if each grows to its estimate; at 2x or more they can. The measure reads the whole worker target at the end of the gate, so it also counts what the worker built before; the estimate therefore errs high, which is the safe side.
- **Limit of this evidence:** a handful of targets on one machine, measured after the fact, not a trace of free disk during one gate. If waits turn out too long in practice, lower `DEFAULT_GATE_BYTES`; the per-project measured value already does it for projects with a warm origin.
- **Moe's own project does not turn it on in this change:** a Moe binary built before this change rejects the unknown key (`deny_unknown_fields`) and falls back to the defaults for the whole `.moe/worktree.toml` (seen in moe.log on 2026-12-14), which would drop the project's own gates and setup script until the restart. Turn `gate_disk_queue = true` on in a follow-up commit once the running Moe is the one that knows the key (the orchestrator wants it: the disk reached 3.5 GB with 4 cards).
- **Orchestrator measurement, same night:** the cold integrate target of the Moe project grew from 0 to 9.8 GB over all phases, and card targets after complete gates sat between 4 and 9 GB. The orchestrator recorded the decision on the card: 8 GB and 2x stay.
