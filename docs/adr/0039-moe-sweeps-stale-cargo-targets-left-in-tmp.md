# Moe sweeps stale Cargo targets left in the temp dir; agents build inside their worktree

Status: accepted
Date: 2026-12-05
Card: #238

Supersedes the scope of item 2 of [ADR 0036](0036-worker-disk-rule-no-debuginfo-clean-the-target-and-free-space-before-work.md) ("only `target/` inside Moe's worktrees root is removed") for one more case: ad-hoc builds outside the worktree. The rest of ADR 0036 stands.

## Context

ADR 0036 cleans `target/` only inside worker worktrees. Workers and reviewers also made checkouts and targets in /tmp (`/tmp/moe-pr-1-review/target` 29 GB, `/tmp/moe-163/target` 2 GB, `/tmp/moe-card162-build-target` 0.8 GB), left them after the card was done, and filled the disk to 99% during a review.

## Decision

1. **Prompts.** The worker and reviewer prompts tell the agent to build inside its worktree (or a directory under it), never in /tmp, and to delete any temporary copy with its `target/` before finishing.
2. **Sweep.** Moe's autopilot tick starts, at most once an hour, a background sweep of the temp roots (`/tmp` and the platform temp dir). A candidate is a directory directly under a root whose name starts with `moe-` and that holds a Cargo target (`target/` with `debug` or `release`, or a `CACHEDIR.TAG` from cargo, when the directory itself is the target dir). Only that target is deleted, never the checkout around it. Anything else is refused.
3. **Selection** is the pure function `should_sweep(path, mtime, now, in_use)`: `moe-` name, not in use, and strictly older than 24 h (exactly 24 h is kept; a future mtime counts as fresh). The mtime is the newest in the top three levels of the target.
4. **In use.** `lsof` lists every process's cwd and open files; a target whose `moe-*` directory contains any is kept. If `lsof` fails, nothing is deleted.
5. **Visibility.** One log line per candidate with path, size, mtime and age. The first sweep on a machine is a dry run (a marker file in Moe's data dir records it); `MOE_TMP_SWEEP=dry` keeps it a dry run, `MOE_TMP_SWEEP=off` disables the sweep.

## Options considered

Deleting the whole `moe-*` directory: rejected, it may hold a checkout with unpushed work; the GBs are in the target. Sweeping any `*/target` in /tmp: rejected, not attributable to Moe. A time check alone, without `lsof`: rejected, a long build may touch no top-level file for a while.

## Consequences

A build that sat untouched for more than 24 h in a `moe-*` temp dir loses its target and rebuilds cold. A process that does not hold the directory open but still needs it (it reopens it later) can lose it; the 24 h margin is the guard.
