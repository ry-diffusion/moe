# A paired device has control by default, and pairing and the listener are built so nothing is served without auth (amends ADR 0049 sections 7.4 and 7.11, card #489)

Status: accepted
Date: 2026-12-12
Card: #489

## Context

ADR 0049 section 7.4 said a newly paired device gets scope `read`, promoted to `control` only by `moe daemon grant` on the host or by approval from another `control` device, and section 7.11 repeated "Default `read`". The user answered the open questions on 2026-12-12: every paired device gets control directly. The reason is that the one-time pairing code is printed on the host's console, so whoever holds it already has a shell on the host; a read-first step adds friction and protects nothing that the console did not already. The user also confirmed: `read` stays available for people who want it, terminals and port forwards need `control`, a forwarded dev server opens in a browser only on its own origin, and access is by Tailscale or SSH tunnel always with the device token inside it. Card #489 implements sections 7.4 to 7.10 on top of the #488 server (ADR 0063), which until now could only be turned on in test builds.

## Decision

1. **Scope.** `moe-daemon pair` pairs the device with scope `control`. `moe-daemon pair --read` pairs a read-only one, and `moe-daemon grant <device> read|control` changes a scope from the host at any time. The `--control` flag and the "first device only" rule of 7.4 no longer exist. A `control` device may promote another device (approval from a trusted device, 7.4 b); **no device may change its own scope** and a `read` device approves nothing. The UI must say at pairing that the device "can run commands on this machine".
2. **Local-only commands** (7.12) are refused for every scope: settings writes (`SetAutopilot`, `SetGate`, `SetFsd`, `SetCouncilPick`); `restart_app`, `integrate` and plugin management are not protocol commands at all. A free-form working directory (`NewSession`, `TermOpen`) must be a project folder or inside one, with no `..`. The policy is a match on `Command` with no wildcard, so a new command does not compile until someone decides what it needs.
3. **Pairing** runs in `moe-daemon pair`, its own process on the host: it prints a 128-bit code (26 base32 characters, text and QR), valid 2 minutes, single use, and serves only `/v1/pair` on 127.0.0.1 until the code is used or expires. The device sends the code and a name in one frame and gets a 256-bit token; the host stores only its SHA-256, with name, created, last seen, last address and scope (`devices` table, schema version 7). The main daemon's listener does not serve the pairing route at all.
4. **Listener.** `moe-daemon run --listen [port]` is the only way to a listener: the `remote.enabled` setting no longer opens anything, there is no environment override, the address is 127.0.0.1 only, and it opens only when at least one device is already paired (otherwise the ready line says `remote_refused`). The `test-listener` cargo feature is gone: the server is always compiled, and cannot be built without an `Auth` (`Config` has no `Default`).
5. **Auth at the upgrade, outside the routes.** `ROUTES` lists every path and its `Access` (`Token`, or `PairingCode` for the handshake). One function, `admit`, runs first and decides from the route's access alone: the token is the `Authorization: Bearer` header of the upgrade (never a first message, never a URL), compared in constant time against every stored hash, with the address's block checked before any hash. A path outside `ROUTES` is a 404; a request with an `Origin` header (a browser) is refused with 403 until the wasm cookie path (7.8) is built. A test enumerates `ROUTES` and fails if a route other than the pairing handshake lacks a token.
6. **Limits** (7.7): pairing attempts 5/min per address with exponential back-off (1 min doubling, capped at 1 h) and a host-side log line; failed auth 10/min per address then a 15-minute block; a per-device token bucket for commands (burst 60, 20/s); 1 MiB per frame (close code 1009); 4 connections per device; 16 in all.
7. **Revoke.** `moe-daemon devices`, `revoke <device>|all`. A device is found by id, id prefix or name. Sockets close at once when the revoke happens in the daemon's process (a remote `RevokeDevice`), and within a second when it happens in another process (each connection looks at the store every second and before every command, which also makes `grant` effective at once). A device unused for 30 days is deleted at its next try.
8. **Audit.** `audit_log` (table, append-only: triggers abort any UPDATE or DELETE, and no API deletes) plus a rotating file `<data dir>/audit/audit.log` (1 MiB, 5 files, mode 0600): time, device id and name, address, kind, target, result, SHA-256 of the payload bytes. Results: ok, denied, rate_limited, bad_auth, error, unanswered. `ok` or `error` is written when the Host answers, not when the command is queued. Pairing codes issued and consumed, auth tries, grants and revokes are audited, including the host's own (device "host"). `moe-daemon audit [n]` prints it.
9. **Secrets.** `Token`, `PairingCode` and `TokenHash` print `<redacted>` for Debug and have no Display; the pairing frames do the same. The daemon's log filter forces `tungstenite=off`, because that library prints the payload of every frame at TRACE, which would put the pairing reply's token in the log. A test runs the whole story at TRACE and searches the log and every Debug for the secrets.
10. **Not in this card.** The browser cookie and CSRF path and the `Host` check (7.8), `moe daemon install/start` enabling the listener, the Settings action with the local macOS prompt, the native client's Keychain or Secret Service storage of the token, and the wire format for `--listen` under a service unit belong to the client and install cards.

