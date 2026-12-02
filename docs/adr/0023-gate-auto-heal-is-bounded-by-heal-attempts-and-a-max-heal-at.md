# Gate auto-heal is bounded by heal_attempts and a max_heal_attempts limit read from the project root

Status: accepted
Date: 2026-12-02
Card: #102

## Context

ADR 0006 gives Moe the rails (gates, reviewer, lanes) but does not say what happens when gates fail repeatedly. Unbounded retries burn tokens; no retry makes every failure a human chore. The worker can edit files in its own worktree, including .moe/worktree.toml.

## Decision

When a card's gates fail, Moe sends the card back to building for an automatic heal round, counting rounds in the cards.heal_attempts column (reset when gates pass). The limit is the max_heal_attempts key of .moe/worktree.toml (default 3, clamped 0..=10), read from the project root, never from the card's worktree. At the limit, or when the token budget is spent, the card goes to needs_you with the gate failure excerpt.

## Options considered

Read the limit from the worktree: rejected, the worker could raise its own limit. Hard-coded limit: rejected, projects differ. Always escalate: rejected, most failures are fixable by the worker.

## Consequences

Changes to the limit take effect only once committed on the project's checkout. The counter is persisted, so it survives restarts. Extends ADR 0006.
