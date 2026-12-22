# Ready cards integrate as a batch with one gate, split in halves on failure (amends ADR 0051, 0119)

Status: accepted
Date: 2026-12-22
Card: #971

## Context

2026-12-22, from the user: several agents write in parallel, so verify their finished work together instead of card by card, as Rust's CI does. Today integrates are serial: each ready card is merged and gated alone (ADR 0051), and every landing moves the base, which makes the consequences reports of the other ready cards stale.

Measured on Moe's board over the last 7 days: of 103 Moe integrates, 57% started while another card was in validating or ready, 29% with two or more others. That is an upper bound for batching, because a card in validating may not be ready yet. Of the attempts whose outcome was logged, about 10% failed on gates in Moe (9 of 92) and about 5% in Velvet (3 of 64). Review takes about 3 minutes per card, so it is not what to batch.

What others do. Rust: PRs run a small subset (about 40 min); the full suite runs only in the merge queue, one auto build at a time, and main is fast-forwarded to the tested commit. Small safe PRs are grouped by hand into rollups, risky ones are marked iffy or never, and the culprit of a failed rollup is found by hand from the logs (forge.rust-lang.org/release/rollups.html, rustc-dev-guide tests/ci.html). Mergify: batches with automatic splitting; it says a batch pays off when most PRs pass. Agents: Cursor removed an integrator role because hundreds of workers behind one gate became the bottleneck (cursor.com/blog/self-driving-codebases); Anthropic's C compiler agents used CI and a fast 1% or 10% test sample (anthropic.com/engineering/building-c-compiler). A secondhand account says Steve Yegge used batches of ten with bisection, saw the queue pass 160 and stopped gating main, at about 175 commits a day (julien.danjou.info/blog/steve-yegge-deleted-the-wrong-thing).

## Decision

1. A project turns it on with `integrate_batch = N` in .moe/worktree.toml, read from the base checkout. Default 1 (today's behaviour), at most 5. Moe starts with 4.
2. Autopilot takes up to N cards that are ready now and could each integrate now. It never waits for more cards, so a lone card loses no time.
3. Urgent cards and cards that touch .moe/, .github/, .config/, scripts/, migrations/ or rust-toolchain integrate alone. The `integrate` tool still integrates only the card it names.
4. Each member keeps its own --no-ff merge of its assessed commit. A member that conflicts leaves the batch and integrates alone later.
5. One integrate gate runs on the merged result: the whole suite, unless every member is fast lane (ADR 0119); then the card plan runs with MOE_GATE_BASE set to the batch's base commit.
6. On success every member lands under the rules of today. On failure the whole batch is undone and split in two halves, which run one after the other. A card goes back to building only after failing alone, never because of its batch. A full disk does not split.
7. The pre-merge marker names the base and the members, so a restart never marks a card done, or leaves merges in place, without a confirmed gate.
8. Unchanged: the card gate, the reviewer, the consequences reports, the read-the-diff hold (ADR 0085), and bundles (ADR 0095).

## Options considered

Batch the review too: about 3 minutes per card, and in the last week 26% of reviews across projects sent the card back, so one bad card would hold the good ones. An agent that integrates batches: Cursor found that role a bottleneck, and merging and splitting need no model. Wait a few minutes to fill a batch (Mergify's batch_max_wait_time): adds delay to every lone card; revisit if batches stay small. Drop the gate before develop and fix it afterwards: it loses which card broke it, and Moe's rate is far below the one that forced that. Test halves in parallel: one Mac, already short of CPU and memory. Mergify's split, which stacks parts and deduces the last culprit without testing it: fewer runs, but a card would be blamed without failing alone. Bundles only (ADR 0095): they join cards before writing, not work that is already finished.

## Consequences

Up to N cards land for one gate, and the reports of the members are not made stale by each other. Estimated gain is 10 to 25% of card time in Moe and about 10% in Velvet; not measured, to be compared after a week. A failed batch costs extra gate runs: if each card fails 10% of the time independently, a batch of 4 fails about 34% of the time, and if the splits cost more than they save, N goes down. Develop holds unconfirmed merges during the gate, as today, but for several cards at once. The fix for the larger cost, workers running whole-crate tests while writing, is separate: it is a rule for workers, not part of this decision.
