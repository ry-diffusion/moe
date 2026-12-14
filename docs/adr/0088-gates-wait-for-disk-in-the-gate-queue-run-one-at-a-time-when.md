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
