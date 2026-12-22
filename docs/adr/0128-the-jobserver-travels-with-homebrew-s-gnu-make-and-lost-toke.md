# The jobserver travels with Homebrew's GNU Make, and lost tokens are put back when the heavy queue is empty (amends ADR 0114)

Status: accepted
Date: 2026-12-22
Card: #977

## Context

The fifo jobserver of ADR 0114 was off on macOS: cargo hands it to build scripts, and the system make 3.81 stops on it. Homebrew's make 4.4.1 is installed as gmake, with a `make` in opt/make/libexec/gnubin that is not on PATH. A login shell puts /usr/bin first again. A killed cargo never returns its tokens, and Moe cancels and kills runs often, so the machine would slowly fall to one job per cargo.

## Decision

1. Wherever Moe sets CARGO_MAKEFLAGS (gates, bundle, run_task, the cargo shim) it also puts Homebrew's gnubin first on PATH. Nothing else changes PATH, so the user's own `make` stays the same.
2. Agents no longer get CARGO_MAKEFLAGS. They get MOE_JOBSERVER, and the cargo shim turns it into CARGO_MAKEFLAGS with the right PATH when it holds a heavy slot. A cargo that skips the shim keeps its fixed CARGO_BUILD_JOBS share.
3. Every 2 s, when no heavy slot is held, Moe drains the fifo and refills it to N tokens.

## Options considered

Linking make into /opt/homebrew/bin: changes the user's make in every shell. Putting gnubin on Moe's own PATH: a login shell undoes it, and it leaks into Moe's terminals. Counting tokens with FIONREAD and topping up: it answers 0 on a macOS fifo opened for reading and writing (measured), so tokens would grow without end.

## Consequences

Builds that run together share 8 tokens and one left alone takes them all; cargo ignores -j while the jobserver is on. Test threads are not covered: they keep the fixed share. Under constant load the refill waits for a moment with no heavy slot held. To turn it off: setting jobserver_tokens = 0.
