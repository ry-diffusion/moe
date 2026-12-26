# Moe uses installed Chromium by default and downloads it on request (amends ADR 0194)

Status: accepted
Date: 2026-12-26
Card: MOE-1330

## Context

MOE-1330 asks for CEF by default. The official framework is a large download. The old opt-in marker cannot distinguish a previous opt-out from a first run. See [ADR 0194](0194-the-browser-runs-on-chromium-in-a-process-of-its-own.md) and MOE-1305.

## Decision

Prefer installed CEF for agent pages. install::enabled checks for an explicit browser-engine-off marker outside the installation. Preserve that choice across removal. Keep the desktop fallback and the system web view for personal browsing pending parity. Show the download size in Settings and fetch only on request. Check the pinned official SHA-256 before unpacking. Refresh the two Mac programs from the app and sign them at startup. Require both programs. Keep the sandbox and route link-local traffic through the blocked proxy. Disable extra windows, printing and client certificate selection. Isolate the Mac clipboard.

## Options considered

Requiring an opt-in hides an installed engine. Fetching on first navigation spends bandwidth without a separate choice.

## Consequences

The framework is verified at installation. Its directory must remain trusted. Local services including forwarded ports remain reachable. Address and request checks refuse debugger ports 9222 and 9229, but do not cover WebSocket handshakes. A previous user without a marker can turn CEF off in Settings.
