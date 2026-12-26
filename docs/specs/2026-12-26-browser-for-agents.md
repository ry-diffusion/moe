# A browser the agents drive, inside the browser pane

Card MOE-1289. Plan: [the steps](../plans/2026-12-26-browser-for-agents.md). Status: the engine and the first step are decided; the open questions at the end wait for the person.

## Problem
An agent that changes a web page cannot look at it from Moe. It has no tool to open it, read it, click it or see its errors. The browser pane only serves the person: `moe_rune::browser::Page` has `go`, `address`, `pick`, `picked` and nothing else.

## What it does
- An agent opens a page, reads it as a text tree with element refs, acts on it, waits, takes a picture, reads console and fetch errors.
- The person watches the same page in the browser pane and can take it over.
- A run can be saved as a steps file and replayed without a model.

## What it does not do (v1)
- No Chrome or Firefox behaviour: it is Safari's engine only.
- No real OS input, request interception or mocking, file upload, downloads, popups, cross-origin iframes, device emulation, traces or profiling.
- No agents on another machine (see "Where it works").
- No access to the person's browser profile or to the page they opened in the pane.

## Engine: the system WKWebView driven by an injected script
`moe-web` (`Web::telling`) already puts a wry `WebView` in the pane and injects script (`PICK_START_JS`, `Web::script`). Add a script of our own, run with `callAsyncJavaScript` (awaits promises, can run in a separate content world so the page cannot touch our ref table; macOS 12+), and `takeSnapshotWithConfiguration` for pictures. Both are reached through wry's `WebViewExtMacOS::webview` with `objc2-web-kit`. Extra download: none.

| | WKWebView + script (chosen) | Installed Chrome over CDP | Playwright |
|---|---|---|---|
| Clicks and keys | Synthetic (`isTrusted=false`): no `:hover` styles, no user activation (popups, clipboard, file picker), key default actions only where we emulate them | Real | Real |
| Snapshot | Our DOM walk, an approximation of ARIA roles and names | Chrome's accessibility tree | Very good |
| Network | `fetch`/XHR wrapped in the page; no interception | All requests, interception | All, interception |
| iframes | Same-origin in v1 | All | All |
| File upload | Not in v1 | Yes | Yes |
| Linux, headless | No (the pane exists on macOS and Windows only, `moe_rune_app::pages`; this design does macOS) | Yes | Yes |
| Inside Moe's pane | Yes, it is the pane | No: its own window, or frames streamed and input forwarded by us | No, same |
| Size and needs | 0 | Chrome installed, separate `--user-data-dir` (required since Chrome 136) | Node 20+ and roughly 180 to 280 MB per browser on disk |

Why: the request is "inside Moe's own pane, with the person watching beside", and only this gives it without shipping or remote-drawing a second browser. An agent that needs Chrome fidelity or Linux can use Playwright's own MCP server next to this; Moe does not need to wrap it.

For comparison, opencode (`packages/desktop`) takes the heavy road: its own Chromium (CEF) sidecar (`apps/browser-engine`, about 128 to 142 MB downloaded, `ENGINE_DOWNLOAD_MB`), pages painted off screen into its Rune UI, and CDP from the host (`features/browser/src/rpc/exec`: `Input.dispatchMouseEvent`, `DOM.getContentQuads`; `crates/browser-pane/src/tools/snapshot`: built from `Accessibility.getFullAXTree`). That gets real input and full diagnostics, at the price of a second engine to build, sign and update.

## Tools (MCP, in `moe-mcp`)
Answers are text (`handle_rpc` returns only text content). Every answer that quotes the page starts with one line saying it is untrusted page data. `target` is `{ref}` or `{role, name, nth?}`; the second form survives reloads and is what tests use.

