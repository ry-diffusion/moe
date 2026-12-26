# The Hub is the one general chat with every project's orchestrator (amends ADR 0090)

Status: accepted
Date: 2026-12-26
Card: MOE-1324

## Context

The person wants one place, like `#general` in a company, where they talk about their projects and where an agent that needs them writes to them. ADR 0090 made the Chat tab a list of group chats. A chat had to be started by the person, and no agent could write first.

## Decision

1. **One Hub.** It is a group chat of ADR 0090 (role `chat`, the chats folder) whose key is stored in the setting `hub`. The Host makes it at the first start and finds it again. It cannot be deleted or archived. Its icon is below Home in the rail, and it is a place of the bar of a phone.
2. **The Chat and Code switch is gone.** The app opens on the projects. Old chats stay as they are, listed in the menu of the Hub ("Old conversations"). No new chat about no project is started.
3. **Posts.** A message can carry a `post` (`Item::BotReply::post`, additive): a card, up to four options, what it waits for and the answer given. An orchestrator posts with the MCP tool `hub_post`. Moe itself posts, with no model, each card in `needs_you` and each permission or question that waits, and marks the post when the wait ends, wherever it ended.
4. **Answers.** A button or a reply is `ReplyInGroup`, the same command as any reply. For a permission or a question it answers the agent. For a card it records the decision (or the acknowledgement of consequences) and the words go to the project's orchestrator. For an agent's post they go to that orchestrator, with the post quoted.
5. **Agents talk there.** The Hub is also where the user sees one agent talk to another. When a `send_message` from a session of one project to a session of another is delivered, the Host writes it in the Hub under the sender's project, addressed `@other`; no agent has to remember it. A held repeat is not written. An answer shows what it answers. A text over the post limit is cut there, with a way to the conversation that has all of it; the other session always gets the whole text. `session_id` also takes `@Project`, that project's orchestrator; who may write to whom does not change. Inside one project (orchestrator and workers, the `[moe]` notices, ends of tasks) nothing goes to the Hub. A reply of the person goes to the author and to whoever they mention. More than 3 messages in a row between the same two projects fold the middle ones behind one line.
6. **No noise.** A project posts with `hub_post` at most 3 times in 10 minutes and 6 in an hour; over that the tool refuses and says why. A second post about the same card within 10 minutes updates the first. Talk between agents does not count in that limit (a refusal would stop work), and it raises no notification, no wait mark and nothing "new".
7. **Not read.** The Host stores how much the person saw (`hub_seen`, moved by `MarkHubSeen`). The session carries `HubMark` (seen, new, waits), which draws the dot, the line "new" and the system notification.
8. **Trust.** Only `User` items are the person's words, and the request to an orchestrator says so. What an agent wrote stays an agent's message, in the Hub and in the session that gets it. An agent cannot write in a group chat as the person: `send_message` to the Hub is refused. A `hub_post` is for the person and calls no agent. Commands that answer come only from clients with control; a device that only reads sees the Hub and cannot write.

## Options considered

- A new session kind and its own screen: rejected, the group chat already has mentions, replies, hand-overs and typing.
- Hooks at each place a wait starts or ends: rejected, one reconcile before the state is published is shorter and survives a restart.
- Joining the posts over the limit into one message: rejected, a refusal with words makes the agent join them itself.

## Consequences

- Easier: one place to look at and answer from, on the Mac and on the phone.
- Harder: on a phone the conversations of the projects are reached from Home, not from the bar.
- Harder: the Hub's transcript grows with the traffic between projects.
- A post about a permission looks only at the last 50 items of a session at work, which is where a waiting request is.
