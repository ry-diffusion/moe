# The board and the open card of the Rune app: what has parity, who owns the rest, and the rules both apps share

Status: accepted
Date: 2026-12-25
Card: MOE-1104

## Context

Stage 5 of docs/research/rune-migration-plan.md (ADR 0135) is the board. It has about 35 operations, so it was split: this card has the board and the open card (Q1 to Q11, Q14, Q15, F1 to F3, I1 and I7 of docs/research/moe-actions-map.md), and MOE-1219 has the sheets of the header, the Decisions tab and the watched pull requests (Q13). The consequences review asked for a list of the screens, each with an owner and a state, for the current app to stay the default, and for a decision about the open cards that change screens of the current app.

## Decision

1. Parity, screen by screen. "Tested" means: behaviour without a window, every action over the real Host in memory, and the rules of a screen in the normal and the smallest window. Nobody has compared the feel with the current app on the Mac yet, so no screen has its parity approved.

| Screen of the current app | Operations | In the Rune app | Owner | State |
|---|---|---|---|---|
| Board: lanes, cards, paused lane, plain summary, details | Q1, Q14 | the page "Quadro" of a project | MOE-1104 | tested |
| Ask for work, talk to the orchestrator | Q3, Q15 | the field over the lanes | MOE-1104 | tested |
| Open card: request, note, consequences, checks, decisions, history | Q2, Q7, Q8, I7 | a dialog; a click on a card always opens it | MOE-1104 | tested |
| Menu of a card | Q4, Q5, F1 to F3 | the ⋯ and the secondary click, the same items | MOE-1104 | tested |
| Edit a card | Q6 | a dialog | MOE-1104 | tested |
| Accept consequences, integrate, stop a worker | Q9, I1, F3 | a question first | MOE-1104 | tested |
| Bundles | Q10 | dragging, or selecting and "Juntar" | MOE-1104 | tested |
| Design of a card | Q11 | a part of the open card and a dialog of frames | MOE-1104 | tested |
| Sheets Fila, Equipe, Regras, Autopilot | F4 to F6, F10, I2 to I5, I8, S26, S27 | none | MOE-1219 | not started |
| Tab Decisões: the decisions of the council and the ADRs | I6, I9 | none | MOE-1219 | not started |
| Watch a pull request, pause, remove | Q13 | none | MOE-1219 | not started |
| Answer a comment on a design | Q12 | none | stage 6 | not started |

2. The GPUI app stays the default and loses no screen. Removal is stage 10.
3. An open card that changes a screen of the current app is either a fix, which goes on there, or it waits in needs_you until its screen has approved parity and is then done in moe-rune. The orchestrator moves them; a worker cannot.
4. Rules of the board that both apps need and that read a card of the protocol are in moe-proto (`lanes.rs`), because moe-core does not know `CardView`. What needs only words and numbers is in moe-core (`bundle.rs`, `text.rs`). They were moved, not copied.
5. Undo is offered only where nothing starts by itself: between lanes without a worker, and for what enters or leaves a bundle. Making a bundle has no undo; its cards are taken out one by one.
6. A card dropped where it cannot go is sent to the Host when only the Host knows why, and the reason is shown. Everything dragging does is also in the menu.
7. The focus says which card an action is about only while no menu or dialog is open.

## Options considered

One table for the whole of stage 5 inside ADR 0135: an accepted ADR is not edited. The shared rules in moe-core: it would need a second type of card, copied from the protocol. Refusing a wrong drop in the app: the app would repeat the Host's rules and could disagree with them.

## Consequences

The board can be used in the Rune app from start to integration, except for the settings of the header. "Mudança de design tratada" is offered on every card with a linked frame, because the protocol does not say whether the design changed; a field in `CardView` would fix that. MOE-1219 adds its sheets to the same page and updates the state in a new ADR. The feel of dragging, the frame rate with hundreds of cards and VoiceOver are still to be checked on the Mac.
