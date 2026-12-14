# Port forwards: detection by process tree, a per-device allow, and a debug-only flag (amends ADR 0049 section 6)

Status: accepted
Date: 2026-12-14
Card: #607

## Context

ADR 0049 section 6 sets the rules for port forwarding and ADR 0078 gives the multiplexer. Card #607 builds the forward itself. Details the ADRs leave open: who counts as "started by Moe", where the allow lives, what PortDetected carries, and how the feature is gated while its security review is pending.

## Decision

1. Roots are the processes Moe started: the session holders (`moe hold --key K`, found in the process table) and the shell of each `term` stream open now (#608, `term_stream::shell_pids`; the offer has no session), both through one `Roots` function (`ports::moe_started`). A listening TCP port is offered only if its owner is a root or a descendant (process table by sysinfo; sockets by platform/: /proc on Linux, lsof on macOS, asked about those pids only). 2. PortDetected gains an optional `session` field (additive). It is sent only to control devices. 3. ForwardPort is the per-device, per-port allow: the port must be offered at that moment; audited as `forward_port` with target port:N:process. The allow ends when the owning process exits, when the device is revoked or downgraded, or on UnforwardPort; each end is audited as `forward_end` and ends the open streams (reason forward_stopped). OpenStream without kind needs control and the allow, else Forbidden. 4. The daemon connects to 127.0.0.1:port and never opens a listener for it. The client half (moe_proto::forward::Forward) binds 127.0.0.1 only, preferring the remote port number, and pipes each connection through a ClientMux stream. 5. The feature is off unless the daemon runs with `--forward-ports`, and a release build refuses that flag until the security review passes.

## Options considered

Allow per connection (rejected: a reconnect would lose forwards the user set). Detection by scanning all listeners and filtering by owner (rejected: asks the OS about processes that are none of Moe's). A cargo feature instead of a flag (rejected: a runtime flag is testable in one build and the debug_assertions check keeps release builds out).

## Consequences

Easier: a new stream kind that starts processes only has to register its pid like `term` does; the offer UI (#604) uses PortDetected, ForwardPort and Forward. Harder: a listener bound only to ::1 is not reachable (the daemon connects to 127.0.0.1); detection polls once a second; process names are what the OS reports (truncated on Linux). Next: the security review, then drop the flag.
