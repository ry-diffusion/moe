# Serialize holder ownership changes per session

Status: accepted
Date: 2026-12-02
Card: #165

## Context

During engine or account migration, a previous connection may be starting or attaching while the next one takes the same session socket. ADR 0031 filters their callbacks, but background startup or stop by socket key can still act on the replacement process.

## Decision

Serialize holder startup, reattach and disconnected stop per session on a background lock. Check the originating connection generation after taking that lock so delayed work from a retired generation cannot act on the replacement socket.

## Options considered

Reject migration while connecting would leave recovery unavailable exactly when the outgoing engine is stalled. Changing the stable session key would require migrating holder discovery and persisted session references.

## Consequences

The app thread can retire a connection immediately. If an older blocking startup already owns the lock, the replacement waits for it, then the holder's existing cleanup replaces the outgoing process. The socket key and persisted state stay stable.

## Notes: adapter lock order (card #251)

In `moe-adapters/src/claude.rs` the order is `order` → `turn`, with `stdin` a leaf. `steer`, `change_steer` and `cancel` take `order` so their pipe writes keep their call order. `turn` is held only for bookkeeping, never across a write to the child's stdin, and no reply or `done` callback runs while `turn` or `order` is held (the reader thread's `result`, change-steer response and exit paths included), so a reply may re-enter `cancel`. Steers and changes are registered before the write and undone if it fails. `codex.rs` was audited: `stdin` is only held for the write itself and `waiting` is released before a reply runs, so it needed no change. In `moe-plugins`, `Shared` is locked with `PoisonError::into_inner`, and `ui()` runs plugin closures under `catch_unwind` and logs a panic.
