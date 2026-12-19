# An integrate whose merge only changes documentation skips its gate, and a "stuck slot" notice for a wait on disk says so (amends ADR 0105)

Status: accepted
Date: 2026-12-18
Card: #751

## Context

ADR 0105 says the integrate gate always runs everything. On 2026-12-19 card #742 changed only `design/moe.figcraft` and still waited for a cold full-suite build. A docs-only diff cannot change a build or a test, and the card gate already knows that (`scripts/affected.py`, `mode=none`). Second, with the disk under the minimum every gate waited (running=0 waiting=6) for 60 min and the URGENT notice said "slot may be held by a process that never ended", which was false: the cause was the disk (ADR 0088).

## Decision

1. After the merge, the integrate asks `scripts/affected.py --base <head before the merge>` (the same criterion as the card gate). Exactly `mode=none` skips the gate: the merge stays, the result says "gate do integrate pulada: o merge só muda documentação", and the job logs it on the card (like ADR 0094's skip).
2. **Any doubt runs the whole integrate gate, as before:** no `scripts/affected.py`, a diff that touches `scripts/` (the script itself may have changed), a failed run, an empty diff, `mode=subset`, `mode=full`, anything else. A diff mixing `docs/` with `crates/` is `subset` or `full`, so it runs the gate. ADR 0105 item 4 changes only for `mode=none`.
3. The stuck-slot notice reads the live wait: while a gate waits for disk (`gate_disk::disk_wait_now`) it says "esperando disco: X GiB livres, precisa de Y GiB" and does not blame a leaked slot. Without a disk wait it keeps the old text.

## Consequences

A docs-only integrate no longer builds. Risk: a file `affected.py` counts as documentation that a build reads; the list is the card gate's, so the card gate shares that risk. Cards that touch gate_disk.rs or the integrate (e.g. #731) must rebase onto this change.
