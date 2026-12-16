# A gate result is tied to the tested tree, and an integrate whose merge has that tree skips its gate (amends ADR 0043)

Status: accepted
Date: 2026-12-15
Card: #716

## Context

ADR 0043 ties a card's gate result to the HEAD it tested. Every card then runs the full gate twice: in validating on its branch, and again in the integrate after the merge into develop. When the card branch already contains develop's HEAD, the merge commit has exactly the tree that passed, so the second run (10 to 30 min) tests nothing new.

## Decision

- The line Moe logs when the gate passes becomes `gates passed at <sha> tree <tree>`: the tree hash sits beside the HEAD check, in the same place. Older lines without a tree still parse and never skip.
- The integrate skips its gate only if the merge commit's tree hash equals the logged tree exactly, and the card branch already contained the base HEAD it merged into (develop did not move since). Anything else runs the full gate as before.
- A skip is logged on the card: `gate do integrate pulada: árvore idêntica a <hash> que passou <quando>`.

## Consequences

A merge that changes the tree in any way (develop moved, a union-merged file) still gets its gate. Code: `orchestra/integrate.rs` (`integrate_with_gated`), `orchestra/resume.rs` (`parse_gates_passed`).
