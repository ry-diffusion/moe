# Use Codex account quota events and resume after the reset

Status: accepted
Date: 2026-12-02
Card: #171

## Context

Codex emits usageLimitExceeded both as an error notification and on the failed turn. Rendering both as assistant text makes the turn look successful to Moe's existing per-profile sleep flow. Codex account snapshots provide absolute reset epochs, while older or sparse reports can give only a local clock in the error.

## Decision

Carry confirmed Codex plan exhaustion once on the terminal ACP turn result. Use an exhausted account window's absolute reset when available, then parse the provider's local-time hint, then reuse the existing bounded fallback. Use the existing persisted per-profile wait and check each current deadline before resuming.

## Options considered

Inferring quota only from assistant text duplicates errors and misses restart replay. Treating bare rate-limit failures as plan exhaustion would pause unrelated sessions. Starting another account automatically changes the user's selected behavior.

## Consequences

Moe honours the configured sleep or migrate behavior. Workers retain their leases while asleep, queued prompts stay in order, and a stale wake probe cannot clear a newer sleep. Other providers and non-quota Codex errors retain their normal handling.
