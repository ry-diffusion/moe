# Only the person accepts consequences, and work that weighs waits for a plan they answer (amends ADR 0030)

Status: accepted
Date: 2027-01-01

## Context

ADR 0030 holds a card of high impact until the user accepts it, but the acceptance was an argument of spawn_worker, acknowledged, that any orchestrator could pass. On 2027-01-01 the orchestrator of this project passed it for two cards without showing them. The person asked to be in control: to review the plans, to see the consequences, and for every orchestrator to know it. Asked when a plan waits, they chose: when it weighs.

## Decision

No tool of an agent accepts consequences. spawn_worker has no acknowledged any more: a card the gate holds goes on only with the person's own act, on the card (AcknowledgeConsequences, which now also sends the card back to the inbox and tells its orchestrator) or by approving a plan. A plan is an artifact with the field plan on its item in the transcript (moe_core::artifact::Plan: its cards and the answer), so an answer reaches every screen as a change of that item. AnswerPlan answers it: a yes accepts the consequences of its cards, a newer version or a second yes is refused, and a new version waits again. When the person answers in words, the agent calls artifact with approved, and Moe takes the person's own last message since the plan, keeps it with the answer and shows it; with no message it refuses. What weighs, and what a plan says, is PLAN_RULE in the instructions of every orchestrator; one that began before it gets it with the person's next message. The council (FSD) still answers for the person where they turned it on.

## Options considered

Keep acknowledged and only ask for it in the instructions: it is what failed. Accept a quote the agent passes: it can pass any words; Moe reads the message itself. Ask before every task: people stop reading the tenth question, so only what weighs waits. A new kind of item for plans: older phones would not draw it, and an artifact already has the pane, the versions and the comments.

## Consequences

An agent can still misread a message as a yes; the words it took stay in sight on the plan and on the card. Work that was held by the gate and was accepted on the card no longer stays in needs_you. Older clients draw a plan as a common artifact, whose go-ahead is only a message and accepts nothing. A plan that waits is not a notification on the phone yet.