## Options considered

Keep `read` as the default (ADR 0049 as written): rejected by the user, since the code already proves shell access on the host. Pair inside the main listener (a pairing route on the daemon's own port): rejected, because it needs the "at least one device paired" rule to be broken for the first device and exposes a code-guessing endpoint permanently; a separate short-lived pairing listener in `moe-daemon pair` has neither problem. Enable the listener through the `remote.enabled` setting: rejected, a setting is something any settings write can change; an explicit flag of the process cannot be flipped from inside.

## Consequences

Easier: one flow to pair, a device works at once, the host's shell is the single point of authorization, and every remote action leaves a line. Harder: a stolen token on a `control` device is a shell until revoked (the residual risk of 7.8 now applies from the first device); the audit log can only grow (rotation bounds the file, not the table). The `moe.db` is copied to `backups/` before schema 7 by the existing ADR 0040 gate. Rollback: replace `moe.db` with the pre-migration copy; the new tables are additive, so an older build ignores them. Next: the browser cookie path, install/start and Settings enabling, and the native client's token storage.

## Amendment (card #543, ADR 0101)

Item 5's 403 for any request with an `Origin` is now the default only: the wasm client enters with an `HttpOnly; Secure; SameSite=Strict` cookie, a CSRF token, an allowed Origin and a checked Host, all configured outside the repository (ADR 0101). Item 10's cookie, CSRF and `Host` check are built there; the route-enumeration test also allows the browser pairing page.

## Amendment (card #724, browser writes and blobs)

- **`GetBlob` needs `control`**, like `UploadBlob`. ADR 0049 section 7.11 listed `read` as "list, view, board snapshot, notices, resource samples"; the bytes of a session's pictures are not in that list, and a device paired `--read` is one the user wanted to look and not to carry things away. A `read` device is refused `UploadBlob`, `GetBlob` and every session or board write with `forbidden`, audited as `denied`; tests: `policy.rs` and `moe-daemon/tests/writes_634.rs`.
- **A blob is a hash and some bytes.** `GetBlob` takes only a lowercase 64-hex SHA-256 (anything else is `bad_request`), never a path, and answers the bytes and a type sniffed from them, never where they were found. `UploadBlob` takes a picture type (`image/png`, `jpeg`, `gif`, `webp`) and at most 8 MiB decoded (judged on the text before decoding); the host's stash keeps 32 (`moe-host/src/write.rs`). Over the wire the 1 MiB frame cap of item 6 is the tighter limit today.
- **The welcome carries the device's scope** (`Welcome.scope`, optional, so an older daemon or client is unaffected) so the browser can show what it may do enabled. It is only a hint for the screen: the daemon still checks every command.

## Amendment (card #728, ADR 0103)

`UploadFile` is a `control` command like `UploadBlob`: a `read` device is refused with `forbidden`, audited as `denied`. Size, type and name are judged by the host (8 MiB per file, 16 MiB and 8 files per message, any type as inert data, basename only); the file lands in the session's upload folder, never at a client-chosen path.

## Amendment (card #730, ADR 0104)

Item 6's 1 MiB frame stays. A file above it goes up as `UploadChunk` pieces and an `UploadFinish`, `control` like `UploadFile`; the daemon keeps the pieces in memory only, at most 4 open uploads per device, dropped after 60 s without a piece, with order, size (8 MiB) and SHA-256 checked on the host before the file is stored.
