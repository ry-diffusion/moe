# The web app is moe-web-app: single-threaded wasm, fonts and icons in the bundle, the /v1 WebSocket with the device token in a subprotocol until #543 (amends ADR 0049 sections 4 and 5)

Status: accepted
Date: 2026-12-18
Card: #722

## Context

ADR 0049 phase 4 puts the moe-ui frame in a browser canvas. Part 1 (card #722) builds the crate and the dev transport; the daemon serves nothing yet (part 2) and the cookie, CSRF and Origin rules belong to card #543. Facts found: (1) moe-proto already has the wasm-safe pieces: wire (MessagePack frames), HelloFrame/WelcomeFrame, Client, BoardMirror and SessionMirror; the native transport (moe-host ws_client, tungstenite, threads) does not build for wasm32. (2) A browser WebSocket cannot set the Authorization header the daemon reads today (daemon net.rs and auth.rs), and the daemon refuses any request that carries an Origin until #543. (3) The spike showed the web platform has no system fonts and fetches icons on demand. (4) The threaded build needs nightly and -Zbuild-std.

## Decision

1. Single-threaded first (confirms ADR 0049 section 5): moe-web-app depends on moe-ui with gpui default-features off (no web-threads), builds on stable. Threads stay an open option, decided by measurement later.
2. Fonts are in the bundle: Atkinson Hyperlegible Next is embedded with include_bytes and registered with text_system().add_fonts before the first window; icons are served from the bundle's own endpoint (Assets::new with the bundle prefix), never a CDN. CJK stays on the upstream missing-glyph download, not in part 1.
3. Transport: one binary WebSocket to /v1 using the existing moe-proto wire and the same hello/welcome as the native client (client kind web); the wasm Transport implements moe_proto::client::Client over web_sys::WebSocket and feeds BoardMirror and SessionMirror, the same mirrors the native client uses. No change to moe-proto.
4. Dev auth until #543: the device token is passed by hand to start(addr, token) (a local argument or the page's URL fragment read once), never logged, never stored (no localStorage, no cookie, no URL query). Because a browser cannot set Authorization, the token travels as a WebSocket subprotocol (moe.bearer.<token>). The daemon does not accept that yet and still refuses Origin; accepting it, or the cookie that replaces it, is #543 and part 2. Until then the browser path is exercised by the headless native test, not against a live daemon.
5. The crate is a workspace member but not a default member, is not a dependency of moe, moe-daemon or moe-host, and compiles natively only as an rlib so the headless test can drive the same WebShell. The wasm build is scripts/build-web-app.sh, which also measures size with and without wasm-opt and brotli (docs/notes/web-app-size-722.md).
6. Part 1 is read only: session list, transcript with older-page paging, board view. Every ShellActions method that writes is a no-op.

## Options considered

Cookie plus Origin now: needs daemon changes owned by #543, out of scope. Token in the URL query: lands in logs and history, rejected. A second SPA: ruled out by ADR 0049. Threads now: nightly toolchain, unproven need.

## Consequences

The browser client reuses the native mirrors and screens, so part 1 is small. The subprotocol token is a dev bridge: until #543 lands a live browser session against a daemon does not work, and the size numbers come from the build script, not from a served bundle. moe-ui must keep compiling for wasm32 on every change (the gate checks the new crate for wasm32). Accessibility stays a known regression (canvas). Amends ADR 0049 sections 4 and 5 without rewriting them.

## Update (card #543, ADR 0101)

The `moe.bearer.<token>` dev path is gone: the page connects with its cookie and sends `moe.csrf.<hex>` read from the `moe_csrf` cookie. `start(url)` takes no token.

## Update (card #728, ADR 0102)

The composer's attach button takes any file, not only pictures: pictures still go by `UploadBlob`, other files by `UploadFile` and `Send.uploads`.
