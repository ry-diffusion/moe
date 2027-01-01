# The chat style Moe does not say who speaks over the words, and every box of it is the one of a step (amends ADR 0227)

Status: accepted
Date: 2027-01-01
Card: MOE-1570

## Context

ADR 0227 gave the style Moe a head over what each one says (a picture, a name, the time) and a line at the end of the conversation that led back to each step that failed. After a day of use the person asked for both to go: the head made it look like a group chat, and what failed is already told where it happened. A run of run_task and what Moe did to a card had the look of the other styles, and stood out among the steps.

## Decision

The token `named` of ChatLook is gone, with the head, the portrait and the marks: what the person says is in its bubble on the right and the agent's words have nothing over them, as in the other styles. Nothing at the end of the conversation points to a step that failed. In this style a run and what was done to a card are drawn by moe_kit::talk::step::card, which is the box of a step: the same line, the same edge (main colour while it runs, the colour of errors when it failed, quiet otherwise).

## Options considered

Keep the head and make it smaller: it would still say what the side and the bubble already say. Keep the line to what failed only in long turns: the person asked for none. Leave runs and cards as in the other styles: two kinds of box in one column.

## Consequences

`apart` is the only thing that changes what is drawn in this style, and the pane of the tasks keeps its look because it does not use the kit of the chat. In a very long turn a step that failed is found by scrolling or by the search. The rest of ADR 0227 stands.
