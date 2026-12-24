# A card gate on another machine gets the merge-base's tree as its parent commit and tests only what the card changed (amends ADR 0134)

Status: accepted
Date: 2026-12-24
Card: #1129

## Context

ADR 0134 runs a project's gates on the machine the user chose. That machine got one commit without history, so scripts/affected.py found no base there and every card gate ran the whole suite, even for a documentation-only card. The machine runs one thing at a time per project, so each such gate delays all the other cards.

## Decision

1. For a card gate, the sending script on this computer finds the merge-base of HEAD and the project's base branch, makes a commit with that tree and no parent, and gives it as the parent of the commit it already pushes. The history itself is not sent. Moe exports MOE_GATE_BASE=HEAD^1 there, which scripts/gate-card.sh already passes to affected.py, so the selection rules of ADR 0105 apply unchanged.
2. Any doubt runs the whole suite: no base branch set, a base that does not exist or shares no history (then there is no parent and HEAD^1 does not resolve), an empty diff.
3. An integrate on another machine gets no base and runs the whole suite. The fast lane's reduced integrate (ADR 0119) stays only on this computer.
4. The made-up commits are in no ref of the user's repository. On the machine only refs/moe/run points at the pushed one, as before, the next run replaces it, and nothing is pushed back from there.
5. affected.py counts a moved file at both paths (git diff --no-renames), on every machine. Before, only the new path counted, so a file moved from a crate to docs/ looked like documentation and its crate was not tested.

## Options considered

Send the real base commit with its history: a much larger first push, and the machine would hold the repository's history for no use. Compute the affected list here and send it: needs cargo metadata on this computer and a second way to feed gate-card.sh. Support the fast lane's integrate there too: it needs the merge's first parent as the base, a second case, and the whole suite is always right.

## Consequences

A documentation-only card runs nothing on the machine, and a one-crate card runs that crate and its reverse dependencies. A breakage outside the reverse dependencies shows only at the integrate, as ADR 0105 accepts for this computer. Tasks of run_task are sent as before, without a base. Replaced commits stay in the machine's copy until git collects them. Takes effect only after the app is rebuilt and restarted.
