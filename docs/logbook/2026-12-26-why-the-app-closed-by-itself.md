# Why the app closed by itself

Card MOE-1286. Follows [The app closed by itself in the night](2026-12-26-the-app-closed-by-itself.md), where the cause was not found. What [ADR 0186](../adr/0186-the-app-says-that-it-fell-keeps-why-and-opens-again.md) keeps since then gave it.

## What happened

- 17:01:02: v2026.12.229.0 ends with `SIGABRT` after 2 h 13 min open.
- 17:01:03: it opens again by itself, and the agents go on.

## Evidence

- `stderr.log`: `mach_msg failed with 268451845 (10004005)`, which is `MACH_RCV_INTERRUPTED`.
- The stack in `fall-1798315262.txt`: `wasmtime::runtime::vm::sys::unix::machports::handler_thread`, then `abort`.
- wasmtime, which runs the plugins, waits for the exceptions of macOS on a thread of its own, and takes an interrupted wait for fatal. A signal that has a handler interrupts it. The terminal (`alacritty_terminal`) installs one for `SIGCHLD`, and children of the app end all the time.
- A test that sends `SIGCHLD` to each thread of the process ended it with the same line, before the fix.

## Not known

Whether the fall of 01:02 was this one. It looks the same (the app's own `SIGABRT`, nothing in its log), but nothing was kept of it. Which signal arrived at 17:01:02 was not kept either.

## Decision

`engine_with_cache` in `moe-plugins` asks wasmtime for Unix signals, as on Linux. `fall::watch` runs before the plugins start, so a fault that is not of a plugin still reaches it.

## Learned

The first fall after the app began to keep what it prints was explained in minutes.
