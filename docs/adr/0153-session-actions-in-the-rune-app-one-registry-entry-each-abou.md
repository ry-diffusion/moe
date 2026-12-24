# Session actions in the Rune app: one registry entry each, about the menu's session, the selection or the open one

Status: accepted
Date: 2026-12-24
Card: MOE-1151

## Context

Stage 2c of the Rune app brings what is done to a session: start, rename, fork, copy as Markdown, archive, delete, make orchestrator, stop, select several, open the folder. The commands exist (ADR 0141), the write layer exists (ADR 0145), and the look is the one of the current app (ADR 0149). Open points: what an action is about when it can be asked for from a row, the bar, a selection, the search or a shortcut; what is said when a write cannot be undone; and that Archive turns over what it finds, so applying it twice would undo it.

## Decision

1. Each action is one entry of `actions.rs`. The menu of a row and the "⋯" of the open conversation are drawn from the same entries. An action is about the session of the menu it is in, or else the selection, or else the open conversation (`session::subject`).
2. A missing need either hides the entry from the menus (it does not fit what is on screen) or shows it dimmed with the reason (`Need::shown`): what only the Host's own computer can do, and a new conversation while another is starting. The search always has all of them with the reason.
3. Only delete, and an orchestrator that takes the place of another, ask first, and the question says what is lost. Archive and rename offer Undo instead. Copy, delete, make orchestrator and stop say that they were done, without Undo. Their notice does not take the place of one that has Undo, which goes only when it runs out, when something newer can be undone, or when its sessions were deleted.
4. `writes::apply` gives the same result done once or twice, because the Host may tell of the change before it answers. For Archive the direction is taken when the command leaves and kept with it.
5. A lost answer is never sent again. Copying and opening a folder leave no trace, so they say that nothing was sent; the others ask the person to check the list, which is read again.
6. A session started or forked from here opens by itself, and is shown in the list when it comes.
7. The last program a folder was opened in is kept only while the window is open: this crate does not touch the disk.

## Options considered

A menu of its own for the row: the two would drift apart. Asking before archiving: one more click for something that has Undo. A command that says which way to archive: better, but a change of protocol for all clients; left for when it is needed. Hiding what a remote connection cannot do: the person would not know why it is missing.

## Consequences

Differences from the current app that stay: right-click acts on that session without opening it (only rename opens it); delete asks first; "Select" and "Stop the agent" are in the menus; "Open in" is a button at the end of the bar instead of a submenu, and lists Zed, Visual Studio Code and Cursor even when they are not installed (the protocol does not say which are; a missing one is refused with the reason); reload and summary are in the same "⋯". Not there yet: Migrate, View and Keep awake (later stages), and the other entries of the "+" (MOE-1152). Undo of Archive is wrong when somebody else changes all the same sessions in the few seconds the notice is there.