| Tool | Arguments | Answer |
|---|---|---|
| `browser_open` | `url` | final `url`, `title`, viewport size, `loaded` (false after 15 s) |
| `browser_snapshot` | `max_chars?` (default 20000) | tree lines like `button "Save" [ref=e7]`, `truncated`. Password values are never included |
| `browser_click` | `target` | `ok` with the `{role, name, nth}` used; refused if hidden, disabled or covered |
| `browser_type` | `target`, `text`, `submit?` | same; replaces the value and fires `input`/`change` |
| `browser_press` | `key` (Enter, Tab, Escape, arrows, Backspace) | `ok`; Enter submits the form, Tab moves focus |
| `browser_select` | `target`, `values[]` | selected values |
| `browser_wait` | one of `text`, `text_gone`, `url` (substring), `target`; `timeout_ms?` (default 10000, max 30000) | `met` true or false, what was seen |
| `browser_screenshot` | none | path of a PNG of the visible page in a temp folder (as `snapshot_ui` does) |
| `browser_console` | `level?` | up to 200 latest entries, including uncaught errors and rejected promises |
| `browser_network` | `failed_only?` | `fetch`/XHR: method, URL, status, duration. Says that other resources are not listed |
| `browser_evaluate` | `script` | JSON result, cut to 20000 chars; runs in the page's world |
| `browser_tabs` | `action` (list, new, select, close), `tab?` | tabs with id, url, title, which is selected |
| `browser_run` | `file` (inside the session folder) | pass/fail per step, stops at the first failure |

All act on the session's selected tab, so only `browser_tabs` takes a tab id.

Refs belong to one document. After a navigation an old ref answers "stale, take a new snapshot". A timeout or lost reply never means the action did not run.

## Repeatable test
A steps file is JSON: a list of `{"tool": "...", "args": {...}}` using the same tools, with `{role, name}` targets (the action answers give them) and `browser_wait` as the assertion (`met: false` fails the run). The agent writes the file; `browser_run` replays it with no model. No recorder and no second format.

## What the person sees
- When the session on screen has an agent page, the Browser pane offers "Agent" beside their own page, with the last action in one line.
- Take over: they just click or type in it. Real input has `isTrusted=true` and the agent's has false, so the script can tell them apart. From then on agent actions answer "the person took over" until they press "Give back". Reading (snapshot, console) keeps working, and the pane says so, so they know what the agent can read.
- "Close" ends the agent page.

## Safety
- Agent pages use a non-persistent data store (wry `with_incognito`), never the default store the person's pane uses. For a login, the agent types a test account into the form, or the person takes over and signs in (then the agent acts inside that login until the page closes, and the pane says so).
- Addresses: `localhost`, `*.localhost`, `127.0.0.1`, `[::1]` are allowed. Any other `http(s)` host needs a click by the person, per session and host. `file:`, `data:` and other schemes are refused (`moe_core::web::normalize_url` lets them through, so the agent path checks itself). The check also runs in the navigation handler, to cover redirects and links. It does not stop a page's own subresources or requests to other hosts.
- Page text, console, network and `evaluate` results are untrusted data. Messages from the page are capped in size and count and can never start an action; the page can fake console and network entries.
- Bots and unproven callers get none of these tools (`tool_allowed`).

## Where it works
v1: agents run by the Moe app that has the window, on macOS. The daemon alone answers `WindowOnly`, like the terminal tools (`moe_host::mcp_board::WINDOW_ONLY`). An agent on a Linux machine over ssh would need the daemon to ask an attached Mac to act, plus a forwarded port so `localhost` means the agent's machine (ADR 0166 item 7 already forwards ports). That is a later card; until then such agents use Playwright headless.

## How anybody checks it is done
With a small local page (a form, a delayed message, a console error, a failing fetch):
1. An agent opens it, types, submits, waits for the message, reads the error and the failed request, takes a screenshot. The person sees each action in the pane.
2. `browser_run` on the saved file passes; after changing the button label it fails at that step.
3. A cookie set in the person's pane is absent in the agent page. `browser_open` of a public address is refused until the person allows it.
4. After the person clicks in the agent page, the next `browser_click` answers "the person took over".

## Not verified
Nothing was built or run. Unknown until step 1 of the plan: whether a WKWebView that is hidden or whose pane is closed still runs timers, lays out and snapshots; how `alert`/`confirm` behave under wry; whether native `NSEvent`s sent to the view could later give trusted input. Whether the Rune app is already the one in daily use was not checked.

## Open questions
1. Is testing in Safari's engine with synthetic input enough, or is Chrome behaviour or Linux needed from the start? If so, the engine choice changes to CDP.
2. Is a picture of the agent's own web page (`takeSnapshot`, not a screen capture) fine under the no-screen-capture rule of card #816?
3. Outside localhost: is a per-session click right, or should agents be limited to localhost?
