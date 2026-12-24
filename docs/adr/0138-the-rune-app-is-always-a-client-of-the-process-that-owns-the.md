# The Rune app is always a client of the process that owns the store, also on the same Mac

Status: accepted
Date: 2026-12-24
Card: #1121

## Context

ADR 0135 lets moe-rune reach the Host only by moe-proto messages and leaves open how the binary gets to the Host of the same Mac. ADR 0062 allows one owner of the store. Its lock does not stop a second desktop: the desktop refuses to start only when a daemon holds moe.owner. So a new app that opened the store "as a desktop" beside the current one would be a second owner: two processes reattaching the same holders and ticking Autopilot, two workers for one card. The two apps live side by side from stage 1 to stage 8. What exists today: the owner (the current app, or moe-daemon) serves /v1 on loopback to paired devices; in the app a person turns it on behind the macOS prompt and it is off at every start (ADR 0077). WsClient speaks it, never replays a command and stops for good on a refused token (ADR 0087).

## Decision

1. While the two apps coexist, the moe-rune binary is only ever a client. It never opens moe.db, never takes moe.owner, never starts a Host or a daemon. When no owner is running it says it has no connection and keeps trying.
2. This Mac is reached like any other machine: the owner's loopback /v1 listener and WsClient, with a paired device. ADR 0077 is unchanged: the person turns the listener on, and nothing in the new app can turn it on or go around the prompt.
3. In stage 1 the interface has nothing to write, so the binary accepts only a device with the read scope. The token stays in the process's memory; it is not saved, logged or shown. Keeping it in the Keychain (ADR 0091) comes with the card that brings writing.
4. The interface library gets named connections, each a function that makes a moe_proto Client, and switches between them. It does not know what an address, a token or a socket is. The state of the link (Link, Refusal) moves from moe-host to moe-proto as plain data, re-exported from its old place, and Client gains link() with a default of None. The wire does not change.
5. Changing connection drops everything read from the old one, and the old client is closed off the interface's thread, because closing one waits for its thread, up to 10 s during a connect.
6. A request that failed only because the link was down is asked again when the link is up. All requests of this interface are reads; a write must never be repeated this way (ADR 0087 item 2).
7. In stage 8, when the current app stops being the owner, the new binary may become it through the same Client trait (Hub::connect, in process, nothing serialized). It must then refuse to start as owner when anyone at all holds moe.owner, not only a daemon. That step gets its own ADR.
8. **Amendment on acceptance (orchestrator, 2026-12-24).** Items 2 and 3 are how stage 1 connects, not how the app will. From stage 2 the new app has to write (rename, delete, open a project) and has to open with no pairing and no listener to turn on. A card of its own, before the sidebar of stage 2, builds a local channel to the store's owner, for the same user on the same computer; it replaces the paired read-only device on this Mac and gets its own ADR. That is why the connector stays behind the Client trait (item 4): the swap must not touch moe-rune, which knows nothing of pairing, tokens or addresses. Items 1, 4, 5, 6 and 7 stay.

## Options considered

Run a Host inside the new app now: a second owner beside the current app, which the lock does not refuse; rejected. Open the database read-only: still a second reader of a schema the owner migrates, no live events, and against ADR 0135; rejected. Start moe-daemon for the new app: it refuses to start while the current app holds the store, and would shut the current app out otherwise; rejected while both exist. Serve /v1 on a 0600 Unix socket in the data directory, with no pairing: the nicest for daily use, but it changes the current app and gives any process of the same user a way in without the prompt of ADR 0077; not in this card; it is the direction of item 8, and its own ADR must settle how it stands beside the prompt of ADR 0077.

## Consequences

Easier: one path for this Mac, another machine and later the browser, so one set of tests covers them; no way to damage the store from the new app. Harder: until stage 8 the new app needs the current app or a daemon running, and until the local channel exists (item 8) the person has to turn the listener on after each restart of the current app and pair again on each start of the new one. Every message is serialized over loopback until then; the cost on a Mac is measured with the other Mac checks at the end. Rollback: remove the two Rune crates; Link in moe-proto and Client::link are additive.
