# The relauncher is a launchd job on macOS

Status: accepted
Date: 2026-12-07

## Context

ADR 0038 moved holders out of Moe's coalition so a restart leaves one Dock icon. `platform::relaunch` still ran `sh -c "sleep 1; open -n <bundle>"` as a child of the old Moe, so the new Moe joined the old app's coalition and kept its icon alive as `exited-with-subordinates`; every restart repeated it.

## Decision

Inside a bundle on macOS, `relaunch` submits that command as a one-shot launchd job (label `br.com.zesmoi.moe.relaunch`, `RunAtLoad`, no `KeepAlive`) through the same `submit_as` used by holders (a `Spec` parameter, not a second plist writer). The job does not inherit Moe's environment (no profile secrets); the plist is 0600 in the 0700 launchd directory and deleted right after bootstrap; a stale label is booted out first. If launchd refuses, Moe falls back to the previous plain spawn. Non-bundle and non-macOS paths are unchanged.

## Consequences

One Moe icon after a restart. A finished relaunch job leaves an idle entry until the next restart boots it out.

## Update (card #291)

The relauncher job is booted out by the next Moe at startup (not from its own `sh -c`), together with the leftover-plist sweep.
