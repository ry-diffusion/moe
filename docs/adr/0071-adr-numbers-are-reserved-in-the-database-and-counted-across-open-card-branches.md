# ADR numbers are reserved in the database and counted across open card branches

Status: accepted
Date: 2026-12-13
Card: #572

## Context

The `adr` tool numbered from the files in the base checkout only and wrote them there, uncommitted, whoever called it. On 2026-12-13 a worker's call picked 0069, which card #569 already held on a branch not yet integrated, and left a loose file in the base checkout. A loose file with the same path as one that arrives in a merge makes `integrate` fail, and two ADRs with one number confuse every reference.

## Decision

1. The next number is above the highest of: `docs/adr` on the base branch, `docs/adr` on every `moe/card-*` branch not merged into it (read with `git ls-tree`, no checkout), the working folders involved, and the numbers reserved in the database.
2. The number is reserved at once in `adr_reservations` (additive moe-db migration 7 → 8), in one immediate transaction, so concurrent calls get different numbers.
3. A worker's ADR is written in its own worktree and travels with the card's branch; Moe does not commit it.
4. The orchestrator's ADR is written in the base checkout and committed by Moe as `docs(adr): NNNN title`. It is refused, before a number is spent, when the checkout has uncommitted changes to tracked files or is not on the base branch.
5. A reservation is kept for an abandoned card. The orchestrator frees it explicitly with `adr` `release: N`. Moe has no `wontdo` lane, so that call is the explicit release. Old ADRs are never renumbered or rewritten: a numbering mistake is fixed by a new ADR that supersedes.

## Options considered

- Number from git alone: two calls in the same minute, before either branch commits, still collide. Rejected.
- Keep writing in the base and ask workers to move the file: the loose file is the bug. Rejected.
- Release the reservation automatically when the card is dropped: Moe has no drop event, and a number reused while a branch with that file still exists brings the collision back. Rejected.

## Consequences

Numbers can have gaps (a reservation whose file was never written). The tool reply lists the reserved numbers. A card branch that already holds a duplicate number (#569's 0069) is not fixed by this: it must be renumbered by its own card before it integrates.
