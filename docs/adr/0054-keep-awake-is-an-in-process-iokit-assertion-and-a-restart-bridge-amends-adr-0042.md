# Keep-awake is an in-process IOKit assertion, with a bridge across restarts

Status: accepted
Date: 2026-12-10
Amends: ADR 0042

## Context

Keep-awake held a `caffeinate -i -s -w <moe pid>` child. Two measured problems (card #456, `pmset -g log`): on a restart the old Moe's caffeinate dies before the new Moe's first tick starts another, powerd saw "No Assertions" and an idle Mac on battery slept with workers running; and every test that builds a Moe ran the tick and spawned a real caffeinate (about 25 alive at once).

## Decision

1. On macOS `KeepAwake::start` takes two IOKit assertions in the Moe process (`IOPMAssertionCreateWithName`, reason "Moe: agents working"): `PreventUserIdleSystemSleep` (caffeinate `-i`) and `PreventSystemSleep` (`-s`, honoured only on AC power, as before). `Drop` calls `IOPMAssertionRelease`. FFI is declared directly against the IOKit and CoreFoundation frameworks; no new dependency. Linux and Windows are unchanged. Checked with `pmset -g assertions`: both appear under the Moe name and disappear on drop.
2. Under `cfg(test)` or the `moe-host/test-support` feature `start` returns the same type holding nothing, so call sites do not change and tests start no process and take no assertion.
3. Restart bridge: before relaunching, and only while the guard is held (`Host::keep_awake_bridge`), Moe starts a detached `caffeinate -i -s -t 90` in its own process group. The new Moe's guard takes over; the bridge expires by itself.
4. The bridge is a process, not a relauncher assertion (plan B), for two concrete reasons: the ADR 0042 relauncher is `sh -c "sleep 1; open -n <bundle>"`, which cannot call IOKit; and the next Moe boots that launchd job out at startup (card #291), which would drop an assertion held by it before the new Moe's first tick, reopening the gap.

## Consequences

No helper process per guard and no stray caffeinate from tests. One short caffeinate may exist for up to 90 s after a restart.

Out of scope: with the lid closed on battery macOS sleeps whatever assertions are held. Only AC power plus an external display, or `pmset disablesleep` (admin), prevents it. Moe could warn about this in a later card.
