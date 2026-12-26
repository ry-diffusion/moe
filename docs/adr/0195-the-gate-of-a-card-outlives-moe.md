# 0195. The gate of a card outlives Moe

Status: accepted (2026-12-26). Card MOE-1314. Changes 0088, where a gate never outlives the Moe that started it.

## Context

A gate was a child of Moe with its output on a pipe. At each start Moe killed the gates left behind and ran them again from zero, about fifteen minutes each, and after two restarts the card went to `needs_you` with nothing wrong in its code.

## Decision

- The shell of a card gate runs in a session of its own and writes its output and exit code to files. A record in Moe's data folder says the commit, the epoch of the card, the plan and the process.
- At the start Moe follows the gate, or reads its result, when commit, epoch and plan are the card's. Anything else is stopped and a new one starts. Following is not a try of the card.
- It is counted in the gate and heavy slots without waiting for one. On another machine its own process keeps the lock of its slot while Moe is closed.
- Integrate gates do not change: they die with Moe and the merge is undone at the start.

It is not a run of `run_task`: the runner takes its own queues and has no time limit, and a gate already has both from Moe. It reuses how the runner is detached.

## What this costs

With Moe closed nobody applies the time limit of the gate, and a gate on this computer does not hold its heavy slot, so for a while more may run than the limit says.
