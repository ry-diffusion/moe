# The panes of stage 6c in the Rune app: what has parity, what stays off, and the differences still open

Status: accepted
Date: 2026-12-25
Card: MOE-1221

## Context

Stage 6 of docs/research/rune-migration-plan.md (ADR 0135) is the panes beside a conversation. ADR 0166 has the commands and says that the page of the browser stays with the client. MOE-1220 made the frame every pane is in, and its own panes. This card has the chat beside, the browser, the manager, Design, the plugins and the artifacts (N8, N9, N11, N12, N13, Q12 and G1 of docs/research/moe-actions-map.md). The consequences review asked for a parity table, for a question before a process ends or a worktree is removed, and for what works only on the computer of Moe to stay in sight, off and explained. Two limits were found on the way: the daemon forwards ports only in debug builds until the security review of card #607, and the `ImageRef` of a message has no room for the data of a design.

## Decision

1. Parity, pane by pane. "Tested" means: behaviour without a window over a made-up Host, the action over the real Host in memory, and the rules of a screen (ADR 0158) in the normal and the smallest window, with loading, empty, error and no connection. Without connection the browser and the artifact stay as they were: a page, the servers found and what the conversation brought do not need the Host. Nobody has compared the feel with the current app on the Mac yet, so no pane has its parity approved.

| Pane of the current app | Operations | In the Rune app | Owner | State |
|---|---|---|---|---|
| Chat beside | N8 | a pane, with its own box | MOE-1221 | tested |
| Browser: open, back, forward, reload, pick an element | N9 | a pane; the page is the web view of the current app (`moe-web`) on macOS and Windows, and the browser of the system on Linux | MOE-1221 | tested with a made-up page; the real one not seen on screen |
| Local server | N13 | on the computer of Moe, a notice with "Open" (one press) and a list in the browser (two); from another one it is in sight, off and explained | MOE-1221 | tested with a real server in a terminal of a real Host; the tunnel waits for card #607 |
| Manager: measure, end a process, stop a session, remove a worktree | N11 | a pane that floats at first; the last three ask first and tell the result | MOE-1221 | tested |
| Design: see, compare, comment, reply, resolve, take to the message | N12, Q12 | a pane, and a large frame over the window; also from a card of the board and from a design in the conversation | MOE-1221 | tested; see item 2 |
| Plugins: buttons, notices, screens, the band of an agent | G1 | a pane, a menu on a line of its own under the box and notices over it; a failure is told | MOE-1221 | tested |
| Artifact, with the menus of the others and of the versions | C11 | a pane, in place of the dialog | MOE-1221 | tested |

2. Differences still open, to be closed before the Rune app becomes the default:
   - A frame taken to a message goes as an attached picture and a line that names the document, the frame and the layer. The current app shows it as a design chip. This needs an optional field in the protocol.
   - The tunnel to a local server of another computer: a card of its own after card #607.
   - The manager does not show the folder of a worktree. The current app opens it with one press; `WorktreeInfo` does not say where it is. This needs an optional field in the protocol.
   - No event says that a server ended: its line stays in the list of the browser until the window opens again, and its page then says that it did not open.
   - Cards MOE-744 (states of FigCraft, the file in the worktree of a card) and MOE-819 (the web interface in one click) did not start. What MOE-744 changes in the Host reaches this pane as the reason of a refusal; its buttons are to be added here too.
3. Differences that are accepted: the numbers and buttons of the plugins have a line of their own under the box, because the row of the current app has no room for them in the smallest window; the large frame grows by buttons, not by the wheel; there is no "Open in FigCraft", because the protocol does not give the path; the band of an agent shows its words and buttons, without its colours and drawings; a read that was refused waits for "try again" instead of asking every five seconds.
4. The panes ask the Host only for what is on screen. Plugins are asked for again every two seconds only while one draws something; else when the agent starts or stops, or the pane opens.
5. What needs the computer of Moe (plugins, the prototype of a design, local servers) stays in its place, off, with the reason.
6. The local channel (ADR 0139) tells the user's own app which ports the processes of this Moe listen on. This amends item 5 of ADR 0080, where nothing was looked for without `--forward-ports`. The processes are the holders of the sessions of this store, its terminal tabs and what is under them, never those of another Moe. Only `PortDetected` goes out: `ForwardPort` and the stream of a port are refused there as before, and a paired device is told nothing. They are looked for every three seconds, on a thread of their own, only while a window is connected. A port is told after two readings in a row, so the listeners of a test that an agent runs do not become notices.
7. The GPUI app stays the default and loses no pane. Removal is stage 10.

## Options considered

A web view run by the Host: ruled out in ADR 0166. Sending `forward_port` from a paired device now: the daemon refuses it in release builds, and the client has no stream to bring the page. A new optional field in `ImageRef` in this card: it changes the protocol for one chip, and the agent already understands the words. Keeping the artifact in a dialog: it hides the conversation it is about, and the orchestrator asked for the pane.

Telling the current app too: it has no screen for it and is to be removed. Turning `Ports::new` on for the local channel: it would also allow and forward, which waits for card #607.

## Consequences

Every operation of the current panes of this card can be done in the Rune app on the computer of Moe. `normalize_url` moved to moe-core and the arithmetic of a large frame too, so both apps share them. `moe-rune-app` depends on `moe-web` on macOS and Windows. The real web view inside Rune's window, the feel of the panes and VoiceOver are still to be checked on the Mac.
