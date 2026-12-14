# Only the orchestrator creates cards

Status: accepted
Date: 2026-11-29

Amended by [ADR 0083](0083-bots-moe-fujoshi-or-a-custom-bot-answer-inside-any-conversat.md) (bots ask the orchestrator; no bot creates a card).

## Context

Letting the user type cards straight onto the board bypassed triage and the orchestrator's knowledge of the project.

## Decision

The user talks to the orchestrator in its chat; the orchestrator decides which cards exist (board_add). The board only shows the work.

## Consequences

One place where requests enter; the orchestrator can merge, split or answer a request without a card.
