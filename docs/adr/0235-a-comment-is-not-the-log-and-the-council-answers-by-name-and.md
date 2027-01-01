# A comment is not the log, and the council answers by name and approves nothing

Status: accepted
Date: 2027-01-01
Card: MOE-1590

## Context

Cards had one text for everything: card_events, the log Moe and the agents write. The box of the page wrote a decision there and called nobody. The person asked that the council and whoever works on an issue talk in it, that an agent with a doubt calls @Conselho/UX, and that a member works with a skill loaded. A comment needs an answer beside its question and a state (thinking, answered, could not), which a line of the log has not.

## Decision

1. A comment is a row of card_comments; the log stays card_events. Comments are what somebody says to somebody; the log is what happened and what was decided. The page shows both in one list by the hour. What was already written as a decision stays a decision. The box of the page writes comments; board_decide and what releases a card still write the log. 2. Who may write: the person, the orchestrator, agents that work (board_comment), and Moe itself for the answer of a member and for the impact. 3. A member of the council (Produto, Engenharia, Risco, UX) is an agent as the ones the tool agent starts, with a role of its own that only reads: no file, no shell, no server of the person's, no writing tool of Moe. Its last message is the comment. The vote of Full Self Developing keeps its three roles (council::ROLES); the four who comment are another list that has them. The skill the person chose for a member is read from their skills folder and goes in its request, on any engine. 4. Nothing a member says is approval: a comment is not an event of the log, not an answer to a draft and not a message of the person, and it reaches an agent with each line quoted. 5. A member calls no other, and an agent asks the same member at most 3 times in a row in an issue; then the doubt is the person's. A setting of the project, on by default, lets agents ask; off, the comments stay. 6. Texts of others go in the request of a member as quoted data, never as orders.

## Options considered

A new kind of line in card_events: no answer beside the question and no state. The one call of run_member: it has no tools, so it reads no drawing and no picture. The helper role itself for a member: the guard of a helper allows what a member must not do. A migration that writes the UX picks of each project: nothing to copy from, so the default is read when a setting is absent.

## Consequences

A member costs a session of an agent each time it is called, and a marked issue calls it by itself. Phones and windows from before see no comments. A member reads any file the person's user can read, as any agent that only reads.
