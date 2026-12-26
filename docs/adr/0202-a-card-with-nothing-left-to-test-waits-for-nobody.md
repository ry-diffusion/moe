# A card with nothing left to test waits for nobody, and a test runs again only for the shared files it reads (amends ADR 0094, 0105 and 0154)

Status: accepted
Date: 2026-12-26
Card: MOE-1339

## Context

The final tests of a card took up to 40 minutes on a busy Mac, most of it in line. Three causes were Moe's own:

- An integrate whose tree was already proved (ADR 0094) runs nothing, and still waited for a slot of the machine: 8 minutes in line for 0 seconds of work (MOE-1332).
- `scripts/`, `.moe/`, `assets/` and the like were in the key of every test program (ADR 0154), so one line in `.moe/tasks.toml` made 3000 tests run again.
- The same line made the card count as a change of everything (ADR 0105).

The old interface was 29% of the test time; ADR 0201 removed it.

## Decision

1. An integrate whose merge gives the tree the card's own gate passed on, over the same base, takes no slot. If either moved, it stands in line and tests, as before.
2. A shared folder is in the key of a test program only when its sources, or those of the crates it is built from, name it by path. Naming `scripts/` names them all, for a script reads the others. The manifests, the lock, the toolchain and `.config/nextest.toml` stay in every key.
3. A change in `.moe/tasks.toml`, `.moe/memory.md`, `.github/`, `bundle.sh` or a script counts as a change of `moe-host`, whose tests read them. The scripts the gate itself is made of still mean a whole run.

## Options considered

- Fewer tests for a card, and all of them before a release: rejected, what breaks would be found days later and by somebody else.
- More slots: rejected, the Mac was already at four times its cores.

## Consequences

- A test that reads a shared folder by a path that is not written with `../` (from an environment variable, say) would not be run again. None does today; a path up from the crate that cannot be read is keyed by the whole tree.
- The first run after this forgets what had passed (the format of the memory changed).
