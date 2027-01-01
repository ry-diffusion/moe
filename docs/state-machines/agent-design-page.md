# The page an agent draws in

Card MOE-1585, [ADR 0230](../adr/0230-an-agent-draws-in-a-page-of-its-own-joined-to-the-file-the-p.md). The code is `moe_daemon::views::draw` (`draw`, `follow`, `put_away`, `let_go`) and `page` and `other_copy` in `crates/moe-daemon/src/design/agent.rs`.

There is one for each agent and design, in the memory of the Moe that has the engine. "The copy" is the server's copy of the file that the page went into, and "known" is the newest one that Moe took in from the disk.

| State | Event | Next | Condition | Effect |
|---|---|---|---|---|
| none | a call of a tool | none | no editor, or no engine | refused, with what is missing and where the person gets it; no file is made |
| none | a call | none | the disk has a newer file than known, and the person or another agent is in the known copy | refused, with who it is and what to ask of them |
| none | a call | none | four pages, all at work | refused: call again in a moment |
| none | a call | open | else | a ticket good once; with four pages, the one unused the longest goes |
| open | a second call, at the same time | open | | the same page; its requests wait for each other |
| open | a call that draws or saves | open | the copy is known, and is the one the agent was last in | done; the ten minutes begin again |
| open | a call that draws or saves | behind | another copy is known now | nothing is done, and it is told to reload |
| open, just opened | a call that draws or saves | open | the page before it was in another copy | nothing is done; it is told, once, that what it did not save is not here |
| behind | a call that only reads, or a picture | behind | | answered, with the same words |
| open, behind | `design_run` with `reload` | none, then as a call | | the page is closed, and what it drew and did not save is lost |
| open, behind | ten minutes with no call | none | no call is at work | closed; what was drawn stays in its copy, its undo does not |
| open, behind | it crashed | none | no call is at work | the same |
| open, behind | its place is taken by a fifth page | none | no call is at work | the same |
| open | the page lost the file (the server ended) | open | found by the next call | closed and opened again by a new ticket, once; the call goes on, or is told as above when the copy is another |
| open, behind | the Views are turned off | as it was | | the engine goes on and no page is closed; each call is refused, so the page goes after its ten minutes. Turned on before that, the next call finds it |
| any | the engine ends | none | | every page goes with it |

The copy an agent was last in is remembered after its page is gone, and only `reload` forgets it. It is not kept when Moe closes: the first call after that is told nothing of an older copy.
