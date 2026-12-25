# The four settings the Rune app only saved are drawn there, completing the table of ADR 0171

Status: accepted
Date: 2026-12-25
Card: MOE-1231

## Context

ADR 0171 item 2 lists four settings that the Rune app read and saved without any effect on its window: the Antigravity chat style, the group column, the full tasks line and the progress in the title bar. It also records that "Animado / Discreto" has no setting in the protocol. Card MOE-1231 draws the four before stage 8 (MOE-1107). This ADR completes the table of ADR 0171; it does not change its other lines.

## Decision

1. Each of the four changes the Rune window as soon as it is written, only when the window is connected to the Moe of its own computer (ADR 0171 item 2). Each is drawn behind its own preference key, so one can be reverted without touching the others. No command or field of the protocol changes.

| Setting | Key | In the Rune app | State |
|---|---|---|---|
| Group column | group_column | the column at the left of the sidebar: all, pinned, each group, the dot of what runs or waits; it narrows the list of this window only | tested; see 3 |
| Tasks line | tasks_full | under the box, the run that goes on or waits and the other queues, cut with an ellipsis; folder, branch and machine beside it are only their signs, as with a pane open | tested; see 3 |
| Progress in the title bar | progress_in_header | a chip for one notice with progress and no buttons, a count for several, their list under it with dismiss | tested; see 2 and 3 |
| Chat style | chat_style | the conversation and its box take the measures, letters and greys of the proposal; the bar, the sidebar and the panes keep theirs | tested; see 3 and 4 |

2. No event of the protocol tells of a new notice. The window reads the list when it connects, again after anything else the Host says, and every 3 s only while a progress is shown, so a still window never wakes for it. A progress posted while the Host says nothing else waits for the next event. It shows what `list_notices` answers. The list of notices opened from the menu is read apart and keeps its own wait.
3. What the two apps share was moved to moe-core (the group filter and its dot, the words of the tasks line, the name of a notice's owner) and the current app uses it from there, unchanged. The measures are copied into moe-kit and compared with the current app's source by test (ADR 0149).
4. The light theme of the Antigravity style uses the numbers the current app has. They were never measured against a reference (ADR 0111) and stay unverified here.
5. "Animado / Discreto" is not added. The current app has no such setting: it appears only in item 7 of docs/research/rune-migration-plan.md and in the motion feel of moe-kit. Nothing of the current app depends on it, so there is nothing to carry over and no protocol field.

## Options considered

An event for notices: a protocol change for one chip, and the card keeps the protocol untouched. Reading the notices on a fixed timer: a window with nothing going on would wake every 3 s. Applying the Antigravity style to the whole window: the current app applies it to the chat.

## Consequences

The Rune app no longer has a setting that does nothing. Nobody has used the four on the Mac yet, so none has its parity approved. If progress has to appear the moment it is posted in a quiet window, the protocol needs an event for notices.
