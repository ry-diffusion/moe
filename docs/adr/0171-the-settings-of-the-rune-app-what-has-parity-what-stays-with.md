# The settings of the Rune app: what has parity, what stays with others, and what the window never keeps

Status: accepted
Date: 2026-12-25
Card: MOE-1106

## Context

Stage 7 of docs/research/rune-migration-plan.md (ADR 0135) was split in three: the protocol (MOE-1224, ADR 0168), the group chat and creating an app (MOE-1225), and the pages of the settings, which are this card: J1 to J10, X1 to X8, F6, F7, F11, G2 and G3 of docs/research/moe-actions-map.md, the board on GitHub, and two items MOE-1103 left in the machine menu of the box. The consequences review asked for every page and action of the current app to be listed and marked before this is called done, with the current app as the default until the user approves the parity.

## Decision

1. Parity, page by page. "Tested" means: the controls of each page pressed in a window without a screen, with the command that reached the made-up Host compared, the reads and one write of each kind over the real Host and the real daemon in memory, and the rules of a screen in the normal and the smallest window. Nobody has used it on the Mac yet, so no page has its parity approved.

| Page of the current app | Operations | In the Rune app | State |
|---|---|---|---|
| Opening the settings, the search in them | J1 | the gear in the foot of the sidebar, Cmd+comma, the search | tested |
| Geral: appearance, chat style, language, group column, keep awake, notifications, progress | J2, J3 | the same page | tested; see 2 |
| Trabalho: reasoning, tasks line, orchestrator, archiving | J4, J10 | the same page, with the interval of the notices, which had no screen | tested; see 2 |
| Agentes: engine and model of each role, limit, signature, accounts | J5 | the same page | tested |
| Bots | J6 | the same page | tested |
| Regras | J7 | the same page; a file somebody else changed is told before it is written over | tested |
| Plugins: list, on and off, folder, new one | G2, G3 | the same page; a new one is made at once instead of a command to copy | tested |
| Remote: access, pairing, devices, scope | X1, X2 | the same page, and the devices button of the sidebar | tested |
| Terminal only: revoke all, history, web addresses | X3, X4, X5 | the same page | tested |
| Conexões: notices on the phone | X6 | the same page | tested |
| Conexões: another Moe (development builds) | X7 | save, test and forget a connection; see 3 | tested |
| Conexões: board on GitHub | page of the current app | each project opens the dialog its own menu opens | tested |
| Máquinas: add, change, test, remove, places per project | F11 | the same page, and "Adicionar máquina…" in the machine menu of the box | tested |
| Máquinas: what runs on each machine now, and what waits for it | F11 | the same lines on each machine, read again every 2 s while the page is open | tested; see 8 |
| No screen before: heavy tasks, checks, cores, workers of each machine | F6, F7 | the page Máquinas | tested |
| Terminal only: preparing a machine | X8 | "Preparar" shows the commands and what is done; none is run | tested |
| Permissões | J8 | the same page | tested |
| Avançado | J9 | the same page | tested |

2. Four settings are read and saved but change nothing in the Rune window yet, because what they are about is not drawn there: the Antigravity chat style, the group column, the long tasks line and the progress in the title bar. They go on ruling the current app. Appearance, language and "keep the reasoning open" do change the Rune window, only when it is connected to the Moe of its own computer. "Animado / Discreto" has no setting in the protocol, so it has no line.
3. The current app also shows the sessions of the other Moe inside the page, in development builds. The Rune app shows another Moe in its whole window instead, chosen in the machine menu of the box, which now leads to the page Conexões. A connection saved in the page does not join that menu yet: its token never comes back from the Host.
4. What must not stay in the window: a typed token or address of notices leaves the field when it is sent, refused or not, and when the page closes; a pairing code is kept only until it is used, over, given up, or its page is left, and then the Host is told.
5. Every change is a gesture: opening a page only reads, and nothing is sent again when the connection comes back. Turning the access off, revoking a device or all, and removing an account, a machine, a connection or a bot ask first.
6. On a connection to another computer everything is in its place, off, with the reason said once at the top.
7. The current app stays the default and loses no page.
8. The tasks of a machine are a new field, `tasks`, in each line of the answer to `list_machine_workers`: the name with the code of its card, and whether it waits. It is additive: an older Host does not send it and the page shows none. The arguments of a task are not told. Both apps take the order and the words from one function in moe-core.

## Options considered

Hiding the four settings of item 2 until the window draws them: a page of the current app would lose lines and the person would go back to it to change them. Drawing a saved connection's sessions inside the page: a second, smaller client in the same window. Asking before a permission rule is removed: it is one line, seen on the page, and the engine asks again without it.

## Consequences

The Rune app can be configured without the current one. Whoever draws the group column, the tasks line, the title bar's progress or the other chat style reads `Model::preferences()`. To connect to a saved Moe from the menu, a decision about who holds the token is needed, after the security review of ADR 0049. How it feels, VoiceOver, the system's question when remote access is turned on and a real phone pairing are still to be checked on the Mac.
