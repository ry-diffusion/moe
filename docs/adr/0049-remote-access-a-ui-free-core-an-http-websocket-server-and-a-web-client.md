# Remote access: a UI-free core, an HTTP+WebSocket server and a web client, off by default

Status: proposed
Date: 2026-12-08
Card: #341

## Context

The user asked for a web interface for remote access and for running Moe on another machine. This ADR is phase 1 of card #341: design only, no product code. Nothing here ships enabled.

**Remote access is remote code execution on this Mac.** Agents run with `bypassPermissions` (see `permission_mode` in `crates/moe-adapters/src/claude.rs` and `codex.rs`, and `auto_answer` in `crates/moe/src/app/send.rs`). Anyone who can send a message to a session, answer a permission, or move a card that spawns a worker can make an agent run arbitrary commands as the user: read keys, push code, delete files. Every control in this ADR is judged against that sentence. A "read-only" mode is the only mode that is not RCE, and even it leaks source, transcripts and secrets that agents printed.

What exists today:

- One process, the GPUI app, owns everything. `crates/moe/src/app/mod.rs` defines `struct Moe`, a GPUI entity that holds both domain state and view state in the same struct.
- Agents already outlive the UI: holders (ADR 0003, 0038) are detached processes, and `moe-acp` (`Client`, `Event`) talks to them. A UI-free core can reattach to them, which is what makes a headless mode plausible.
- The store is SQLite behind a single `moe-io` writer thread and a read-only `moe-io-read` thread (ADR 0002, 0040, 0044, 0045); transcripts are zstd frames (ADR 0035, 0045).
- The sessions MCP (`crates/moe-mcp`, `crates/moe/src/app/mcp.rs`) is a line-delimited JSON request/reply over a Unix socket `moe.sock` (`moe_mcp::listen`, `socket_path`, `moe_db::data_dir()`). Callers prove identity with a per-session token (`authenticate_call`) and tools are gated by role (`tool_allowed` in `orchestra/cards.rs`). It is local-only and trusts filesystem permissions on the socket.
- `crates/moe-web` is a wry/WKWebView wrapper that embeds a browser *inside* the desktop window (`raw_window_handle`). It renders web pages for the desktop app; it is not a server and does not help serve a browser client. Irrelevant for this feature, except that a future remote desktop client must not use it to host the web UI.
- The Cargo workspace has no HTTP server, WebSocket or TLS dependency yet.

## Decision

### 1. Architecture

Four pieces, each independently shippable behind its own default-off setting.

