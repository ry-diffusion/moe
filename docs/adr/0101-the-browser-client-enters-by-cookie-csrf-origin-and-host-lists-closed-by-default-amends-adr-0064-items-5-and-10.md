# The browser client enters by cookie, CSRF token, Origin allowlist and Host list, closed by default (amends ADR 0064 items 5 and 10 and ADR 0100, card #543)

Status: accepted
Date: 2026-12-18
Card: #543

## Context

ADR 0064 item 5 refused every request with an `Origin` with a 403 "until the wasm cookie path (7.8) is built", and item 10 left the cookie, CSRF and `Host` check to this card. A browser cannot set `Authorization` on a WebSocket upgrade (ADR 0099), so the moe-web-app could not reach a live daemon. ADR 0049 sections 4 and 7.8 already fix the shape: an `HttpOnly; Secure; SameSite=Strict` cookie, a CSRF token, `Origin` and `Host` checks. The orchestrator decided (2026-12-18) that the production path is the cookie, and that the `moe.bearer.<token>` subprotocol of ADR 0099 is not accepted in production because the token would show in logs and devtools.

## Decision

1. **Closed by default.** A request with an `Origin` is a 403 unless the operator allowed that origin. The policy is outside the repository: `MOE_WEB_ORIGINS` and `MOE_WEB_HOSTS` (comma lists) and `web.conf` in the data directory (`origin=`, `host=`, `enabled=false`). It is read at every browser request, so `enabled=false` or removing a line turns the web client off with no restart or redeploy. Origin and host are compared exactly (case-insensitive, scheme and port included); `null` is never allowed. The host rule is the served address first: `Host` equal to `127.0.0.1:<port>` or `localhost:<port>` of the listener that took the connection is always a valid host (a rebinding page's `Host` is its own name, so it cannot match), and the configured list adds names for tunnels and meshes. The served address opens nothing alone: the Origin still has to be allowed.
2. **The upgrade of a browser** passes four checks in order, each its own status: Origin allowed (403), `Host` in the host list, which is the DNS-rebinding check (403), the `moe_token` cookie holds a device's token (401), the CSRF token matches (403). A request with an `Origin` ignores `Authorization`: the cookie is the browser's only credential. Native clients (no `Origin`) are unchanged. Every other route refuses an `Origin` as before (403).
3. **Cookies.** `moe_token=<token>; HttpOnly; Secure; SameSite=Strict; Path=/v1; Max-Age=30 days`: the credential goes only to the protocol's path. `moe_csrf=<csrf>; Secure; SameSite=Strict; Path=/; Max-Age=30 days` keeps `Path=/` on purpose: the page is served at `/`, and `document.cookie` shows a script only cookies whose path covers the page's own, so a `/v1` path would hide the CSRF token from the wasm code. The CSRF token is not a credential.
4. **CSRF token** is `SHA-256("moe.csrf.v1:" + token)`: one-way, so it does not reveal the credential, and stateless. A browser cannot add a header to an upgrade, so the page sends it as the WebSocket subprotocol `moe.csrf.<hex>` and the server repeats that protocol in its answer. The token is compared in constant time. (State-changing HTTP calls beyond the pairing form do not exist yet; when they do, they take the same value in a header.)
5. **Where the cookie comes from.** `moe-daemon pair` serves, on its loopback listener and only while its code lives, `GET /pair` (a form with no script or style, CSP `form-action 'self'`) and `POST /pair` (code and name). The POST needs an allowed Origin (a missing one is refused) and Host, spends the code like any pairing (same rate limits and audit), and answers with the two cookies; the token is in no body or other header. The route is `Access::PairingPage`: the main listener does not serve it. A browser sends a cookie to every port of a host, so the cookie set from the pairing port is read by the main listener. `Secure` cookies are accepted on `localhost` and `127.0.0.1` by Chrome and Firefox; Safari needs HTTPS (the Tailscale name), and that is what the host list is for.
6. **Not accepted:** the `moe.bearer.<token>` subprotocol (a test shows a 401), a token in a URL, a wildcard origin. No development subprotocol was added.
7. **Route enumeration** (ADR 0064 item 5) now allows exactly three rows without a token: the pairing handshake, the pairing page and the static rows (ADR 0100). A test fails on any other.
8. **Settings action in release builds.** With #542 (ADR 0091) landed and this path closed by default, the desktop's Settings action to open the listener is no longer debug-only (ADR 0077).
9. **Scope.** A device paired by the form has the scope of its code: `moe-daemon pair` makes `control` and `pair --read` makes `read` (ADR 0064 item 1, the user's decision of 2026-12-12). The page says nothing else; the default is not `read`.
10. **The wasm client** connects with no token: the browser attaches the cookie, and `moe-web-app` reads `moe_csrf` and sends `moe.csrf.<hex>`. Its bearer path (ADR 0099) is removed.
11. **Protocol /v1.** The frames are unchanged. Handshake for a browser: upgrade with `Cookie` and `Sec-WebSocket-Protocol: moe.csrf.<hex>`; for a native client: `Authorization: Bearer`. Both then send `hello`.

## Options considered

Token as a subprotocol in production: rejected, it is visible in devtools and proxies. A CSRF token stored on the server: rejected, derived stateless is enough and revoke already invalidates it with the token. Pairing on the main listener: rejected by ADR 0064 item 3. A default allowlist of loopback origins: rejected, a default that opens is the wrong failure mode for a shell on the host.

## Consequences

Easier: the web app can reach a live daemon behind a tunnel, and turning it off is a file edit. Harder: the operator must write two lists before a browser works, and a stolen cookie is a stolen token until revoke (HttpOnly keeps script from reading it). Not verified here: a real browser (the browser test card), Safari behaviour of `Secure` on loopback, the bundle moving behind the cookie (ADR 0100 left that open).
