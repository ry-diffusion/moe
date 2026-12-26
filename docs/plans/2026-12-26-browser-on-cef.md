# The browser on CEF

Plan only. Nothing was built or run. `OC:` is a path in [opencode](https://github.com/anomalyco/opencode/tree/74949959), branch `dev`, read at commit 74949959.

## What opencode really uses

**It is CEF.** It is not Electron. The desktop on `dev` is a Rust app on Rune, and the browser is CEF 158 (crate `cef = 158.1.0`) in a separate program that is downloaded the first time a browser page is needed (`OC:packages/desktop/README.md:57`, `apps/browser-engine/Cargo.toml`). Pages are painted off screen and reach the Rune window as shared surfaces (`windowless_rendering_enabled`, `external_message_pump` in `apps/browser-engine/src/cef_runtime.rs`; `mach_tx.rs`).

| Ideas worth having | Where (`OC:packages/desktop/`) |
|---|---|
| Tabs with ids; agents name the tab on every call; hidden tabs are frozen, then closed and reopened on demand | `../plugin-browser/README.md`, `crates/browser-pane/src/residency.rs` |
| Address bar: text that is not an address becomes a Google search; `:3000` means `localhost:3000`; loopback gets `http`, the rest `https` | `crates/browser-policy/src/lib.rs` (`searches`, `resolve_address`, `with_scheme`) |
| Error page by cause: unreachable, offline, slow, certificate, redirect loop, blocked, crashed | `plugins/browser/failure.js` |
| A dead renderer keeps the tab and its address; reload starts a new one | `apps/browser-engine/src/handlers/request.rs` (`on_render_process_terminated`) |
| Agents use CDP, sent inside the process (`send_dev_tools_message`), with a list of allowed methods checked on both sides. Outside debugging switches are removed | `src/agent.rs`, `src/cef_runtime.rs`, `crates/browser-policy/src/cdp.rs` |
| Snapshot from the accessibility tree; real input; console, network, traces, heap | `../plugin-browser/README.md` |
| One kept profile per app, a throwaway one when it is locked | `apps/browser-engine/src/profile.rs` |
| No raw `file:`, no `user:pass@`; a remote server's network reaches the page through a tunnel | `crates/browser-policy`, `../plugin-browser/README.md` |

The size of this is a warning: `apps/browser-engine`, `crates/browser-pane` and `crates/browser-policy` are about 90,000 lines of Rust (`wc -l`), with extensions, Windows and Linux included. Ideas only; no code is copied.

## CEF for Rust on macOS

| Question | Answer |
|---|---|
| Crate | [`cef`](https://crates.io/crates/cef) from [tauri-apps/cef-rs](https://github.com/tauri-apps/cef-rs): 158.1.1 (2026-12-12), Apache-2.0 OR MIT, last push 2026-12-18, releases every few days in December. CEF itself is BSD-3 and ships `CREDITS.html` |
| Others | [`wef`](https://crates.io/crates/wef) 0.6.0, off screen, last release 2025-06-13. Not a choice |
| Bundle | Main program, the framework, and five helper apps (Helper, GPU, Renderer, Plugin, Alerts): `cef/src/build_util/mac.rs` in cef-rs |
| Signing | Sign inside out with hardened runtime; helpers need `allow-jit`, `allow-unsigned-executable-memory`, `disable-library-validation` (`OC:apps/browser-engine/entitlements.plist`, `scripts/package-release.sh`). Moe today signs with its own identity or ad hoc and does not notarize (`bundle.sh:115-120`) |
| Sandbox | Supported on macOS: the helper loads `libcef_sandbox.dylib` by a fixed relative path (cef-rs `cef/src/sandbox.rs`), so framework and helpers must sit in the normal bundle layout |
| Message loop | In one process with Rune: CEF needs an `NSApplication` subclass (`CefAppProtocol`) and `external_message_pump`, while Rune creates and runs the app object itself (`rune-window/src/macos/`, rune 7d60e88). In a separate process the engine owns its loop (`OC:apps/browser-engine/src/mac_app.rs`) |
| CDP | Built in. In process: `send_dev_tools_message`. Playwright `connectOverCDP` needs `remote_debugging_port`, an open local port with no password. A [2021 report](https://github.com/microsoft/playwright/issues/4054) says Playwright failed on CEF for lack of context management. Not tested today |
| Crash | A renderer crash is an event; reload works. A browser-process crash ends the whole app if CEF is inside it; with a separate process the host sees the socket close |

### Windowed or off screen

| | Windowed (`NSView` child in Rune's `NativeView`) | Off screen (surface into Rune) |
|---|---|---|
| Where CEF runs | Inside Moe | Its own process |
| Input, IME, cursor, popups, menus | Chromium does it | We forward all of it |
| Drawing over the page | Not possible | Normal |
| Crash of the browser process | Moe dies (agents go on under holders, ADR 0003) | Pane shows an error |
| Frames for Views | Ask CDP | We already have them |

Rune no longer uses wgpu (`rune-gpu/Cargo.toml`), so cef-rs's wgpu import does not help. Rune takes an `IOSurface` directly: `PixelBuffer::from_io_surface` (`rune-media-surface/src/native_surface/macos.rs`). Moving the surface between processes uses a Mach port, as opencode does.

### Sizes, arm64

| What | Size | Source |
|---|---|---|
| Official minimal download, CEF 158.0.7 | 140,860,980 bytes | [index.json](https://cef-builds.spotifycdn.com/index.json), file downloaded |
| Unpacked | 367 MB; framework 355 MB (binary 246 MB) | `tar -tv` of that file |
| Without software Vulkan and other languages | about 310 MB (**guess** from the 41 MiB saving in `OC:scripts/package-release.sh`) | |
| opencode's engine download | about 128 MB | `ENGINE_DOWNLOAD_MB`, `OC:crates/browser-pane/src/installer.rs` |
| Memory, first page, all processes | 250 to 400 MB (**guess**) | proof measures it |
| Each more page | 50 to 100 MB (**weak**: [a Windows/Linux report](https://ironpdf.com/troubleshooting/cef-chromium-memory-usage/), not macOS) | proof measures it |
| Cold start to first frame | 0.5 to 1.5 s (**guess**) | proof measures it |

## Recommendation

1. **A separate engine process, off screen, like opencode's shape.** Small in scope: one platform, no extensions, no downloads. Moe's binary links no CEF.
2. **Download on first use** to `Application Support/Moe/browser-engine/<version>/`: the official minimal archive, URL and SHA-256 written in Moe's source. Check the hash before unpacking; refuse paths and links that leave the folder. Moe.app ships our small engine and helper programs, copies them beside the framework there and signs them.

| | Download on first use | Inside the .app |
|---|---|---|
| Moe.app and every update | small | +about 310 MB (**guess**) |
| First browser page | waits for about 141 MB | at once |
| Offline first use | fails, says why | works |

3. **Switch behind the traits** `Page`, `Opens` (`crates/moe-rune/src/browser.rs`) and `AgentPage`, `AgentOpens` (`agent_browser.rs`). Agent pages first: no IME or menus needed, and CDP gives real clicks, the accessibility tree, all requests and pictures. The person's pane stays on WKWebView until input, IME and keyboard shortcuts are right. `AgentPage::run` (run a script) can be CDP `Runtime.evaluate` in an isolated world, so `agent_page.js` still works.
4. **This reverses a ruled-out choice.** ADR 0190 rejected "a Chromium of our own". It needs a new ADR. Shipping CEF also makes Moe the one who must ship Chromium security fixes, at Chromium's pace.

### Rules that stay (ADR 0190)

- Agent pages reach only `localhost`, `*.localhost`, `127.0.0.1`, `[::1]` (`moe_core::web::agent_address`). With CEF we can also check every request of the page, not only navigations. Proof checks WebSocket, WebRTC and DNS too.
- Store not kept: an in-memory request context for each session, no Keychain item.
- No downloads, no new windows, no permissions (camera, microphone, notifications).
- No debugging port. Playwright by port is opt in, for a throwaway profile, and only if the person says so: any local program could drive it.
- Sandbox on. No switch turns it off.
- Page data stays untrusted; bots and unproven callers get no tool.

Linux later: the same engine process with CEF's Linux archive; frames come by dmabuf and the sandbox needs user namespaces (`OC:apps/browser-engine/src/linux_sandbox.rs`). Not planned here.

## Steps

1. **Proof, outside the workspace.** Engine folder built by hand from the pinned archive; one sandboxed off-screen page of a local server drawn in a small Rune window; one CDP snapshot and one click. Write down: download and disk size; memory with 1 and 3 pages; start to first frame; typing to frame delay; idle CPU; `codesign --verify`; what happens after `kill` of a renderer and of the engine; a request to a public address is blocked; whether Playwright connects on a throwaway profile.
   **Stop if** (limits are our choice): frames need a copy through the CPU or typing takes over 50 ms to show; one page costs over 600 MB; idle CPU stays over 2%; start takes over 3 s; the sandbox cannot be on; or it cannot run with the signing Moe has.
2. ADR: engine, download, pin, who updates it and how fast.
3. Download, check, unpack, install, remove. Tests with a bad hash and a hostile archive.
4. Engine protocol and `AgentPage` on it, behind a setting. The `beside.rs` tests stay; WKWebView stays as the fallback.
5. CDP for snapshot, click, type, screenshot, network (steps 4 and 5 of the [browser plan](2026-12-26-browser-for-agents.md)).
6. The person's pane: input, IME, cursor, menus, tabs, address bar, error page. Then delete wry on macOS.

## Open decisions (the person's)

- Is 141 MB to download and about 310 MB on disk acceptable, and is "on first use" right?
- Agent pages only for a while, or must the person's pane change at once?
- Official CEF builds have no H.264 or AAC (`OC:scripts/package-release.sh`). Is that fine? Own builds are a large job and have patent terms.
- Is an Apple Developer ID and notarization available if ad hoc signing is not enough?
- Is a Playwright port wanted at all?

## Not checked

Nothing ran: memory, start time, signing, sandbox, Mach port transfer into Rune, Playwright. opencode's numbers are from its source, not measured.