1. **`moe-core-app` (UI-free core).** A new crate that owns the domain state now living in `struct Moe` and drives the same code the UI drives. It exposes `Command` in, `Event` out, plus snapshot queries. The GPUI app becomes one client of it; headless mode is a binary that runs it with no window.
2. **`moe-remote` (server).** HTTP + WebSocket inside the core process (no separate process holding state). It speaks the protocol in section 3 and nothing else. It is built on a plain async server stack chosen in phase (a); the choice must not pull a second async runtime into the GPUI app beyond what is needed, and the server runs on its own threads, off the UI thread (ADR 0044's spirit).
3. **Web client.** A small SPA (static assets) embedded in the binary with `include_dir`-style embedding and served by `moe-remote`. Rejected: reusing `moe-web`/wry (desktop-only, wrong direction) and plugin web views (plugins are sandboxed wasm, ADR 0005, and must not hold the remote surface).
4. **Desktop thin client.** The GPUI app can connect to a remote Moe over the same protocol instead of running a local core. Same `Command`/`Event` types, a `Transport` trait with `InProcess` and `WebSocket` implementations.

The local MCP socket stays as is. It is not exposed over the network. The server may call the same handler functions the MCP calls (see section 3), so a rule enforced once (role checks, `tool_allowed`, WIP limits, consequence acknowledgements) holds on every path.

### 2. State map: what lives in views today and what has to move

`struct Moe` (`crates/moe/src/app/mod.rs`) mixes four kinds of state. The core takes the first two; the UI keeps the third; the fourth is split.

**Moves to the core (domain state):**

| Today | Where | Becomes |
|---|---|---|
| `sessions: Vec<Session>`, `current`, `next_id`, `Session` (transcript `t`, `status`, `perm_mode`, queue, role, parent, `key`) | `app/mod.rs`, `session.rs`, `app/sessions.rs` | `Core::sessions`; `current` is per-client view state, not core state |
| Sending, steering, cancel, permission answers, auto-answer | `app/send.rs`, `app/perm.rs`, `app/queue.rs`, `pending.rs` (ADR 0038, 0012) | `Command::Send/Steer/Cancel/AnswerPermission` |
| Agent connection and event folding (`moe_acp::Event` into `Transcript` items) | `app/connect.rs`, `app/load.rs`, `app/migrate.rs` (ADR 0017) | core event loop; the fold is already pure-ish (`moe-core::transcript`) |
| Projects, worktrees, git changes | `app/projects.rs`, `orchestra/worktree.rs`, `git_changes` | `Core::projects` |
| Board, cards, leases, gates, integrate, councils, Autopilot, coordinator and notices | `orchestra/*` (`cards.rs`, `leases.rs`, `gates.rs`, `integrate.rs`, `council.rs`, `autopilot.rs`, `coordinator.rs`, `notices.rs`, `resume.rs`), `board_version`, `cards_by_id`, `cards_sorted`, `card_meta`, `council_cache` (caches rebuilt from the store) | `Core::board`; `impl Moe` blocks in `orchestra/` become `impl Core` |
| Settings and permission rules | `settings.rs`, `app/settings.rs`, `perm_rules` | `Core::settings` |
| Check watches, sleep and keep-awake policy, limits, accounts | `app/checks.rs`, `checks.rs`, `app/sleep.rs`, `keep_awake.rs` (OS part stays platform glue), `limits.rs`, `accounts.rs` | core, with the OS call behind a trait |
| Store access | `store.rs` (ADR 0044) | already UI-free in spirit: `store::call/read_async` are futures; the core awaits them on its own executor. The server must use these readers; never a second writer |
| MCP server | `app/mcp.rs` (`handle_mcp`, `handle_mcp_step`, `McpStep`), `moe-mcp` | handlers move into the core; `moe-mcp` stays the Unix-socket transport |
| Plugin host | `app/plugins.rs`, `moe-plugins::Host`, `plugin_overrides` | stays with whichever process runs the plugins (the core); plugin UI output is a view concern |

**Stays in the GPUI app (view state):** `composer`, `attachments`, `design_refs`, `sidebar_open/anim`, `inspector_open/anim`, `row_hover`, `collapsed`, `show_worktrees`, `renaming`/`rename_input`, `ask_other`/`ask_focus`/`ask_autofocus`, `list: ListState`, `list_key`, `follow`, `open`, `view_mode`, `thinking_expanded`, `selected_sessions`, scroll handles, `focus`, `booting`, `archived_*` paging and search, `board_lanes_scroll`, `design_pick`, everything in `view/*` and `panels/*`, toasts, tray, `theme.rs`.

**Split:** `current` (per-client selection), `agent`/`cwd`/`new_model`/`new_effort`/`new_perm_mode` (the "next session" draft: a client draft, the core takes it as arguments of `Command::NewSession`), `notifications` and `push_url` (the core decides *what* is notifiable and emits `Event::Notice`; each client decides how to show it; `notify.rs`, `push.rs` stay behind a sink trait), terminal tabs and the design tab (`panels/terminal.rs`, `panels/design.rs`, `moe-term`, `moe-figcraft`): local-only in phase (a) to (c).

**How to get there without a big bang (expand, migrate, contract):**

1. *Characterize:* before moving anything, lock today's behavior of `handle_mcp`, `send`, the transcript fold and the board moves in tests (most of `orchestra` is already testable; `app/*` needs the headless GPUI test setup from ADR 0047/0048).
2. *Expand:* introduce `Core` inside `crates/moe` as a plain struct that `Moe` owns and delegates to; `Moe` keeps its public fields as thin views of it. `Core` holds no gpui types; it emits `Event`s on a channel and `Moe` subscribes to repaint.
3. *Migrate:* move one cluster at a time in this order: read models (sessions list, board snapshot), then sessions send/steer, then orchestra, then connect/load. Every caller of a moved field is changed in the same step.
4. *Contract:* when nothing reads the old fields, extract `Core` into its own crate so that adding a gpui dependency to it fails the build.

The risk is concentrated here, not in the wire format. Cards that run in parallel and touch `app/*` and `orchestra/*` will conflict with each move, so each migration step is a small card (see phases).

### 3. Protocol: one versioned `Command` / `Event` set

- Transport: HTTP for snapshots and one-shot commands, one WebSocket (`/v1/ws`) per client for the event stream and commands. JSON text frames. The path prefix `/v1` and a `protocol` integer in the handshake version it from day one.
- Handshake: client sends `{"hello": {"protocol": 1, "client": "web|desktop", "resume_from": <seq|null>}}`; server answers with its supported protocol range and the current head `seq`. If no common version, the server closes with a typed `unsupported_protocol` error. Additive changes (new optional fields, new event kinds) do not bump the version; clients ignore unknown event kinds and fields. Breaking changes bump the major; the server may serve two majors for one release.
- Envelope: `{"v":1,"seq":N,"ts":...,"type":"...","data":{...}}`. `seq` is monotonic per core run and lets a client resume after a dropped socket (`resume_from`); if the gap is not in the ring buffer, the server sends `resync` and the client refetches snapshots. This mirrors the holder `Seq` in `moe_acp::Event::Seq`.
- Commands (client to server), each with a client-chosen `id` echoed in a `result`/`error`:
  - Reads: `ListProjects`, `ListSessions`, `GetSession { key, since_item }`, `GetTranscriptPage { key, before, limit }`, `BoardSnapshot { project }`, `GetCard`.
  - Session writes: `Send { key, text, images, delivery: now|next|later }`, `Steer { key, text }`, `Cancel { key }`, `AnswerPermission { key, request, choice }`, `Stop`, `Archive`.
  - Board writes: `MoveCard`, `DecideCard` (approve a `needs_you`), `AcknowledgeConsequences`.
  - Never exposed remotely: `NewSession`/`SpawnWorker` with a free-form `cwd`, `restart_app`, `run_in_terminal`, `open_terminal_tab`, settings writes, `integrate`, plugin management. They stay local-only until a later ADR decides otherwise.
- Events (server to client): `SessionUpserted` (summary), `ItemAppended`/`ItemUpdated { key, index, item }` (the `moe-core` `Item` enum, serialized as it already is for storage, so there is one shape), `StatusChanged`, `PermissionRequested`, `CardChanged`, `BoardVersion`, `Notice`, `ClientDisconnected`, `resync`, `error`.
- Reuse, not reinvention:
  - Command names and argument shapes for `Send`, `Steer`, `Stop`, `Cancel`, `GetSession`, `ListSessions` and the board tools are the sessions MCP tool shapes (`moe_mcp::tools()`, `session_json` in `app/mcp.rs`, delivery `now|next|later`), so one handler serves both transports.
  - ACP: the server does **not** forward raw ACP `session/update` JSON. The core already folds those into `Item`s (`moe-core::transcript`); clients receive items. ACP stays the core to holder/agent protocol (ADR 0004). Steer remains the `_moe/steer` extension below the core (ADR 0012).
  - Authorization goes through the same role gate, `tool_allowed`, with a new role `remote` that is a strict subset of what a local `coordinator` may do (no free-form spawn, no integrate, no terminal).
- Each remote command carries the device's identity into the core (`Caller::Remote { device_id }`) so that the audit log and the rules above can tell it from a local call.

### 4. Security model

**Statement of risk.** Enabling remote access gives every paired device the ability to run code as this user on this Mac, through the agents. A leaked device token is a leaked shell. The design assumes this, defaults to off, and treats read-only as the only mode that is safe to leave on.

Decisions:

1. **Off by default; nothing listens unless the user turns it on.** A fresh install and every upgrade open no new socket. The setting `remote.enabled` is `false`, stored in settings, and has no environment-variable override that turns it on. Enabling is a UI action in Settings that shows the RCE warning above and requires the user at the keyboard (a local macOS authentication prompt via LocalAuthentication, so a script with file access cannot flip it).
2. **Localhost-only bind.** Default bind is `127.0.0.1` (and `::1`) on a configured port; never `0.0.0.0` by a default, and binding to a non-loopback address is a separate explicit setting that is refused unless a TLS identity or an authenticated tunnel is configured. Remote use is expected to reach this loopback listener through a tunnel (below), so Moe itself does not need to be exposed.
3. **Auth channel: recommended is a private authenticated tunnel, either WireGuard-based mesh (e.g. Tailscale) or an SSH tunnel, to the loopback listener, plus the per-device token inside it.** Compared:

   | Option | Pro | Con |
   |---|---|---|
   | Token + TLS directly on the internet | no extra software | Moe becomes an internet-facing RCE endpoint; cert management; every scanner finds it; one token leak or one parser bug is full compromise |
   | Tailscale / WireGuard only | device-authenticated network layer, no public port, easy on phones, ACLs | needs a third-party client on every device; the tailnet is a trust boundary (a compromised tailnet node can reach the port, so the token is still required) |
   | SSH tunnel | already installed and understood, key-based auth, no new software, zero changes in Moe (loopback only) | clumsy on phones; user manages keys and the tunnel |
   | Cloudflare Tunnel with Access | no inbound port, SSO in front | a third party terminates TLS and sees all traffic including transcripts and secrets; a vendor account becomes part of the RCE path; hardest to audit |

   Recommendation: loopback listener + WireGuard mesh or SSH tunnel as the network channel, and always the application-level device token on top (defense in depth, because a mesh is not an identity for *this* app). Why: it keeps Moe off the public internet (the largest risk reduction available), needs no TLS stack in the first versions, and the two options cover desktop and phone. Token+TLS direct is allowed later only behind the explicit non-loopback setting and with a pinned self-signed certificate, not as a default path. Cloudflare Tunnel is not supported: it moves trust to a third party for no gain here.
4. **Pairing.** The user opens Settings, "Pair a device", and Moe shows a one-time code (at least 128 bits, shown as a QR and a text code, valid 2 minutes, single use, bound to the first connecting client's declared name). The device exchanges the code over the already-authenticated channel for a long-lived **per-device token** (256 bits from the OS CSPRNG). The server stores only a hash of the token (SHA-256 is enough for a high-entropy token) plus device name, created and last-seen times, and scope. The user must approve the pairing on the Mac (local confirmation dialog showing the device name and address) before the token is issued.
5. **Token storage.** Server side: hashes in the SQLite store, schema gated by `user_version` (ADR 0040). The pairing secret and any TLS private key (if phase (c) adds one) live in the **macOS Keychain** (Security framework, `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`), never in settings or logs. Clients: the desktop thin client stores its token in its own Keychain entry; the web client keeps it in an `HttpOnly; Secure; SameSite=Strict` cookie (see item 8), not in `localStorage`. Tokens, codes and `Authorization` headers are redacted from tracing output (no field of these types implements `Debug` with the value).
6. **Revoke.** Settings lists paired devices (name, last seen, scope). Revoking one deletes its token hash and closes its open sockets immediately, takes effect on the next frame, and is itself audited. A "revoke all" and a master off switch that stops the listener exist. Tokens also expire after a configurable idle period (default 30 days) and need re-pairing.
7. **Rate limits.** Per source address and per device: pairing attempts (5 per minute, then exponential back-off and a notice on the Mac), failed auth (10 per minute, then block for 15 minutes), command rate (a token bucket per device, sized for a human), WebSocket frame size (1 MiB cap), connections per device (4), and request body size. Throttles apply before token comparison does expensive work; comparison is constant-time.
8. **Browser protections (CSRF and origin).** Cookies are `HttpOnly; Secure (when TLS or a secure context); SameSite=Strict`. State-changing HTTP requests require a custom header plus a per-session CSRF token (double submit); `Origin` must match the served origin on every HTTP write and on the WebSocket upgrade (a missing or foreign `Origin` is refused for browser clients, since cross-site WebSocket hijacking is not covered by SameSite on its own); `Host` must match the configured host list (DNS-rebinding defense: a loopback server that accepts any `Host` is attackable from any web page the user visits); strict CORS (no wildcard, no credentials to other origins); `Content-Security-Policy` with no inline script and `frame-ancestors 'none'`; `X-Content-Type-Options: nosniff`. Transcript and tool output are rendered as text or sanitized markdown, never as HTML, since agents and web pages they read produce attacker-controlled text.
9. **No unauthenticated endpoint, ever.** Every route, including health, version and static assets of the SPA's app shell, requires either a valid token or is served only on the pairing path with the one-time code. There is no "public" allowlist. A test enumerates the router and fails if any route lacks the auth layer (the router is built with the auth layer as the outermost wrapper so a new route cannot opt out). `/v1/ws` authenticates in the upgrade request, not with a first message.
10. **Audit log.** Every remote request is appended to an `audit_log` table (and a rotating file for tail-ability): time, device id and name, source address, command type, target (session key, card id), result (ok, denied, rate-limited, bad auth), and a short payload digest (the hash of the message text, not the text, so the log does not duplicate transcripts). Auth failures and pairing events are logged too. The log is append-only for the server (no delete API), is shown in Settings, and is not editable by remote callers. Local MCP calls keep their current logging.
11. **Scopes.** A device is paired as `read` (list, view, board snapshot, notices) or `control` (adds send, steer, answer permission, board moves). The default is `read`; `control` requires an extra local confirmation, and permission answers for tools above a risk level need a second local confirmation in phase (b)'s first release. Because `bypassPermissions` sessions never ask, the control scope is the dangerous one and is labelled that way in the UI.
12. **Local-only tools.** Terminal tabs, `restart_app`, settings, plugin management, free-form project creation and `integrate` are not in the remote command set at all (section 3).

### 5. Threat model

- **Attacker:** (1) a network attacker who finds or reaches the listener (scanner on a LAN or tailnet, a hostile Wi-Fi); (2) a malicious web page open in the user's browser trying CSRF, cross-site WebSocket hijacking or DNS rebinding against `127.0.0.1`; (3) a thief of a paired device or its token; (4) another local user or process on the Mac; (5) prompt injection: content an agent reads (web page, issue, file) that tries to drive remote tools; (6) a compromised tunnel provider or mesh node.
- **Assets:** code execution as the user (via agents); source repositories and their remotes; credentials in the environment and files agents can read; transcripts (which may contain secrets); the board and Autopilot (which can spawn work); the SQLite store; the user's agent accounts and quotas.
- **Entry points:** the HTTP and WebSocket listener; the pairing endpoint; the token and CSRF cookie; the audit and settings surfaces; the static SPA; the web client's rendering of untrusted transcript text; the existing `moe.sock` (unchanged, local, token per session).
- **Mitigations (mapped):** (1) off by default, loopback bind, tunnel, device token, rate limits, no unauthenticated route; (2) Origin and Host checks, SameSite=Strict, CSRF token, CSP, no CORS wildcard; (3) per-device tokens as hashes, Keychain, revoke, idle expiry, scopes, local approval of pairing; (4) the listener is TCP on loopback so other local users can reach it, therefore the token is mandatory on loopback too, and `moe.sock` stays mode 0600 in the user's data dir; (5) the remote command set excludes terminals, free-form spawn and integrate; the `read` default; a remote `Send` never runs with more rights than the session already has; text is rendered inert; (6) the application token is required even inside the tunnel, and TLS terminating at a third party is a reason Cloudflare Tunnel is not supported.
- **Accepted residual risk:** a paired `control` device is a shell on this Mac, by design. A compromised phone with a live token and a reachable tunnel can run commands until the user revokes it. The audit log and a visible "N remote devices connected" indicator in the title bar are there to make this noticeable, not to prevent it.

### 6. Phases (each becomes its own card after approval)

| | Phase | Scope | Rough estimate |
|---|---|---|---|
| (a) | Read-only web view on localhost | Core read models (sessions, transcripts, board snapshot) extracted behind `Core`; `moe-remote` with `/v1` read commands and event stream; embedded SPA; loopback bind, off by default; device-token auth and audit log from the start, with pairing done locally; the auth test that enumerates routes; characterization tests | 2 to 3 weeks; the core read extraction is most of it |
| (b) | Send, steer, board actions | `Send/Steer/Cancel/AnswerPermission`, board moves and approving `needs_you`; `remote` role in `tool_allowed`; control scope and its confirmations; CSRF and Origin enforcement fully tested | 1.5 to 2 weeks |
| (c) | Remote with auth | Non-loopback bind setting guarded by TLS or tunnel, documented tunnel setups (WireGuard mesh, SSH), pairing flow polished, Keychain storage, revoke UI, rate limits, title-bar indicator, security review and a dependency audit | 2 weeks plus review |
| (d) | Headless / daemon Moe | `Core` in its own crate, a `moe daemon` binary with launchd job (like ADR 0042), no window, notifications through sinks, same store and holders; the contract step of the state migration | 3 to 4 weeks; the bulk of the `app/*` and `orchestra/*` migration |
| (e) | Desktop thin client | `Transport::WebSocket` in the GPUI app, connect-to-remote screen, views fed by events instead of an in-process core; local-only panels (terminal, design) hidden when remote | 3 weeks |

Estimates are for one developer working with agents and exclude review time. Phases (a) and (b) can start as soon as the core read and send paths are extracted; the extraction itself is split into the small steps in section 2, each a card. Phases do not ship enabled: every one lands behind `remote.enabled = false`.

## Options considered

- **Separate daemon process owning state, the GUI as client only.** Cleanest split, but a rewrite of the UI's data flow up front and no incremental path; rejected for now, reached in phase (d)/(e).
- **A thin HTTP proxy over `moe.sock`.** Fastest to build, but the socket protocol has no events, no versioning and trusts the local user; exposing it would also expose spawn, terminal and restart tools. Rejected; we reuse its tool shapes and handlers instead.
- **Forward raw ACP over the wire.** Ties clients to adapter quirks and drops the folding Moe already does; rejected.
- **Reuse `moe-web`/wry or plugin web views for the client.** Wrong direction (they embed a browser in the desktop app); plugins are sandboxed (ADR 0005). Rejected.
- **Native-only remote (SSH to a Moe on the other machine).** Works today with no code, and stays valid as the zero-risk fallback, but gives no phone or browser access.
- **Token+TLS on a public port; Cloudflare Tunnel with Access:** compared in section 4; rejected as defaults.

## Consequences

- No product code, no new dependency, no listener in this change; `cargo build --workspace` is unaffected.
- Later phases add an HTTP/WebSocket stack and TLS (phase (c)) to the dependency tree, a new `audit_log` and `devices` schema (gated by `user_version`, ADR 0040) and Keychain access on macOS.
- The `Moe` to `Core` migration touches the files every running card depends on (`app/*`, `orchestra/*`, `store.rs`); it is staged as expand, migrate, contract with characterization tests first, and each step is a small card to limit conflicts with other work. It must also respect ADR 0044 (one writer, readers through `moe-io-read`).
- The sessions MCP and `moe.sock` keep working unchanged; their handlers become shared with the remote server, so a role or WIP rule is enforced once.
- Users get a new, dangerous capability: the UI must say plainly that a `control` device is equal to a shell. If the user does not approve this model, nothing changes.
- Open points for the user: confirm the tunnel-first recommendation, confirm that `read` is the default scope, and confirm the remote command exclusions in section 3.
