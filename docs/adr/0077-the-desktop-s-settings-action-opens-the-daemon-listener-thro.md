# The desktop's Settings action opens the daemon listener through one shared owner, behind the macOS prompt, and is off at every start (amends ADR 0064 item 10)

Status: accepted
Date: 2026-12-13
Card: #546

## Context

ADR 0064 item 10 left "the Settings action with the local macOS prompt" to a later card, and item 4 says the `remote.enabled` setting opens nothing and no environment variable turns the listener on. Card #544 made `moe-daemon run --listen` the headless way (loopback, at least one paired device). Card #546 adds the desktop way. The card asks for a typed setting that survives a restart, while the consequences review asks that the listener state live only in memory and return off at start; and it asks that the action wait for the token in the Keychain (#542) and the browser cookie, CSRF and Host checks (#543), or stay behind a debug build flag.

## Decision

1. One owner: `moe_daemon::remote::open_listener` is the only function that checks "a device is paired", builds the `net::Config` and calls `net::start` (loopback, no address parameter). `moe-daemon run --listen` and the app both call it. `moe_daemon::remote::Remote` wraps it for a person at the keyboard: `enable` (available build, then a paired device, then the local prompt, then the bind), `disable` (drops the server, which joins every connection thread, so sockets close before it returns), `revoke` (deletes the hash and closes that device's sockets in the same step; the last device revoked also closes the listener). 2. The prompt is `trait LocalAuth` with one method; the app implements it with `LAContext.evaluatePolicy` (owner authentication: Touch ID or password) bound by hand with the `objc2` and `block2` crates the app already has, so no new dependency; tests use a fake. It runs off the UI thread. Cancel, failure or timeout bind nothing. With no paired device the action is refused before the prompt. 3. Two things are kept apart: the typed setting `remote.enabled` (`moe_host::settings::remote_enabled`, only exactly "1" is on) records what the person last chose and is written to the store, so it survives a restart; the running listener is in memory only and is off at every start, whatever the setting says, because the prompt must precede every bind. The screen says "it was on before the last restart" when the setting is on and the listener is not. No code opens a listener because of the setting or of an environment variable (a test scans the listener's source for `env::var`). 4. The action is offered only in debug builds (`cfg!(debug_assertions)` is the `available` flag of `Remote`) until #542 and #543 land; a build without the flag answers "not available". 5. The screen states that a device with the control scope can run commands on this machine, and lists devices with a revoke button. 6. Every enable, refusal and disable is an audit line with the host as actor.

## Options considered

Open the listener on app start when the setting is on: rejected, no prompt could precede it and ADR 0064 item 4 forbids a setting from opening anything. Keep the setting in memory only: rejected, the card asks for a typed setting that survives a restart; keeping it as a preference that never opens anything satisfies both. Add `objc2-local-authentication`: rejected, one class and one method do not justify a new crate. A second listener implementation in the app: rejected, one owner for bind and auth.

## Consequences

Easier: the desktop and the headless daemon cannot diverge on loopback, device and auth rules; the UI test runs with a fake prompt. Harder: the app crate now depends on the `moe-daemon` library (still no GPUI in the daemon, ADR 0062 item 1 holds). Debug builds, which Moe ships today, show the action: until #542 and #543 the token lives in the paired device's own storage only and a browser path does not exist. Remove the `cfg!(debug_assertions)` flag in the card that lands #542/#543. Rollback: remove the Settings item; `Remote` and the daemon's `--listen` are independent of it.
