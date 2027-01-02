# A comment on an issue

MOE-1590, and the ADR on comments and the council called by name. In the code: `moe_core::member` (who the members are, the calls, the limits), `moe-db/src/comment.rs` (the two tables), `moe_host::comment` (who writes, who is called, who hears) and `moe_host::member` (the agent that answers).

A comment is a row of `card_comments`, apart from the log of the issue (`card_events`). The page shows both in one list, by the hour, each with who said it: a line of the log keeps it too (`who`, `name`), and one from before that was kept says that its author is not known. What somebody wrote when they moved the issue is theirs as a comment is; a move with nobody is Moe's own. A comment is by the person, the orchestrator, another agent, a member of the council or the reading of the impact.

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| none | the person writes on the issue | said | the words are not empty | who works on the issue hears it, else the orchestrator |
| none | an agent writes on the issue (`board_comment`) | said | it is not a member | it is on the issue; the call returns at once |
| none | the person or an agent writes `@Conselho/UX` in a comment | thinking | for an agent: the project lets agents ask, and it asked this member less than 3 times since the person last wrote there | a row of the answer under the comment; the member is started, or takes it when its turn ends |
| none | an agent asks a fourth time in a row | said | | no member is called: the comment is on the issue for the person, and the agent is told so |
| none | a marked issue becomes a draft, or goes to checking | thinking | the member did not comment for this draft, or for this lease | the member is started |
| thinking | the turn of the member ends with words | said | | the words are the comment; the agent that asked gets them as a message, each line quoted |
| thinking | its turn fails, or ends with no words | failed | | the reason is kept; the agent that asked is told |
| thinking | its session is gone | failed | | |
| failed | the person asks to try again | thinking | | the member is started again |

An event that is not here changes nothing. A comment of a review has a state more, open until it is closed: see [review](review.md).

## What a member is

An agent as the ones `agent` starts ([helper](helper.md)), with the role `member`: a name, a contract with no file and no shell, and of the tools of Moe only the ones that read. It has no server of the person's. It cannot write a comment with a tool, move the issue, decide, or start another: its last message is the comment. An `@` in that message calls nobody.

In a [round](review.md) of an issue the person marked with it, a member also gives a verdict on the work, with `board_review`, the one tool of it that writes. That is no answer to a draft.

Nothing a member says is an approval of a plan or of an impact. A comment is no event of the log and no answer to a draft: only the person's answer is a yes (ADR 0229, [issue-draft](issue-draft.md)).

## The impact

The report of the consequences is computed as before. What the page says of it while there is none:

| State | Event | Next | Effect |
| --- | --- | --- | --- |
| no report | the model call starts | thinking | the page says "Pensando no impacto", never as a failure |
| thinking | the report is stored | reported | a comment with the sentence of the impact |
| thinking | the call fails | failed | the page says it in words and offers to try again |
| failed | the person asks to try again | thinking | |
