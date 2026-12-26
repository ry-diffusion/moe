# The browser for agents, step by step

Card MOE-1289. Spec: [what it is](../specs/2026-12-26-browser-for-agents.md).

## [x] 1. An agent opens a local page and reads it
`browser_open`, `browser_snapshot`, `browser_console`. Useful alone: the agent sees whether its page renders and what it logs.
- `moe-mcp/src/lib.rs`: three tools in `tools()`; bump `TOOLS_API` to 2.1.0 and the test that names it.
- `moe-host/src/mcp_board.rs`: add them to `WINDOW_ONLY`. New `moe-host/src/browser_tools.rs`: argument and address check (localhost only). `moe-host/src/orchestra/cards.rs` `tool_allowed`: refuse bots and untrusted callers.
- `moe-web/src/lib.rs` (+ `agent.js`): a non-persistent agent `Web`, navigation handler with the address check, init script collecting console and errors (capped), snapshot script, `callAsyncJavaScript`. `moe-web/Cargo.toml`: `objc2-web-kit` (already in the tree through wry).
- `moe-daemon/src/owner.rs` `App`, `moe-daemon/src/mcp.rs` `app_tool`: a `browser` call with a reply channel and a timeout.
- `moe-rune-app/src/owner.rs` (`AtDesk`), `system.rs` (`Window`, `AppHandle::update`), `web.rs`; `moe-rune/src/browser.rs` and `view/panel/browser.rs`: one agent page per session, shown in the pane.
- ADR for the engine choice and the address and profile rules.
- Check: tests for the address check (redirect, `file:`, look-alike hosts) and the role refusal; a fake `Page` as in `moe-rune/tests/it/beside.rs`. By hand: open a local page and snapshot it, then repeat with the pane closed and with another session on screen, and write down the result. If a hidden view stalls, keep it attached outside the window's visible area before going on.

As built: the address check is `moe_core::web::agent_address` (no `moe-host/src/browser_tools.rs`), the script is `moe-rune/src/agent_page.js`, the tools are in `moe-rune/src/agent_browser.rs` and the web view in `moe-web/src/agent.rs`. A page that is not in the pane is mounted out of sight from the start. Not yet seen in the real app.

To check by hand, in the app:
1. With a local server running, ask the agent of the open conversation to call `browser_open` with its address, then `browser_snapshot` and `browser_console`. Open the Browser pane and press the laptop button: the agent's page is there.
2. Close the pane and repeat, then switch to another conversation and ask the first agent to repeat. `browser_open` must answer `loaded: true` with a viewport of more than 0x0, and a later snapshot must show what a `setTimeout` changed.
3. If a page out of sight does not load or its timers stall, the slot in `agent_browser::offstage` needs another place (inside the window, under the canvas).
4. Type in the composer while the agent opens a page: the keyboard must stay there.

## [x] 2. Act and wait (written, not yet compiled)
`browser_click`, `browser_type`, `browser_press`, `browser_select`, `browser_wait`; `{ref}` and `{role,name,nth}` targets.
- `moe-web` (`agent.js`, `lib.rs`), `moe-mcp`, `browser_tools.rs`, `WINDOW_ONLY`.
- Check: the spec's fixture page; covered, disabled, stale ref and timeout each answer in words. A React-style controlled input keeps the typed value.

## [x] 3. Take over (written, not yet compiled)
- `agent.js` reports the first `isTrusted` input; `moe-rune/src/browser.rs` holds the state; `view/panel/browser.rs` gets "Agent", last action, "Give back", "Close"; strings in `moe-i18n`.
- Check: a `beside.rs` test that actions are refused after take over and work after "Give back"; by hand, that the agent's own clicks do not trigger it.

As built (2 and 3): one script, `agent_page.js`, for reading and acting; `browser_wait` is asked from the app every 100 ms, so it goes on through a navigation. To check by hand, in the app, with a local page that has a form, a button under an overlay and a delayed message:
1. Ask the agent to fill the form, choose an option, submit with Enter and wait for the message; then to click the covered button (it must say what covers it).
2. With the pane on the agent's page, click in it: the bar shows "Give back" and the next action of the agent is refused. "Give back", and it works. "Close" ends the page.
3. The agent's own clicks and typing must not bring up "Give back".
4. A React form keeps what the agent typed.

## [ ] 4. Pictures, requests, evaluate
`browser_screenshot`, `browser_network`, `browser_evaluate`.
- `moe-web` (`takeSnapshotWithConfiguration`, fetch/XHR wrapper), `moe-mcp`, `browser_tools.rs`, `WINDOW_ONLY`.
- Check: the PNG has the viewport size and the scan in `moe-snapshot/tests/no_screen_capture.rs` stays green; a 500 and a refused connection are listed; long results are cut.
- Screenshot waits for open question 2.

## [ ] 5. Replay
`browser_run`.
- `browser_tools.rs` (runner over the same calls), `moe-mcp`.
- Check: unit tests with a fake page (pass, fail at step N, file outside the session folder refused, a step naming a non-browser tool refused); the spec's check 2.

## [ ] 6. Other hosts, by the person's click
- `browser_tools.rs`, `moe-rune/src/browser.rs`, `view/panel/browser.rs`, `moe-i18n`.
- Check: refused, then allowed for that session and host only; a redirect to a third host is refused.

## [ ] 7. Tabs
`browser_tabs`. Tabs of one session share one store (`with_data_store_identifier`, macOS 14+, removed when the session is deleted; below that each tab is separate and the answer says so).
- `moe-web`, `moe-rune/src/browser.rs`, `view/panel/browser.rs`, `moe-mcp`.
- Check: a login in tab 1 holds in tab 2 and is gone after the session is deleted.

## Later, separate cards
Agents on a remote daemon (relay to an attached Mac plus a port forward); cross-origin iframes; file upload; trusted input.
