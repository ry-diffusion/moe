# 0186. The app says that it fell, keeps why, and opens again

Status: accepted (2026-12-26). Card MOE-1286.

## Context

The app aborted at 01:02 with the person asleep and agents at work. The log had nothing, since a panic would be there and native code prints its reason to stderr, which from the Dock goes nowhere. The system's report was gone hours later. Nothing opened the app again, so the agents stopped after two idle hours and the night was lost.

## Decision

On macOS, in the owner of the store (`moe-app`, `fall.rs`):

- What is printed goes to `stderr.log` in the logs folder when no terminal reads it.
- Each run leaves `open.mark` while it is open, and a quit takes it away. A fatal signal writes its number and the addresses of the stack to `fell.mark`, a file that is already open, and then takes its usual course: the system still writes its report.
- The next run keeps both as `fall-<time>.txt`, copies the system's report beside it, and says in the window that the app closed by itself, and when, until the person closes the notice.
- A small shell waits for the process to end. After a fall, and only if the app had been open for two minutes, it opens the app again. A quit, a restart, a kill and a power cut open nothing.

## Options

- `launchd` with `KeepAlive`: it would also open what the person closed by force, and the app would no longer be started by the Finder.
- A crash reporting library and a server: the report has paths and words of the person.

## Consequences

An app that falls comes back in seconds and the agents go on. One that falls within two minutes stays closed. The addresses need the build of that version to become lines of the source; the version, the commit and the place in memory are in the first line.
