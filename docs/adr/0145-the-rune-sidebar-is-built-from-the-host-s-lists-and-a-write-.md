# The Rune sidebar is built from the Host's lists, and a write is a layer over what the Host confirmed

Status: accepted
Date: 2026-12-24
Card: MOE-1101

## Context

Stage 2 of the Rune app (ADR 0135) needs its sidebar: projects, groups and sessions, search, filters, and the first commands that change something. Three later cards edit the same view and send commands of their own. ADR 0138 says a command that changes something is never sent twice by itself, and ADR 0141 gives every refusal a reason. The client had the sessions but not where a list puts each one: whether it works on a card, is archived, waits for the person, or is a chat about no project.

## Decision

1. Place. `SessionInfo.place` is an optional field of the protocol: role, card, project, archived, waiting, in_chats. The Host fills it from the rules the current app uses, and a change in it is a `SessionUpserted`. It is additive: a client from before ignores it, and without it a session goes under its folder.

2. Rows. `tree.rs` turns the lists, the filter and what is folded into a flat list of plain rows; the view draws one row at a time, only those on screen, and a row is built again only when something in it changes. Order is the Host's. A session is under the project of its card, else the innermost listed project its folder is in. The board's workers of a project are one row until it is opened.

3. Folding. A project with a conversation starts open; one with none, or only finished work of the board, starts closed. What the person did wins and is kept by the Host: `SidebarLayout.closed` is a new optional list beside `opened`. The current app keeps its own list of folded projects and does not read this one. From another computer, or with no connection, folding is only of that window, because the layout is saved only by the Host's own computer.

4. Order. A move names what the row goes before; an empty `before` in `MoveSession` is the end. A project moved among those nobody ordered first writes down the order they show in (`LayoutOp::apply_among`), so it lands where it was dropped. Drag, `Alt+Up` and `Alt+Down`, and the menu send the same command.

5. Writes. One path (`writes.rs`): a command that left is kept as a layer over the lists the Host confirmed, so the change shows at once and a refusal takes it back by dropping the layer. Live events go to the confirmed lists, under it. After 10 s without an answer the screen says so. If the link falls first, the change is taken back, the lists are read again and the notice asks the person to check; it is never sent again by itself. With no link, nothing leaves. A move that was done says so for 8 s with "Undo", which is another command; a refusal stays until it is closed. A new write is an arm in `what`, `apply`, `undo` and `row`, and its two messages.

6. Search. One field: sessions by name, then projects, then actions, then the words of conversations from the Host, asked 0.2 s after the last key. When only the project's name matches, the project comes first. An answer to other words is dropped. What cannot be done now is last, with its reason; menus leave it out.

7. "Finished" is known only by this window: a session that stopped working while the window was open and was not opened since, or whose card is done.

Parity with the current app, screen by screen. Every card of the Rune app updates its part in an ADR of its own.

Sidebar, done here: S1 tree with groups, names, codes and cards; S2 open; S3 summary on hover and in the conversation's menu; S13 search; S14 archived; S30 fold and reorder, by mouse and keyboard; S31 back, forward, hide; S32 tabs; M6 help; M7 search of commands always visible.
Sidebar, #1151: S4 to S12, S16, S17 (S6 is of stage 3). Sidebar, #1152: S18 to S25, S28, S29 and notices.
Sidebar, not started: S15 (stage 4), S26 and S27 (stage 5), the project's icon, the time of the last activity in a row, and the usage limits.
Conversation: read, load its start, card codes, go to the end, reload. The rest of C1 to C13 is stage 3.
Board, terminal, usage, settings: not started, in the stages of `docs/research/moe-actions-map.md`.

## Options considered

- Let the client work out role, archive and waiting from other commands: it would need several reads per session and a second copy of the Host's rules.
- Change the lists in place and keep a copy to go back to: an event that arrives in between is lost or undone with the copy.
- Send again after reconnecting: the first one may have been done, and a move done twice is another order.
- Keep folded projects in a file of the new app: the interface may not touch the disk (its boundary test), and two windows would disagree.
- Ask the Host for the search of names too: it answers only the words of conversations, and names are already here, so they show with no wait.

## Consequences

The cards that follow add writes and rows without touching the frame: `view/mod.rs` (frame and notices), `view/sidebar.rs`, `view/conversation.rs`.

Measured without a window on the Linux machine, in a debug build, with 500 sessions in 20 projects: half of the frames of a scroll take 0.9 ms or less, 99% 2.5 ms or less, the worst 3.1 ms; a still list, and a change to a session out of sight, draw no row.

Known limits. The protocol has no event for a session that was deleted, nor for a change to the projects or the order, so another window shows it when the lists are read again. A project folded in one app is not folded in the other. The search shows 20 sessions by name; more words find the rest. `moe-rune` stays out of the default build until stage 8.
