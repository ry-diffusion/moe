# Committed .moe/memory.md is injected into chat, orchestrator and worker prompts at AGENTS.md trust level

Status: accepted
Date: 2026-12-02
Card: #102

## Context

Agents forget project rules between sessions. AGENTS.md covers hand-written guidance but there was no cheap way to record a rule in the moment. The file is committed, so anyone who can commit to the project can already change AGENTS.md.

## Decision

The project's .moe/memory.md (rules added with /remember or by hand) is injected into the first message of a chat session (also after a fork or migration preamble), the orchestrator prompt and the worker prompt. It is capped in size and treated like AGENTS.md: instructions committed by the project, trusted as project guidance, not as user input from outside the repo.

## Options considered

Keep rules only in the agent's own memory: rejected, not shared across agents and engines. Inject only into chat: rejected, workers and the orchestrator need the same rules. Treat memory as untrusted data: rejected, a committed file has the same provenance as AGENTS.md.

## Consequences

A malicious committed memory.md can steer agents exactly as a malicious AGENTS.md can; review it like code. /remember is handled by Moe itself and never reaches the agent, even while a turn runs. Prompts grow by the capped memory size.
