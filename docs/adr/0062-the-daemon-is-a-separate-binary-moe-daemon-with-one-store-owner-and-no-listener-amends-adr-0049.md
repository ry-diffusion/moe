# The daemon is a separate binary, `moe-daemon`, with one store owner and no listener (amends ADR 0049 sections 2 and 7.1, phase 2 first cut)

Status: accepted (item 2 amended by [ADR 0152](0152-a-second-moe-on-the-same-data-directory-brings-the-first-one.md))
Date: 2026-12-11
Card: #487
Amends: ADR 0049 (by reference; nothing in it is rewritten)

## Context

ADR 0049 names a `moe daemon` that does not link GPUI. The `moe` binary is the GPUI app: `moe daemon run` as a subcommand would link GPUI, Objective-C and the font stack into a process that must also run on a Linux devbox with no display. The Host is now an actor with a mailbox (`moe-host/src/actor.rs`, ADR 0055, 0061, cards #502-#534), so it runs with no entity.

## Decision

1. **The daemon is its own crate and binary: `crates/moe-daemon`, `moe-daemon run`.** It depends on `moe-host`, `moe-mcp`, `moe-acp`, `moe-plugins`, `moe-db`, never on `gpui` or `moe-ui`; a test (`crates/moe-daemon/tests/no_gpui.rs`, as `moe-host`'s) holds that. The user-facing name `moe daemon ...` of ADR 0049 can be a thin forward later; the process that runs is `moe-daemon`. This is the only change of format.
2. **One owner of the store.** `moe_host::ownership` takes an exclusive lock on `<data dir>/moe.owner` for the life of the process. The daemon refuses to start when anyone holds it, or when something answers on `moe.sock`. The desktop refuses to start only when a *daemon* holds it, so a desktop with no daemon behaves as before. Reason: both reattach holders and tick Autopilot; two owners would spawn two workers for one card.
3. **No listener in this phase.** `remote.enabled` stays `false`; there is no environment override. The daemon reads the stored setting `remote.enabled` only to log that the network server does not exist yet, and binds nothing. The sessions MCP socket (`moe.sock`, `0600`, ADR 0049 section 3) is the only socket and is unchanged; a test asserts the process holds no TCP or UDP socket.
3a. **The data directory is never guessed.** The daemon takes `--expect-data-dir-under <dir>` and exits before opening anything when the resolved data directory is outside it; the tests always pass a temporary HOME. A daemon started with no flag uses the user's directory, as a deliberate act.
4. **Quit is one routine.** SIGTERM and SIGINT run `moe_host::lifecycle::quit_save` (every changed session to the writer, then the writer's bounded flush, as the app's quit does) and exit. Holders are detached (ADR 0003): nothing in the shutdown signals them, and the test checks a holder's socket still answers afterwards.
5. **The MCP socket serves a subset first.** The sessions MCP dispatch still lives in the shell (`app/mcp.rs`, on the entity). The daemon serves `list_sessions`, `get_session` and `start_session`/`spawn_task` on the Host (the prompt is optional, as in the protocol's `NewSession`; the desktop's tool insists on one); every other tool answers `not available in the daemon yet`, so a caller learns it instead of hanging. Moving the rest, and the effects of item 6, is card #541; the daemon calls the same `Host` methods and the same role guard (`moe_host::mcp::check_role`).
6. **Parked effects not handled yet are counted and logged**, never dropped silently: the daemon drains `Host::take_done()` and handles the launch load (transcripts, reattach of live holders, restored queues); the effects that today only the shell runs (toasts, fencing a worker of an expired lease, plugin commands, ADR commits after an integrate) are logged at `warn` with their count.
6a. **The daemon refuses to run with an in-memory store.** `cargo test --workspace` unifies `moe-host/test-support` into every binary of the run, so the daemon built there has no persistent store; `moe_host::IN_MEMORY_STORE` makes it exit with an error instead of saving nothing. Its process tests skip loudly in that run and execute in the gate step `cargo test -p moe-daemon`.
7. Both targets compile in the gates: `cargo check --target x86_64-unknown-linux-gnu -p moe-host -p moe-daemon` and the wasm check join `.moe/worktree.toml`.

## Options considered

`moe daemon run` inside the GPUI binary: rejected, links GPUI. A cargo feature that drops the UI from `moe`: rejected, one crate would have two dependency trees and the no-gpui test could not hold. A lock held by the daemon only: rejected, the desktop would not know to stay out.

## Consequences

Easier: the Linux build is a plain Rust binary; the headless core is proven by a test that starts a real process. Harder: until the effects of item 6 move to the Host, an autopilot-driven daemon would run workers whose lease expiry is only logged, so **Autopilot must not be turned on for any project on a daemon until card #541 lands** (it is off by default; `moe-daemon run --help` says so) and this phase ships no installer or service unit (card 2d). Rollback: delete the crate; the only edit in the shell is `boot_host` (a move of code) and the ownership check at the start of `main`.

## Update (card #490)

The Linux arms of ADR 0049 section 6 now exist: `moe-daemon install` writes a `systemd --user` service (`Restart=on-failure`, `KillMode=process`) and warns when `loginctl` linger is off; holders start as transient `systemd-run --user` units when a user manager answers, else with `setsid` (`moe-acp/src/platform/{linux,systemd}.rs`, decisions pure in `systemd.rs`); the worktree setup clones `target/` with `cp --reflink=always` on Linux. The Linux-only tests run in the `linux` CI job. Autopilot is still off on a daemon until #541.
