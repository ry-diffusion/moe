# Fast lane: a small, low-risk diff skips the reviewer and its integrate gate runs only what the diff can break (amends ADR 0105, 0052)

Status: accepted
Date: 2026-12-20
Card: #839

## Context

2026-12-20, from the user: a big task moves well through the board, but a small tweak (a few lines in another project) takes forever. After its card gate passes, every card waits for a clean-context reviewer (a full agent session reading the diff), then its integrate gate runs the whole suite (ADR 0105), behind any other integrate in the machine-wide queue (ADR 0114). For a few lines that cannot touch the build, those two steps cost far more than the change. ADR 0105 already limits the card gate to the reverse deps of what the diff touches.

## Decision

1. A project turns the fast lane on with `fast_lane = true` in `.moe/worktree.toml` (read from the base checkout, so a branch cannot turn it on for itself). Default off.
2. A diff is small when `git diff --numstat base...tip` has at most 80 changed lines in at most 5 files, no binary file, and no path that changes the build or records a decision: Cargo.toml, Cargo.lock, build.rs, package and lock files of npm/pnpm/yarn/bun/mix/go, rust-toolchain, *.wit, *.proto, and anything under .github/, .moe/, .config/, scripts/, migrations/ or docs/adr/. Renames are judged on both sides. An empty diff is not small.
3. When the card gate passes and the card is not a bundle, has no design frames and its diff is small, Moe moves it to ready without the clean-context reviewer, with the note "trilha rápida" and the size. Otherwise the reviewer starts as before.
4. At integrate, before the merge, Moe judges the card tip against the base the same way. When small, the integrate gate runs the card plan (`gate_steps`, or `gates`) with MOE_GATE_PHASE=card and MOE_GATE_BASE=HEAD^1, the merge's first parent; scripts/gate-card.sh passes it to affected.py as `--base`, so only the reverse deps of what the card changed run, on the merged tree. The card log says so. Otherwise the whole suite runs, as in ADR 0105.
5. Unchanged: the consequences reports, the read-the-diff decision for sensitive cards (ADR 0085), the identical-tree skip (ADR 0094), the docs-only skip (ADR 0106), the test cache (ADR 0117), and anything uncertain in affected.py still means the whole suite.

## Options considered

Skip the integrate gate entirely for small diffs: the base may have moved, so the merged tree was never tested. Skip the consequences reports too: they guard data and coordination, not size, and they run while the gates run. A per-card flag set by the orchestrator: more judgement calls, and the size rule is cheap and checkable. Turn it on for every project: it changes the review guarantee, so each project opts in.

## Consequences

A small change reaches done after its card gate and a subset integrate, without the reviewer's turn and the full suite. What is lost: a second reader for small diffs, and the full-suite run on the merged tree. Tests outside the reverse deps of the touched crates are not rerun, which is the same argument ADR 0105 makes for the card gate: they did not change since the base passed. A project whose gate does not read MOE_GATE_PHASE/MOE_GATE_BASE runs its usual gate at integrate, so the fast lane there only skips the reviewer. Other projects turn it on in their own .moe/worktree.toml.
