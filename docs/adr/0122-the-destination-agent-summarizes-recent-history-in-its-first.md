# The destination agent summarizes recent history in its first migration turn (amends ADR 0017 §2)

Status: accepted
Date: 2026-12-21
Card: #893

## Context

Eight 700-character excerpts lose decisions and the source may already be out of quota.

## Decision

For an engine swap, send up to 32 recent dialogue entries within 32,000 Unicode characters of text, prioritizing the latest request and the previous migration summary in the active window. Ask the destination to open its ordinary reply with a short factual summary in the user's language, then continue active work in that turn or wait when idle. Treat excerpts as historical data. Keep completed compaction and migration boundaries, queued prompt ordering, same-engine live switches and existing transcript types.

## Options considered

A source-side summary depends on quota. A separate target call adds latency and a failure path. Unbounded replay can exhaust the target context.

## Consequences

The user can inspect the summary. It costs more input tokens and depends on model compliance. A missing summary never blocks work. This does not shrink the provider context window or delete messages.
