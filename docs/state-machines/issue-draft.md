# An issue in draft

MOE-1588. `moe-db/src/draft.rs` holds the states (`cards.draft`, `cards.answer`, `cards.part_of`), `moe-host/src/plan.rs` the answers. A draft is a mark on a card of the inbox and not a lane of its own: a Moe from before it shows the card as any other of the inbox.

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| none | an agent adds it with `draft` or `part_of` | Draft | the other issue is no part itself | nothing starts it |
| Draft | the agent writes it again | Draft | | the answer it had goes: it was of another text |
| Draft | the person says not now | Draft | the text they read is the one it has | the answer is kept with its hour |
| Draft | the person says yes | Approved | the text they read is the one it has | its parts are approved with it, and what their reports say is accepted |
| Draft | the person says yes to the issue it is a part of | Approved | | |
| Draft | the person answers a text from before | Draft | the text is another now | refused: they read the new one first |
| Draft | anything starts it: an agent, the line, Autopilot, the board, a bundle, a move to building, validating or ready | Draft | | refused, and nothing of the card changes |
| Draft | it is put aside or dropped | Paused, or Done | | as with any card |
| Approved | the agent writes it again | Draft | nobody works on it | the answer goes, and it waits for a new yes |
| Approved | the agent writes it again | Approved | somebody works on it, or it is done | refused: the change is a draft of its own |
| Approved | it starts | the lanes of any card | it has no open part | the gate of the consequences is the same as for any card |
| Approved | it starts | Approved | it has an open part | refused: the parts are what starts |
| Approved | its last part is done | Done | nobody works on it | |
| Approved | a part is added to it | Approved | | the part is a draft, and waits for a yes of its own |

An event that is not here changes nothing. Only the person's answer is a yes: pressed on the plan, or in their own words, which Moe reads itself (ADR 0229). The council of a project with Full Self Developing on answers the gate of the consequences, and never a draft.
