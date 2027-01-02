# An issue in draft

MOE-1588. `moe-db/src/draft.rs` holds the states (`cards.draft`, `cards.answer`, `cards.part_of`), `moe-host/src/plan.rs` the answers, given on the plan beside a conversation or on the page of the issue (MOE-1589). A draft is a mark on a card of the inbox and not a lane of its own: a Moe from before it shows the card as any other of the inbox.

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| none | an agent adds it with `draft` or `part_of` | Draft | the other issue is no part itself | nothing starts it |
| Draft | the agent writes it again | Draft | | the answer it had goes: it was of another text |
| Draft | the person says not now | Draft | the text they read is the one it has | the answer is kept with its hour |
| Draft | the person says yes | Approved | the text they read is the one it has | its parts are approved with it, and what their reports say is accepted |
| Draft | the person says yes to the issue it is a part of | Approved | | |
| Draft | the person puts its steps in another order | Draft | every one is a step of it, or a draft that was taken out of it | the parts are in that order, for the person and for the agents (`EditParts`, MOE-1611) |
| Draft | the person takes a step out of it | Draft | the step is a draft | the step is a draft of its own, put off: a yes to the issue is no yes to it |
| Approved | the person changes its steps | Approved | | refused: they were approved as they are |
| Draft | the person answers a text from before | Draft | the text is another now | refused: they read the new one first |
| Draft | they answer on the page of the issue | as the answer says | a conversation of the project has this text open as a plan | that conversation takes the answer: its plan says it, and its agent reads it |
| Draft | they answer on the page of the issue | as the answer says | no conversation has it open | the issue keeps the answer; the orchestrator is told, and started for a yes when the project has none |
| Draft | they answer anywhere | as the answer says | | every plan that shows this text says the same |
| Draft or Approved | they ask for a change on the page | as it was | | only the message goes, to the conversation that shows the plan or to the orchestrator |
| Draft | anything starts it: an agent, the line, Autopilot, the board, a bundle, a move to building, validating or ready | Draft | | refused, and nothing of the card changes |
| Draft | it is put aside or dropped | Paused, or Done | | as with any card |
| Approved | the agent writes it again | Draft | nobody works on it | the answer goes, and it waits for a new yes |
| Approved | the agent writes it again | Approved | somebody works on it, or it is done | refused: the change is a draft of its own |
| Approved, or none | its [review](review.md) refuses the way it was made | Draft | it is no bundle, nor in one: that one goes to needs_you as it is | the answer goes, and so does who had it; the reason is its note, and it waits for a new yes (MOE-1591) |
| Approved | it starts | the lanes of any card | it has no open part | the gate of the consequences is the same as for any card |
| Approved | it starts | Approved | it has an open part | refused: the parts are what starts |
| Approved | its last part is done | Done | nobody works on it | |
| Approved | a part is added to it | Approved | | the part is a draft, and waits for a yes of its own |
| Draft or Approved | an agent puts a card of the inbox inside it (board_add with card and part_of) | as it was | the card has no parts, the issue is no part and is not done | the card keeps its own yes; inside a draft it is a draft too, and a draft never leaves the draft this way |

An event that is not here changes nothing. Only the person's answer is a yes: pressed on the plan, or in their own words, which Moe reads itself (ADR 0229). The council of a project with Full Self Developing on answers the gate of the consequences, and never a draft.
