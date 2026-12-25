# The sheets of the board in the Rune app: one per subject, and what has parity

Status: accepted
Date: 2026-12-25
Card: MOE-1219

## Context

ADR 0167 left the second half of stage 5 (docs/research/rune-migration-plan.md) to this card: the settings in the header of the board, the Decisions tab and the pull requests that are watched. The current app keeps them in the header's menus and in Settings. The brief asks for one sheet per subject, no submenu, at most two clicks, and a parity table with one row per operation of docs/research/moe-actions-map.md. It also says to report any command the protocol lacks.

## Decision

1. Six sheets open from the header of the board, each an action of the registry: Fila, Equipe, Autopilot, Regras, Branch base and Vigiar PR. The decisions are a page beside the cards, not a sheet, because they are read, not set. Moving all the sessions of a project is in the ⋯ of the project, where the rest of what is done to a project is.
2. Parity, operation by operation. "Tested" means what it means in ADR 0167: behaviour without a window, the operation over the real Host in memory, and the rules of a screen in the normal and the smallest window, in both themes. Nobody has compared the feel on the Mac yet, so no row is approved, and the GPUI app stays the default for all of them.

| Operation | In the Rune app | From another computer | State |
|---|---|---|---|
| Q13 watch a pull request, pause, remove | sheet Vigiar PR | works | tested |
| F4 start by the queue | sheet Fila, a switch | seen, off, with the reason | tested |
| F5 worker limit of the project | sheet Fila, 1 to 10 | seen, off, with the reason | tested |
| F6 worker limit of each machine | sheet Fila until stage 7 has Settings; the sheet says so | seen, off, with the reason | tested |
| F10 engine and model of the team | sheet Equipe | seen, off, with the reason | tested |
| I2 Autopilot | sheet Autopilot, a switch | seen, off, with the reason | tested |
| I3 consequences gate | sheet Autopilot, a switch; it says it is for every project | seen, off, with the reason | tested |
| I4 the council decides | sheet Autopilot, a switch that is off, with the reason, while the Autopilot is off: the Host only says the council decides when both are on | seen, off, with the reason | tested |
| I5 engine and model of the council | sheet Equipe, under the team | seen, off, with the reason | tested |
| I6 decisions of the council, overturn | page Decisões | works | tested; overturning a real decision over the real Host only in the tests of moe-host |
| I8 rules of the project | sheet Regras, the whole file | read, not written | tested |
| I9 decisions of the project (ADRs) | page Decisões, each opens whole; a new one is asked of the orchestrator | works | tested |
| S26 base branch | sheet Branch base | seen, off, with the reason | tested |
| S27 move the sessions of a project | ⋯ of the project, "Migrar…" | off, with the reason | tested |

3. One command was missing: nothing told the engines and the models without a session open, and the team, the council and the move need them. `list_engines` was added, with `Reply::Engines`. It is additive (`PROTOCOL` stays 1), it only reads, and it carries no account.
4. A choice shows at once and goes back, with the reason, when the Host refuses it. A setting can be undone from its notice.
5. The rules are kept in the box until the Host takes them. When the file changed while the person was writing, the sheet says so and offers the newer text; it never replaces what was typed by itself.
6. What no event tells of (watched pull requests, machines, rules, decisions) is read again each time its sheet opens and after each write.

## Options considered

One sheet "Configurações" with everything: it would need sections, and then a third click. A menu for the models, as in the current app: a menu over a dialog breaks the rule of one open surface (ADR 0158), so the models are side by side. Writing the list of models in the app: it would age apart from the Host's.

## Consequences

The rows of MOE-1219 in ADR 0167 are replaced by the table above. Stage 7 moves F6 to Settings and takes the note out of Fila. Every page of the board can now be used in the Rune app except answering a comment on a design (Q12, stage 6). The feel on the Mac and VoiceOver are still to be checked by a person before any row is approved.
