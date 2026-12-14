# The host path of the sessions has no switch: MOE_HOST_SESSIONS and the old search path are gone, and the shell follows sessions through Moe::follow_sessions (amends ADR 0055 item 7)

Status: accepted
Date: 2026-12-14
Card: #614

## Context

ADR 0049 phase 1.6 put the sessions behind `MOE_HOST_SESSIONS` (and the `host_sessions` setting) so the views could fall back to `Session::t`. ADR 0055 item 7 made it the default once the #347/#348 parity tests passed; card #612 did that and the Moe restarted with it on was measured on card #614: no regression (CPU 23–35% against 12–42% before, startup 959 ms, transcripts loaded in 3.0 s off the UI thread). The old path stayed only as an escape hatch: `host_sessions_enabled()` in `moe-host/src/read.rs`, five branches in the shell (`connect`, `load` x2, the sidebar and archived search), the snapshot search (`SnapSession`, `refresh_snapshots`, `search_snapshots`, `search_sessions`, `door_refresh_search_snapshots`) and the sessions' `items_of` fallback. No script or launchd job of the user sets the variable; plugins are wasm and see no environment. Running the shell tests with the path forced on (`MOE_HOST_SESSIONS=1 cargo test -p moe`) finished only 95 of 371 tests in 10 minutes with no failure, and each slow test passes alone in under 0.2 s: with a follower attached the Host diffs every session of the shared database after every message, so the cost grows with the number of sessions in the database, times the number of tests.

## Decision

Remove the escape hatch. `MOE_HOST_SESSIONS`, the `host_sessions` setting and `host_sessions_enabled()` no longer exist, and setting the variable has no effect. The sidebar and archived searches always ask the host (`SearchSessions`); the snapshot search and its tests are deleted (its answers are kept as literal expectations in the host-search test). The shell keeps one field, `Moe::follow_sessions`, true in the app and false in the headless shell tests (`cfg(test)`) only to avoid the quadratic follower cost; it decides when the follower is kept in sync, never how a view reads: reads are the same with it off (the mirror's window when the mirror holds the session, the session's own items for the frame before its first page arrives). The tests that exercise the mirror attach the follower with `sync_mirror`. Reads of `s.transcript().items` in shell logic (tray, notify, permission and rewind by index, board_view) stay: the host owns the items and moving them to the mirror is its own card.

## Options considered

1) Keep the variable as an escape hatch: rejected, it is a second path that no test runs by default and nobody would flip it. 2) Force the follower on in every shell test: rejected, measured above, the suite stops finishing. 3) Make the follower diff only changed sessions first: right fix for the cost, but a separate card opened by the orchestrator. 4) Chosen: constant path, one explicit field for the tests.

## Consequences

Whoever set `MOE_HOST_SESSIONS=0` to opt out loses that way out; reverting the commit that removes it restores it. The follower's cost grows with the number of sessions in the database (it diffs them all after each message); a card to make it diff only changed sessions is open, and until then the headless tests keep `follow_sessions` off by default. The code search shrinks: one search path, one read rule.
