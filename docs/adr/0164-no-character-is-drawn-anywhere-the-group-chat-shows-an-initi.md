# No character is drawn anywhere: the group chat shows an initial or an icon, and the look of before leaves (amends ADR 0090, 0108 and 0109)

Status: accepted
Date: 2026-12-25
Card: MOE-755

## Context

ADR 0108 took the character out of a session's messages and kept a rollback switch, MOE_CHAT_LOOK=0, until the user approved the new look. ADR 0109 took it out of the chrome and kept the avatar modules for that rollback and for the group chat of the Chat tab (ADR 0090, point 7: a round avatar per message). On 2026-12-24 the user approved the look and asked for the mascot to go. The new app (ADR 0135) was already built without it: its group chat shows the author's initial, or the project's icon.

## Decision

1. No screen draws a character. The modules avatar, avatar_art and avatar_stage of moe-ui are deleted with what only they used (the hand-stepped spring, the mood and voice tracking).
2. In the group chat the mark of an author is still: a project's icon, or the first letter of the name in a circle, in the colour of the name, for you, the Fujoshi and anyone else. It is the same in a message, a quote, the members list and the sidebar's channel row, and the same rule as the new app. This replaces the avatar of ADR 0090 point 7; the runs, names, colours and hours stay.
3. The Fujoshi stays a participant with the same name, instructions and behaviour. Only the drawing leaves.
4. MOE_CHAT_LOOK is not read any more, which ends point 4 of ADR 0108 and point 3 of ADR 0109. The transcript, the question form, the error row, the agent's notice and the plugins' status have one drawing each; the styles of ADR 0112 are untouched.
5. Nothing stored changes: Item::BotReply and the bots setting keep their optional avatar text, and a settings file that names something removed loads, with the default in its place.

## Options considered

Keeping the modules for the rigged avatars of card #627: rejected, that card has had no place to show one since ADR 0109 and only returns if the user asks for the character again. Keeping the switch without the character: rejected, the look is approved and a second drawing of every row is one more path to test. The letter or emoji of a bot as its mark in the group chat: rejected, the new app uses the initial and the two must agree. Superseding ADR 0108: rejected, its points 1 and 2 stay in force.

## Consequences

Easier: one drawing per row, no per-frame character work, less code to keep while the new app replaces this one. Harder: going back to the look of before is a revert of this card's commit, no longer a switch. A project and a person are told apart by the shape of the mark (square icon, circle).
