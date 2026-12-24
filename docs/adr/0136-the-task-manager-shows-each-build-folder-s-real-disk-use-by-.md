# The Task Manager shows each build folder's real disk use by physical blocks, on demand (amends ADR 0027)

Status: accepted
Date: 2026-12-24
Card: #1095

## Context

ADR 0027 showed apparent sizes because no cheap exact measure existed. Card #1087 added one by physical extents (ADR 0133 item 5) and left showing it in the app to its own card. Apparent size counts a cloned block once per file, so a cloned target looks far bigger than what deleting it gives back.

## Decision

The Task Manager lists the build folders of the listed projects (checkout target/, integrate target, worktree targets, a separate cargo build-dir) with two numbers: what each occupies (its blocks counted once, shared ones included) and what deleting it frees (blocks no other listed folder holds). It measures on the "Measure" button, in the background, and keeps each folder's extents in memory until its file count, total length or newest modification time changes. The apparent sizes of ADR 0027 elsewhere in the pane stay, labelled as apparent.

## Options considered

Calling freed_bytes once per folder: reads every extent once per folder. Invalidating by the folder's own mtime: a write deep inside does not change it. Measuring on every open of the pane: opens every file of tens of GiB unasked.

## Consequences

A block shared with a folder outside the list (another project not listed, a copy made by hand) is counted as freed. Checking the stamp still walks and stats every file. Outside macOS only hard links are seen as shared. The browser client does not draw the section.
