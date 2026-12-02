# Scope agent callbacks to the connection that produced them

Status: accepted
Date: 2026-12-02
Card: #165

## Context

ADR 0017 preserves the Moe session ID during engine or account changes. An ACP callback can arrive after its originating connection was retired. The Claude-to-Codex log for card #165 shows the old connection exiting while Codex opens successfully.

## Decision

Give each live connection attempt an in-memory generation. Only callbacks from the current generation can update the session. Invalidate the outgoing generation before an engine or profile handoff. Use the same guard for connection results, updates and prompt completion.

## Options considered

Filtering only exit errors would still allow a stale prompt result, permission, replay sequence or connection completion to change the new session. Changing the Moe session ID would break the stable card/session identity.

## Consequences

The stable session key, transcript, queued user messages and wire protocol are preserved. A current connection still reports actual failures. Generation is local to the app process and requires no persisted data.
