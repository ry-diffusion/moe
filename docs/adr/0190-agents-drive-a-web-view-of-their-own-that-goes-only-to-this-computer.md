# 0190. Agents drive a web view of their own, which goes only to this computer

Status: accepted (2026-12-26). Card MOE-1289. The engine changes with 0194; the rest of it stays.

## Context

An agent that changes a web page had no way to look at it from Moe. The browser pane serves the person only. The spec is `docs/specs/2026-12-26-browser-for-agents.md`.

## Decision

- The engine is the system's web view (WKWebView through `moe-web`), driven by scripts of Moe's own. Scripts that read the page run in a content world of their own with `callAsyncJavaScript`, so the page cannot change what they see of the language.
- An agent's page has a store that is not kept, never the one of the person's pane. There is one for each session, shown in the browser pane beside that session.
- It goes to `localhost`, `*.localhost`, `127.0.0.1` and `[::1]` over http or https, and nowhere else. `moe_core::web::agent_address` decides, for the tool and for every navigation. New windows and downloads are refused.
- Everything from the page is untrusted data. An answer that quotes it says so first. What the page posts is only listed (console, capped in number and size); it starts nothing.
- Bots and callers that prove no session get none of the tools. The daemon alone answers that the tools need a window.
- The page is mounted in the window even when the pane does not show it, out of sight, so it can be made and go on working.

## Ruled out

- An installed Chrome over the DevTools protocol: real input and all requests, but it cannot sit in the pane without streaming frames and forwarding input.
- Playwright: its own window and a Node runtime. An agent that needs it can use its MCP server beside Moe.
- A Chromium of our own: a download of more than 100 MB and a second engine to sign and update.
- The person's store, so that agents arrive signed in: an agent would act as the person without being asked.

## Consequences

Safari's engine only, and, when clicking and typing come, synthetic input. The address rule covers navigations, not the requests a page itself makes. macOS only. Whether a page that is out of sight keeps running and lays out has not been seen in the real app.
