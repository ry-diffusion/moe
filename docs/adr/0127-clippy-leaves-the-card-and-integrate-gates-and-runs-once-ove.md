# Clippy leaves the card and integrate gates and runs once over develop before a push (amends ADR 0093, 0105)

Status: accepted
Date: 2026-12-22
Card: #972

## Context

2026-12-22, from the user: leave clippy to the end, fix everything at once, it is not a breaking matter. In the last 7 days about 13 Moe cards were sent back by the clippy step (11 at the card gate, 2 at integrate), nearly all for style: missing backticks in a doc comment, map().unwrap_or_default(), a redundant closure. Each return costs an agent turn and another round in the machine-wide queue, on a Mac that is already short of CPU.

## Decision

1. The clippy step leaves `gate_steps` and `integrate_gate_steps` in .moe/worktree.toml. Tests, wasm, linux, daemon and bins still block.
2. The orchestrator runs `cargo clippy --workspace --all-targets -- -D warnings` through run_task on develop before every push, and fixes what it finds in one commit. GitHub CI keeps the same check.
3. Workers do not run clippy while writing.
4. `scripts/gate-card.sh clippy` and the single-plan `gates` fallback stay as they are, so putting the step back is one line.

## Options considered

Keep clippy only in the integrate gate: it is skipped when the merged tree equals the one the card gate passed (ADR 0094), so some cards would never be linted, and a failure there undoes a merge over a style warning. Run `clippy --fix` in the gate: the gate would change the code it is testing. Turn the noisy lints off: possible later, but it is a separate choice about style.

## Consequences

Fewer returns and fewer queue rounds. Develop can hold clippy warnings between pushes, and the few lints that point to a real bug are found later than today. Whoever pushes runs clippy first; if it is forgotten, CI fails after the push.
