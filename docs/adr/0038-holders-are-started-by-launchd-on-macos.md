# Holders are started by launchd on macOS

Status: accepted
Date: 2026-12-05

## Context

ADR 0003 keeps each agent under a detached `moe hold` that survives Moe restarts. On macOS, LaunchServices keeps the Dock icon of an exited app (`lsappinfo`: `type="Foreground" ... (exited-with-subordinates)`) while any process of its coalition lives. A holder spawned by Moe is in Moe's coalition, so every restart left a ghost second Moe icon until the last holder ended. `posix_spawn` with `responsibility_spawnattrs_setdisclaim` was tried and does not leave the coalition (measured with `lsappinfo`).

## Decision

This amends ADR 0003; the holder, its socket, journal and reattach protocol are unchanged. Only how the holder process is started changes, and only on macOS, in `moe-acp`'s platform module: the holder is bootstrapped as a launchd job in the `gui/<uid>` domain (one label `br.com.zesmoi.moe.hold.<key>`, `RunAtLoad`, no `KeepAlive`, `AbandonProcessGroup`). launchd, not Moe, is its parent, so it has its own coalition. The job plist carries the profile environment, so it is written 0600 in a 0700 directory and deleted right after `launchctl bootstrap`. If launchd refuses, Moe falls back to the previous plain detached spawn (a ghost icon is then possible, agents still survive).

## Consequences

One Moe icon after a restart; agents still reattach. A finished holder leaves an idle job entry until the next spawn of the same key bootstraps over it (it is booted out first). Other platforms are unchanged.
