# The terminal, the changes, the tasks and the activity of the Rune app: what has parity, and where they differ from the current app

Status: accepted
Date: 2026-12-25
Card: MOE-1220

## Context

Stage 6 of docs/research/rune-migration-plan.md (ADR 0135) is the panes beside a conversation. It was split: this card has the frame of the panes and the terminal, the changes, the tasks and the activity (N1 to N7, N10, F8 and F9 of docs/research/moe-actions-map.md), and MOE-1221 has the side chat, the browser, the manager, Design and the plugins. The commands are the ones of MOE-1105 (ADR 0166). The consequences review asked for the parity table before the merge and for the current app to stay the default.

## Decision

1. Parity, operation by operation. "Tested" means: behaviour without a window, every action over the real Host in memory (with a real shell and a real repository), and the rules of a screen (ADR 0158) in the normal and the smallest window, in both themes, for each pane with content, waiting, failed, empty, and without connection before and after it was read. Nobody has compared the feel with the current app on the Mac yet, so no pane has its parity approved.

| Operation of the current app | Map | In the Rune app | Owner | State |
|---|---|---|---|---|
| Open, move, split, float, hide and close a pane | N1 | the menu of panes in the head of the conversation; the menu and the x of the pane; the line between two panes | MOE-1220 | tested |
| Type, paste, select and copy in the terminal | N2 | the pane "Terminal" | MOE-1220 | tested |
| Open, close and switch the tabs of the terminal | N3 | the strip of tabs, "+" and x; the current app only switches; closing a shell that still lives asks first | MOE-1220 | tested |
| See, stage, commit, push, open the pull request | N4 | the pane "Mudanças"; a commit to a base branch asks first | MOE-1220 | tested |
| Comment lines and send the review | N5 | a line of the open diff | MOE-1220 | tested |
| Blast radius: see it, turn it on, ask the agent for an audit | N6 | a box in the pane of the changes; turning it on is only for the computer of Moe | MOE-1220 | tested |
| Activity: where it runs, context, connectors, artifacts, files, subagents | N7 | the pane "Atividade" | MOE-1220 | tested |
| Tasks of the conversation, their log, cancel, open in a tab | N10 | the pane "Tarefas", the chip under the box and the card of the run | MOE-1220 | tested |
| Run a task of the project | F8 | the pane "Tarefas"; a task that needs a yes asks first | MOE-1220 | tested |
| See and change the file of the tasks | F9 | "Editar" in the same pane, only on the computer of Moe | MOE-1220 | tested |
| Side chat, browser, manager, Design, plugins | N8, N9, N11 to N13, G1, Q12 | in the same frame | MOE-1221 | in its own card |

2. The differences are on purpose:
- The activity is a pane like the others and starts closed.
- Where the panes are is kept for each conversation until the window closes.
- A pane that floats goes back through its menu, not through a button of its own.
- With no room for the conversation and the panes, only the one in use shows.
- With a pane open beside it, the folder and the branch under the box are only icons, and their words are in the help.
- The card of a run opens the task in a tab of the terminal. The end of its log can still be read in the pane of the tasks, also after it ended.
- The connectors are listed once the agent says which it has; the current app lists the names of the plugins before.
- A press on an artifact goes to it in the conversation.
- The button says "Abrir PR" for GitHub and for GitLab.

3. The terminal is a screen at a time: the app asks the Host for the visible rows, with one question on its way, and a row that did not change is not made again. So a long output costs what one screen costs. As in the current app, the lines that scrolled away are not shown. What is typed while there is no connection is thrown away: kept, a command would run later, when nobody looks.
4. The digest of a conversation has the connectors and the last version of each artifact, as an addition to protocol v1. The keys a terminal sends are in moe-core, moved, not copied.
5. The file of the tasks has other writers (agents, editors). It is read again when the pane comes back, when it is opened to be changed and every few seconds in sight. If it changed while the person wrote, the pane says so and offers the new one; saving then replaces it, as in the rules of the project (ADR 0169). What was written and not saved is kept for each project.
6. The GPUI app stays the default and loses no pane. Removal is stage 10.

## Options considered

The log of a run in a dialog, as MOE-1194 left it: it shows only the end and does not go on. The blast radius in a pane of its own, as today: it is about the changes, and the list of panes gets longer. Sending the whole history of the terminal: the commands of ADR 0166 give the visible screen, and a long output would fill the connection.

## Consequences

A conversation can be followed, reviewed and committed without leaving the Rune app. Scrolling back in the terminal would need a new command of the Host. The feel of typing in the terminal, of dragging the panes and VoiceOver are still to be checked on the Mac. MOE-1221 records the parity of its own panes.
