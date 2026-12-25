# An integrate tests its merge on a detached HEAD, and the base branch moves only when the gate passes (amends ADR 0041, 0126)

Status: accepted
Date: 2026-12-25
Card: MOE-1180

## Context

An integrate merged the card into the base branch, ran the gate for minutes and undid the merge if it failed. Meanwhile the branch named a commit nobody had confirmed. On 2026-12-24 a spawn moved a branch without commits to such a commit, and a worker ran `git merge develop` by itself; the gate failed, the merge was undone, and both branches kept the code of a card that never landed.

## Decision

1. The integrate, of one card or of a batch, detaches HEAD in the project checkout at the base it assessed, merges and runs the gate there. The base branch, whatever its name, stays at the last confirmed commit, so everyone who reads it by name is right without a change: worktrees, the move of a branch without commits, briefs, the reviewer, reports, and a worker's own git merge.
2. When the gate passes (or is skipped by ADR 0094, 0106 or 0155) the branch moves to the tested merge with a compare-and-swap on that base, and HEAD goes back on it. If the branch moved meanwhile, nothing is overwritten: the merge is undone and the cards are assessed again.
3. The checkout goes back to its branch at every end: passed, failed, a gate that died, a restart. The exception is a checkout someone else changed (a commit on the detached HEAD, another branch): Moe leaves it as it is and says how to go back.
4. A restart uses the marker already in the card's log. If the base branch already has the merge, its gate had passed: it stays, and a person moves the card.
5. Whoever asks which branch is checked out while Moe holds it hears the base branch (hold::checked_out), so an ADR asked during the gate still waits for the end instead of being refused. Moe never commits an ADR on a detached HEAD, and release.sh refuses to.

## Options considered

A second ref (refs/moe/develop-confirmed) for Moe's readers: a worker's own `git merge develop` would still get the unconfirmed merge, every reader would have to change, and the ref could go stale. A git hook that refuses that merge: one more thing to install in every project. A separate worktree for the integrate: the cleanest for whoever looks at the checkout, but its paths and build folder change for every project's gate.

## Consequences

During a gate, git status in the project checkout says HEAD is detached, and the Changes panel shows no branch. A commit made there in that time is in no branch until someone puts it in one; before, it went into the base branch with the merge. A gate command that needs the name of the current branch does not find one. `git merge --into-name` needs git 2.35. Readers of the checkout's files, not of the branch, still see the merge under test: the list of ADRs, and an Autopilot rebuild if an integrate starts during it, as before.
