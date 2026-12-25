# Rune's group chat and create-app screens follow today's app, with these recorded differences

Status: accepted
Date: 2026-12-25
Card: MOE-1225

## Context

MOE-1225 brings operations R1 to R5 of docs/research/moe-actions-map.md, the typing line and the members panel to the new app (ADR 0135), over the Host commands of ADR 0168. The look is the current app's (ADR 0149); participants show an initial or the project icon (ADR 0164). The new app has no terminal yet (MOE-1220). The orchestrator agreed, on the card log, to the disabled "run for me" button and to the initial or icon with the existing words.

## Decision

The screens ship with this parity table (current app → new app).

| Item | Current app | New app | Difference |
|---|---|---|---|
| R1 talk in a group, call a project or a bot | type and send; "@" calls one in | same composer and "@" menu, over `send`; a call that opens a chat uses `start_chat`; participants answer on the Host (`chat_reply`) | none |
| R2 reply to a group message, copy it | message menu | same, from MOE-1103: the quote is composed by the client and sent with `send`, which the Host routes to the group | `reply_in_group` is not used, because it takes no attachments |
| R3 see the members, open one's session | column on the right, click a member | same, over `get_group` | see the members panel row |
| R4 talk to a bot in a new conversation | an entry per bot in menus | "Falar com um bot..." in the new menu opens a dialog with one chip per bot and a message field, over `start_chat` | a dialog instead of an entry per bot |
| R5 new app from an idea | idea, plan, confirmation | same, over `plan_project` and `create_project` | the default parent folder is shown with the plan (the protocol gives it only there); before that only a chosen folder is shown |
| R5 the steps left to the person | setup steps, "run for me" runs in the terminal | same steps over `get_project_setup`; "run for me" is off and says why, "copy the command" works | open: no terminal in this app until MOE-1220 |
| Typing line | under the composer | same words, with the breathing working dot | none intended |
| Members panel | column on the right | same column; in a narrow window it opens as a dialog; the header button counts the members | dialog in a narrow window |
| Participant | mascot or avatar | initial or project icon (ADR 0164) | decided |
| Only on the Moe computer (plan, create, setup) | not applicable | off, with the reason written | new |

Reference images are drawn from made-up data by the `every_state_is_drawn` test of moe-rune, each state in light and in dark: group, group-turned, group-waits, group-failed, group-alone, group-offline, bot (and waits, failed, empty, offline), new-menu-remote, idea (and plan, waits, failed, again-failed, offline, making, refused), setup (and waits, failed, offline). The screen rules (`moe_kit::check`) run on each of these in the normal and in the smallest window, in both themes. They are build output and are not committed.

## Options considered

Waiting for MOE-1220's terminal before shipping the setup screen was ruled out: copying the command covers the step. Adding a Host command or protocol field for the default folder at the idea stage was ruled out: the card forbids inventing commands.

## Consequences

MOE-1220, or a card after it, must wire "run for me" to the terminal. The GPUI app is untouched. Animation feel, a real window on a Mac and a real setup on the person's computer remain to be checked by eye.
