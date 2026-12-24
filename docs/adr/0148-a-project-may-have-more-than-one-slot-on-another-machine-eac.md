# A project may have more than one slot on another machine, each with its own folder and build-dir (amends ADR 0124 and 0134)

Status: accepted
Date: 2026-12-24
Card: MOE-1167

## Context

ADR 0124 runs one task per project at a time on a host, because its runs share one folder there; the gates of ADR 0134 wait in the same queue. A host with cores to spare still runs one gate or test of a project at a time, and every card waits for it. A second folder alone is not enough: when the host's cargo configuration names one build-dir for everything, two cargo processes wait for its lock.

## Decision

1. Each pair of project and host has N slots, from 1 to 8, 1 by default. The user sets N in Settings → Machines, under the machine the project runs on. It is a private setting of Moe, never a file of the repository, and no agent tool writes it.
2. The queue of ADR 0124 gets N as its cap. Moe writes it in the queue's cap file, where runners (processes of their own) and gates read it.
3. Slot 1 is exactly what there was: the same folder and the host's own build-dir. Slot k from 2 on uses the folder with "-k" after its name and CARGO_BUILD_BUILD_DIR="$HOME/.cargo/shared-build-k".
4. run_task, card gates, integrates and batches take these slots. The slot is the index of the lock they hold.
5. One task per card at a time stays. The runner already waits for the card's turn outside the line (card #837); with more than one slot a gate or an integrate does the same. With one slot a gate does not, so it still goes before the card's own waiting run.
6. status.txt and the tasks list show running/slots for the machine, and the slot of each run when there is more than one.

## Options considered

One folder with several target directories: the checkout itself is shared, and each run replaces the files under the other. One build-dir for all slots: cargo's lock makes them wait. A number in task-hosts.toml: it is per machine, and the folders and queues are per project. A folder per card: a cold build of many GB for each.

## Consequences

Two cards of a project can be tested at once. The first build of a new slot is cold, and each slot takes its own disk on the host. Slot k of different projects share shared-build-k, so they can still wait for each other's lock, as slot 1 does. The host's cores and memory are not checked: N is the user's judgement. With more than one slot a gate waits for its card's own run even when that run is still queued. Moe deletes nothing on the host: whatever prunes the host's build-dir must be told about shared-build-k. Lowering N stops nothing that runs and leaves the extra folders there, which can be deleted by hand.
