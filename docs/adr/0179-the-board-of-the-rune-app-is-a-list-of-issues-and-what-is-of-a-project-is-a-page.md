# 0179. The board of the Rune app is a list of issues, and what is of a project is a page

Status: accepted
Date: 2026-12-25
Card: MOE-1261

## Context

The board was seven columns that did not fit the window, the changes and the tasks were narrow panes beside a conversation, and the decisions
were a tab apart from the cards they were about. The user asked for issues in the way of Linear, for pages, and for the decisions on the issue.

## Decision

1. The board opens as a list: a part for each lane, which folds (what is done and what is paused start folded), and a line for each card. The
   columns are the other view of the same cards. A search finds a card in whatever part it is. A line does all that a card does: it opens, is
   dragged, is picked, starts, integrates and has its menu, so nothing is more than two clicks away.
2. What a card has no room for in its line is in the open card.
3. The changes and the tasks take the place of the conversation (`panel::page`). The panes beside a conversation stay as they were under the page.
   Back, the closing of the page, or opening anything else leaves it.
4. The council's decisions about a card are in its part of decisions, where they can be overturned. The list of all of them, with the ones of the
   project, is a sheet.
5. The list of one project is its issues, what waits, its orchestrator and who works for it. Its other places are in the menu of its name, and
   what narrows the list is in a button of its own.

## Consequences

The code of a lane is still a card's lane: nothing changed in the Host or the protocol. The screens are now drawn by four tests that run at
once, so what changed can be drawn alone.
