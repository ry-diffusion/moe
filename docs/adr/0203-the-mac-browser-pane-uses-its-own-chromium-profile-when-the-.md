# The Mac browser pane uses its own Chromium profile when the engine is enabled

Status: accepted
Date: 2026-12-27
Card: MOE-1305

## Context

ADR 0194 kept the personal browser pane on WebKit until the pane could forward input, support accented text and show menus. ADR 0199 makes the installed engine the default and keeps downloads explicit. The user approved signing into sites again when the Mac pane moves to Chromium.

## Decision

When the engine is installed and enabled, the Mac browser pane starts a separate windowless CEF process for personal browsing, with its own persistent profile and normal HTTP and HTTPS navigation. It keeps the system web view as the fallback while Chromium is unavailable or switched off. Personal downloads go into Downloads under a unique safe name, and file selection requires a reply to that page's request. Camera, microphone and location requests are refused in this first implementation. Agent pages continue to use their isolated engine under ADR 0194.

## Options considered

Sharing an engine or profile with agents would mix the person's logins and network permissions with test pages. Requiring Chromium for every launch would remove the existing pane for users who have not installed the engine or have switched it off.

## Consequences

WebKit logins are not imported. Startup, downloads, file selection, accents, clipboard, menus, and recovery after an engine crash have tests against the installed CEF build. The macOS fallback can be reconsidered after the pane is verified in the app.
