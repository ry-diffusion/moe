# Project-crate cleanup and worker disk reservation, both off by default, on top of the existing sweep (amends ADR 0072, 0114)

Status: accepted
Date: 2026-12-23
Card: #1087

## Context

Velvet measured 93.9 GiB of real blocks in 6 targets, about 38 GiB of it its own executables and test binaries, many old, and a disk under 5 GiB stopped 3 workers. Compared with what Moe already had:

- Unit prune (ADR 0072, 0096, 0130): keeps the 3 newest hashes per package and what recent units depend on, after 2 days (0 when urgent), in needs_you worktrees and idle integrate targets. It does not tell the project's crates from dependencies, so old project binaries survive.
- Gate disk wait (ADR 0088, 0131): reserves disk for gates only. Worker cargo and run_task builds take a machine slot whatever the disk holds.
- Target sweep (ADR 0056, 0065): removes whole targets of finished or parked cards. It checked only .cargo-lock and did not hold it while deleting.
- Worktree clone (ADR 0013, card #978): copies the integrate target, else the checkout's target/. With a shared build.build-dir the checkout's target/ holds only finished programs.

## Decision

1. With prune_own_units = true in .moe/worktree.toml (default false), the sweep also removes old builds of the workspace crates named by cargo metadata: per crate and kind of unit it keeps the newest, what is under 1 h old, and what those depend on. It skips a target with any unit compiled in the last 10 minutes, a live process or a held lock. It runs only where the unit prune may already run (ADR 0096).
2. The three cargo locks (.cargo-lock, .cargo-build-lock, .cargo-artifact-lock) are checked, and held while files are removed, by every unit prune.
3. With task_disk_gb = N (default unset), a worker's heavy cargo task on this machine takes a slot only while min_free_gb plus N for each running heavy task and for itself is free. Remote runs reserve nothing. Gates keep ADR 0088.
4. A new worktree is warmed from the integrate target when it holds a build; else from the project's configured build-dir when it differs from target/ and holds a unit of one of the project's own crates; else from target/. (Council on the card: the integrate target has the wasm32 and Linux units the gates need.)
5. Freed space is measured on physical extents (F_LOG2PHYS_EXT), so blocks shared with a clone do not count.

## Options considered

Cleaning before every gate or integrate: needs ADR 0096 and 0072 changed; left to the user. One global target: cargo locks per profile, so parallel workers would wait for each other. Cleaning the shared ~/.cargo/shared-build in Moe: it holds the user's checkout intermediates, which ADR 0072 keeps out of the prune. Picking the warm source by newest mtime: a newer checkout target would lose the integrate target's wasm32 and Linux units.

## Consequences

A removed old build of a project crate is compiled again if something goes back to it. A worker waiting for reserved disk is at the head of the machine queue and holds back the workers behind it, other projects' too; gates have higher priority and pass. Until a project's first integrate, a shared build-dir as warm source carries other projects' units and has no wasm32 or Linux units unless they were built there. Showing per-target real space in the app is left to its own card: here it is only logged and measured by an ignored test.
