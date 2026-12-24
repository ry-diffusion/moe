# Moe's interface is rewritten in Rune as a new app beside the GPUI one, which stays until each screen has parity

Status: accepted
Date: 2026-12-24
Card: #1089

## Context

The user chose Rune as the UI SDK for their apps and approved the complete rewrite on 2026-12-23. They asked for an app that never waits and always shows loading states, motion in everything, and components wherever possible, with today's look kept. The current UI is about 70 thousand lines of GPUI in moe, moe-ui and moe-web-app, and the shell can still call the Host and wait for it. Rune is pre-release and changes daily. The full plan is docs/research/rune-migration-plan.md.

## Decision

1. A new app, crate moe-rune, grows beside the current one in this workspace. The Host, daemon, database, protocol, plugins and texts stay. The GPUI app is the default until stage 8 and is removed in stage 10.
2. moe-rune reaches the Host only through moe-proto messages. It does not depend on moe-host or moe-db and does not use std::fs, std::process or block_on; a test refuses them. The binary connects the two.
3. Everything that comes from outside the UI is a Load<T> (idle, loading, ready, refreshing, failed), matched exhaustively. Flows with phases are state machines: step(state, event) returns effects.
4. Colours, measures, springs and shared parts live in the crate moe-kit, built on rune-kit. Motion lives inside the component. A test refuses such values outside moe-kit.
5. Rune is pinned to one commit, never a branch, and upgraded on purpose.
6. The new sidebar exists only in the new app. From stage 2 on, the current app receives only fixes.
7. Compiling, rule tests, element trees and headless images run on a Linux machine the user listed. Feel, frame rate, glass, keyboard accents, signing and release measurements are checked on the Mac.
8. The order is the plan's stages 0 to 10. Stage 0 is a short proof whose measurements are reported before stage 1 starts.

## Options considered

Porting screen by screen inside the current app: two UI runtimes in one window, and the waiting calls would stay possible. Staying on GPUI: against the user's choice of one SDK. Depending on OpenCode's session-view crate: it is tied to OpenCode's data model, so it is a reference only. Moving the whole project to the Linux machine: the current app has Mac-only tests.

## Consequences

Two apps exist for a while, so UI cards for the old one must be fixes or move to the new one. Rollback is per stage: the old app keeps working. Tests that depend on GPUI are rewritten per stage on Rune's headless mode. Headless images drawn on the CPU do not prove GPU-only effects such as the glass lens. Glass on floating surfaces is still the user's decision; until then it stays in one component behind a setting.
