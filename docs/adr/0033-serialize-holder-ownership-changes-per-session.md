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
