# Copies of a project share the build folder, and each has its own crates in it (amends ADR 0133)

Status: accepted
Date: 2026-12-31
Card: MOE-1310

## Context

All copies of Moe build in one folder, so the libraries of others are built once. Cargo names a crate of a workspace by its path inside of it, so two copies gave the same name to the same crate; the second was told that all was built, and ran the program of the first. It was repeated with two crates of a few lines. A folder for each copy costs about 4 GB and ten minutes each. The same folder is the one that fills the disk, and the sweep of ADR 0133 left it out because it has the person's own builds.

## Decision

1. scripts/cargo-task.sh gives the crates of a copy (a git worktree with no cargo configuration of its own) a number made from its path, as the codegen-units of each: it is part of the name cargo gives them and changes nothing they do. 2. With the disk almost full, a project with prune_own_units = true also has old builds of its own crates removed from its shared build folder, by the rules of ADR 0133: the newest of each kind, what is under an hour old and what those depend on stay, under cargo's lock. Libraries of others are never removed. It is on for Moe.

## Options considered

A build folder for each copy: safe, slow and large. Marking the sources as new before each build: works only while everybody remembers. Another RUSTFLAGS for each copy: the libraries of others would be built again too. Sweeping the shared folder every hour: the checkout of the person would build again for nothing.

## Consequences

The first build of a copy compiles only Moe's crates. More parts in a crate may make slightly slower programs in the copies (not measured); what is published is built elsewhere. A cargo called by hand with --manifest-path, outside of the tasks, still has the old problem. After a sweep the next build of a copy whose crates went compiles them again.
