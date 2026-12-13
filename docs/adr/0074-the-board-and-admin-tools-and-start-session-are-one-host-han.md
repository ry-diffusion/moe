# The board and admin tools and start_session are one Host handler; the daemon answers window-only tools with a typed error (amends ADR 0067, 0068, ADR 0062 item 5)

Status: accepted
Date: 2026-12-13
Card: #561

## Context

After #559 and #560 the shared handler served board_move, stop_session, dismiss_task, send_message and the session reads. The board and admin tools (board_list, board_add, board_link_design, board_design_reply, board_decide, adr, set_base_branch, spawn_worker, integrate) and start_session still lived in the shell, in board_deferred and on the entity, so the daemon answered them "not available in the daemon yet". start_session had two contracts: the app required a prompt and created the session through the window; the daemon's own copy made the prompt optional.

## Decision

1. moe_host::mcp_board::serve_board serves the nine board and admin tools; moe_host::mcp_serve::serve_prepared also serves start_session and its alias spawn_task. The app and the daemon call the same functions; the shell's board_deferred, board_tool, spawn_worker_now, integrate_async and the daemon's own start_session are gone. Slow reads (git, df, the ADR folder, FigCraft) run on smol::unblock, the decisions on the actor.
2. start_session has one contract, the daemon's: the prompt is optional; without one the session is created and no turn starts. The session is born on the Host (create_background_session, as workers are). What only a window does comes back as UiEffect::SessionStarted (the app shows and selects it when the caller is no session, as create_session did) and UiEffect::BoardChanged (the window re-reads the board, after a background FigCraft job when one runs). The daemon ignores both.
3. The tools that need a window (run_in_terminal, read_terminal, open_terminal_tab, list_terminal_tabs, stop_terminal_tab, restart_app) answer the daemon with the typed error mcp_board::WindowOnly ("<tool> is window only: ..."), never a panic. The app keeps serving them.
4. NewSessionDefaults carries the default folder; the app posts its own and the daemon sets its configured one, so start_target is the same call in both.
5. Autopilot stays off by default in the daemon (ADR 0067 item 5); no tool in this handler turns it on, and a test holds that.

## Options considered

Keep start_session per program: rejected, two contracts for one tool drift (the orchestrator asked for one handler). Serve the board tools by the daemon through the shell's step types (McpStep): rejected, they link GPUI. Make the terminal tools daemon-side with a PTY: out of scope, the PTY belongs to the window.

## Consequences

Easier: one place to change a board tool; parity tests (crates/moe-daemon/tests/mcp_561.rs) run each tool through the app's door (mcp_prepare then serve_prepared) and the daemon's handle and compare the answer and the database. Harder: the app's start_session without a prompt now succeeds (it used to be refused); a window effect that arrives later (FigCraft link) refreshes the board after it lands, not before the reply. Rollback: revert the commits; no data format changed.
