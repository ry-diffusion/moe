# The chat style Moe shows each step in a row of its own and says who speaks, through two tokens of the look (amends ADR 0112)

Status: accepted
Date: 2027-01-01
Card: MOE-1556

## Context

The person asked for a third style of the chat (MOE-1556) in which no step is folded into a group, code and the output of commands are in sight, and each turn begins with who speaks. ADR 0112 says a style is only numbers and colours over the same rows, and that behaviour is the same in every style. Rows are cut in the model, before there is a kit, and a conversation is virtual, so which steps share a row cannot be decided while a row is drawn.

## Decision

1. A style may change what shares a row and what is in sight, by two tokens of ChatLook: `apart` (each tool is a row in a box) and `named` (who speaks is said over the words, in one column). Rows ask for the token, never for the name of the style; the names stay only in moe_kit::values. 2. The model cuts the rows by moe_kit::steps_apart(style), the same switch, and cuts again when the setting changes. 3. What a step is and says still comes from moe_core::steps, and agents, runs, Moe's cards, permissions and questions keep the one part they have in every style. 4. A step never says more than is known: while the session is not at work, or the computer does not answer, a step with no end is 'no answer', neither running nor done; a count is only said when it was made. 5. What a running command says is hidden from screen readers, whose line says that it runs: read aloud line by line it would speak over everything. 6. A terminal in the conversation does not scroll by itself, so the wheel always moves the conversation.

## Consequences

A fourth style can take either token without touching the rows. The other two styles are as they were. A conversation in this style has more rows than in the others; measured, a frame costs the same. ADR 0112 stands for the rest: one setting, additive and lenient, an unknown name is the default.
