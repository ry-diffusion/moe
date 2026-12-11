# Stale build targets are swept by age, and never while a build is alive (amends ADR 0041 item 2 and ADR 0036 item 2)

Status: accepted
Date: 2026-12-11
Card: #495

Amends only the sentence of [ADR 0041](0041-integrate-gates-build-in-a-moe-private-cargo-target.md) item 2 that says the sweep does not cover the integrate target, and the lane list of [ADR 0036](0036-worker-disk-rule-no-debuginfo-clean-the-target-and-free-space-before-work.md) item 2. The private integrate target, the floor and the rest of both stay. Extends the sweep of [ADR 0039](0039-moe-sweeps-stale-cargo-targets-left-in-tmp.md).

## Context

On 2026-12-11 the disk fell to 217 MB free: 47 GB in the `target/` of a done card's worktree (figcraft #475) and 5.4 GB in an idle integrate target. ADR 0036 already says the target goes when a card leaves building, but the rule listed only building/validating to ready/done/inbox, so a card that reached done from another lane (needs_you, or ready after a rebuild) kept it.

## Decision

1. **Exit paths.** A card that lands in ready, done, inbox or wontdo, from any lane, has its worktree `target/` deleted (`frees_target`; manual board_move, integrate and lease expiry all go through it). The worktree stays (an open PR keeps its checkout), without the target. Validating keeps its target: the gates and the reviewer build there.
2. **Sweep by age** (the hourly sweep of ADR 0039, plus the low-disk path below). The target of every worktree, in any project, whose card has been in done/wontdo for more than X = 6 h; and every integrate target idle for more than N = 7 days (newest mtime in its top levels). X is a safety net for missed exits, so it is short. N is long: a week-old target is barely warm, and it is 5 to 6 GB per project that ever integrated.
3. **Never under a live build.** Before any delete (exit paths and sweep alike): a held cargo lock (`flock` on `.cargo-lock`), any process with its cwd or an open file inside (`lsof`), or an unreadable `lsof`, keeps the target. While an integrate runs, no integrate target is touched. A skipped exit-path clean is picked up by the sweep.
4. **Low disk.** When autopilot finds low disk it first runs the sweep with the urgent policy (done/wontdo at once, integrate targets idle for 1 day, same live-build rules), then notifies, saying how much was freed.
5. **Visibility.** Every deletion logs its path and bytes; each sweep logs its total, the paths kept because of a live build and the X and N used.

## Options considered

Cleaning on every lane change, validating included: rejected, the gates need the target (ADR 0036). Deleting by mtime only, without `lsof` and the lock: rejected, a long link step may touch nothing for minutes. A recency guard on fresh writes: rejected, it would skip the exit clean right after the gates finish, which is when it matters.

## Consequences

A done card, or a project idle for a week, rebuilds cold if touched again; `setup` re-warms a worktree whose target was cleaned. If X and N prove wrong, the per-path logs show what each freed.
