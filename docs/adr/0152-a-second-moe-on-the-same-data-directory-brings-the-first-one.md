# A second Moe on the same data directory brings the first one forward and exits, and the binary refuses arguments it does not know (amends ADR 0062 item 2)

Status: accepted
Date: 2026-12-24
Card: MOE-1181

## Context

ADR 0062 item 2 made the desktop refuse to start only when a daemon holds moe.owner; with another desktop holding it, it started as before. On 2026-12-24 someone ran the app's binary with `--help`. The binary did not know the argument and opened a whole second app on the same moe.db: it took moe.sock (the first app lost its MCP), ran the gates of the cards in validating again and started a second Autopilot. The lock existed and was held; the desktop only logged a warning. A restart is the legitimate case of two apps at once: the relauncher opens the new one about 1 s after the old one asked to quit, and the old one may still be ending.

## Decision

1. The desktop opens only when it holds moe.owner, the lock of ADR 0062 (exclusive, dropped by the kernel when the process ends). There is no second lock. It is taken before the database, the Host and moe.sock.
2. When another desktop holds it, the new one waits up to 10 s, which covers a restart. If the lock is still held, it brings the holder's app to the front and exits with success, having opened neither moe.db nor moe.sock.
3. The holder is found by the pid written in moe.owner. When that process does not exist, or its executable is not Moe, nothing is activated: the log says so and the new one exits. Activating is macOS only; on Linux and Windows the new one only exits. Everywhere it logs why and says so on stderr.
4. When a daemon holds it, the desktop refuses at once with an error, as before.
5. When the lock file cannot be opened or locked for another reason (an I/O error), the desktop starts as before with a warning: a disk or file system problem must not lock the person out.
6. Arguments are read before all of this. The subcommands stay as they were (mcp, acp, hold, bench, warm-plugins, cargo-shim, tool-shim, task-run, task-attach, task-guard) and do not take the lock. --version, -V, --help and -h answer on the terminal. No argument, or the -psn_ argument older macOS versions pass to an app opened from the Finder, opens the app. Anything else prints an error and exits with a failure, without a window. A new subcommand or flag must be added to this list.

## Options considered

A new lock file for the desktop only: moe.owner already is that lock, and the daemon and the local channel (ADR 0139) rely on it; rejected. A pid file: a crash leaves it behind; rejected. Refuse at once without waiting: breaks the restart; rejected. A marker argument on the relaunch so that only a restart waits: a second path to keep right, for a wait only a forced second open sees; rejected for now. Ask the first app over moe.sock to show its window: the second must not touch the socket; rejected. Run `open` on the holder's bundle: if LaunchServices does not match the running process it starts another Moe, which would do the same again; rejected.

## Consequences

Easier: one process per data directory, for desktop and daemon alike; a mistyped argument cannot open an app. Harder: a forced second open (`open -n`, or the binary run by hand) takes up to 10 s to answer; a holder that hangs keeps the new one out until it is ended; two desktops on one computer need two data directories. macOS decides whether an app may bring another one forward and can refuse; the log then says so. Rollback: start anyway when a desktop holds the lock, as before.
