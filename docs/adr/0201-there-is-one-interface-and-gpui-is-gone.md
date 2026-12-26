# There is one interface, and GPUI is gone (ends ADR 0048, 0099 and the second half of 0177)

Status: accepted
Date: 2026-12-26
Card: MOE-1109

## Context

Since ADR 0177 the interface made with Rune is the app, and the one made with GPUI stayed beside it, to go back to. Nobody went back. It was 66 thousand lines in four crates, a second UI library to compile, and 29% of the time of the final tests (883 of 3180 seconds on 2026-12-26).

## Decision

1. `moe`, `moe-ui`, `moe-snapshot` and `moe-web-app` are removed, with GPUI. They stay in the history.
2. The bundle has one program. `--classic` and `Moe-classic` do not exist any more. The word `rune` is still taken by `bundle.sh`, and changes nothing.
3. `snapshot_ui` draws the scenes of the new interface, by name, with `moe-rune-fixture`. The mode that copied the state of the open window is gone.
4. The check for the browser compiles `moe-rune-web`, the page that is served, and not the one it replaced.

## Options considered

- Keeping it compiled but out of the tests: rejected, code that nothing checks breaks in silence, and each change to the core had to be made twice.

## Consequences

- Going back to the old interface means building an old commit. The database only gets additions, but an old build is not tested with what new ones write.
- Tests that only the old interface had are gone with it. What they checked of the Host has its own tests in `moe-host`.
