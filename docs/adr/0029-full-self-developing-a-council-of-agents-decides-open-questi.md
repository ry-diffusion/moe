# Full Self Developing: a council of agents decides open questions so the board keeps moving

Status: accepted
Date: 2026-12-02

## Context

The orchestra stops whenever a question needs the user: a card in needs_you, an agent's question or a permission prompt, or a decision a worker escalates to the orchestrator. The user wants Moe to keep working 24/7 and only see the outcome. One agent deciding alone is fast but brittle on contested questions, where Moe has several agents (Claude, Codex, others) and models available.

## Decision

Add a per-project "Full Self Developing" (FSD) mode, off by default and built on Autopilot. With FSD on, each open question goes to a council instead of waiting:
- The council is 3 members of different agents/models when available, each with a role: product, engineering, risk.
- Each member answers independently (choice, rationale, confidence), then sees the others' answers for one rebuttal round, then votes.
- The majority wins. On a tie or low confidence, the conservative option wins: reversible, smaller, closest to the existing ADRs.
- The decision is recorded as an ADR (or a card note for small ones) marked "decided by council", with the dissent, and the work continues.
- Some questions are never decided by the council and stay in needs_you: irreversible or outward-facing actions (pushing to main or publishing, deleting user data or worktrees with changes, spending money, contacting people, secrets and credentials, anything touching a real user document).
- A daily token budget per project caps council use. The user sees a "Council decisions" list with Overturn, which reopens the question and sends the card back.

## Options considered

A single agent decides: cheap, but no check on a bad call. Always wait for the user: safe, but the board stalls for hours. Decide by default option or first choice: silent and arbitrary. Unbounded debate rounds: slow and expensive with little gain after one rebuttal.

## Consequences

Work continues overnight. Decisions are auditable and reversible through ADRs and Overturn. Councils cost tokens (budgeted) and depend on several agents being available; with only one agent, it runs as one agent playing the three roles. Guardrail lists must be maintained. Combined with session sleeping (#151), quota limits pause rather than stop the work.
