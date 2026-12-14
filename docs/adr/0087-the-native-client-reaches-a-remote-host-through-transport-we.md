# The native client reaches a remote host through Transport::WebSocket, never replays a command, and keeps the token in memory only (amends ADR 0049 section 9 phase D)

Status: accepted
Date: 2026-12-14
Card: #604

## Context

Card #604 (cut 1 of #547) puts the native client on the daemon's /v1 (ADR 0063, 0064, 0078). The in-process Transport (card #345) was the only one; screens read mirrors through the Client trait. The daemon serves only Send from the Host today (hub_serve.rs headless_command): Steer into a running turn and every board write answer typed not_available (a daemon-side card follows). Writing the test found that the daemon's pump nested block_on in its agent-event listener, so every agent event of a daemon session panicked the listener and the session ended with "agent exited".

## Decision

1. Transport gets a WebSocket variant (moe_host::ws_client::WsClient): one background thread owns the socket, sends the token only in the upgrade Authorization header (sensitive), says hello with protocol 1 frozen and resume_from = last seq seen, and reconnects with a growing pause, resuming (the daemon replays or sends Resync and the mirrors refetch). 2. A command is never replayed: what was in flight when the link broke, and what is sent while it is down, gets an Error envelope (not_available, seq 0) at once. 3. A refused token (401/403, or a close with reason revoked) ends the connection for good (Link::Refused); nothing retries. 4. The token is a Secret (Debug prints <redacted>, no Display), typed into a masked field, emptied when Connect is pressed, and neither saved nor logged; the address is not saved either. 5. A client that joins a running host is told only what changes after it joined, so SessionMirror asks ListSessions once (needs_list/list_sent) and again after a Resync. 6. The connection screen (Settings, "Connect to another Moe") exists in debug builds only (cfg(debug_assertions)); remote.enabled stays false by default and no setting or environment variable turns the client on. A typed not_available is shown as plain words ("not possible remotely yet"), never the host's text. 7. Fix: the daemon's agent-event listener awaits call_async instead of nesting block_on.

## Options considered

Replay unanswered commands after a reconnect: rejected, a Send delivered twice is worse than one that failed. Keep the token in the Keychain now: left to the install cards (ADR 0064 item 10); typing it each time is the safe default for a debug-only screen. Retry forever on a refused token: rejected, it cannot succeed and would hammer the auth rate limit.

## Consequences

Easier: any screen reading a RemoteView/mirrors works the same local or remote; the e2e test (crates/moe-daemon/tests/ws_client_604.rs) drives a headless daemon with a temporary store and HOME. Harder: Steer into a running turn and board writes from a remote client need the daemon-side card; the app's own board/session views are not yet switchable to a remote host (only the Settings screen reads it). Rollback: remove the Transport variant and the debug-only screen; the pump fix stays.
