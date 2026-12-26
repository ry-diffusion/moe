# The app closed by itself in the night

Card MOE-1286. Decision: [ADR 0186](../adr/0186-the-app-says-that-it-fell-keeps-why-and-opens-again.md).

## Context

The app was open with the person asleep. At 01:02 it closed, and it was closed until 07:54, when the person opened it. The work of the agents stopped for those hours.

## What happened

- 01:02:11: the process ends. The system's log says `exited due to SIGABRT | sent by Moe`, after 3253 seconds open.
- 01:02:55: the system writes a crash report, which is not in the folder of the reports in the morning.
- 07:54: the person opens the app. The conversations are whole.

## Evidence

- Moe's own log has no panic, and a panic of Rust would be there.
- The computer did not restart and did not sleep.
- The day before, at 20:56, another abort did leave a report: `+[NSOpenPanel openPanel]` returned nothing.

## Ruled out

- The system closing it for lack of memory: that is another signal (`SIGKILL`).
- An update or a restart by an agent: the last one was at 00:07.

## Decision

The cause was not found, since nothing that native code printed was kept. From then on the app keeps it (ADR 0186), tells the person, and opens again by itself. The file picker is only asked for when the system can give one.

## Learned

What an app started from the Dock prints goes nowhere. Without that file, an abort of native code cannot be explained later.
