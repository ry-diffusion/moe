# The daemon serves the whole MCP, applies every Done effect, and only terminal and restart_app stay window-only (amends ADR 0062)

Status: accepted
Date: 2026-12-13
Card: #564

## Context

ADR 0062 (card #487) shipped the daemon with a subset: its item 5 said the MCP socket serves only list_sessions, get_session and start_session, item 6 said the effects of Done were only logged, and its Consequences said Autopilot must not be turned on for any daemon until card #541 lands. Cards #559-#563 landed that work: the board and admin tools and start_session are one handler shared by the app and the daemon (ADR 0074; crates/moe-host/src/mcp_board.rs, mcp_serve.rs), the card-move executor and the effects of Done run on the Host (ADR 0067, 0068, 0075; crates/moe-host/tests/done_effects_562.rs). Card #564 proves it end to end: crates/moe-daemon/tests/headless_564.rs takes a card from inbox to validating with Autopilot on, a fake agent and a fake gate, and reads the result from the database. 0062 is not edited; this ADR amends items 5 and 6 and the Autopilot warning in its Consequences.

## Decision

1. The daemon's MCP socket serves every tool through the shared handler (moe_host::mcp_serve). 2. The daemon applies every effect of Done on the Host. 3. Exactly two tools stay window-only (typed moe_host::mcp_board::WindowOnly, answered with a clear message, never a panic): `terminal` (the PTY tabs: open_terminal_tab, run_in_terminal, read_terminal, list_terminal_tabs, stop_terminal_tab) and `restart_app`. Reviewers check the code against this list: mcp_board::window_only. 4. Autopilot on a daemon is OFF by default and no environment variable turns it on; only the explicit per-project setting `autopilot:<project>` = `1` in the store does (a headless Host never takes the app's 'an orchestrator is open' default). The daemon logs the projects that have it on when it starts. The warning in 0062 ('do not turn Autopilot on until #541 lands') no longer applies, and moe-daemon --help no longer says it. 5. A daemon's board cache can be stale after board_dirty (card #602, open); tests and checks read the database, not the daemon's board_list.

## Options considered

Edit 0062: rejected, accepted ADRs are not rewritten. A daemon-wide autopilot switch or an environment variable: rejected, the per-project explicit setting already exists, is what the app writes, and an environment variable would let a service unit turn on worker spawning by accident. Serving terminal in the daemon: rejected, it needs a window's PTY.

## Consequences

Easier: Autopilot can be used on a daemon; the headless test (headless_564.rs) guards the path and the default. Harder: the daemon now spawns workers when a project's setting is 1, so an existing database that has autopilot:<project> = 1 (the app's) makes a daemon started on it work at once; the start log lists those projects. No CLI toggle exists for a headless box yet. Rollback: set the project's setting to 0.
