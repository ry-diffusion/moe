# The rules of the composer live in the Host and in moe-core, and an attachment stays in the window until its message arrives

Status: accepted
Date: 2026-12-25
Card: MOE-1103

## Context

The Rune app gets the composer of the current app (MOE-1103). It only speaks moe-proto (ADR 0135), and four things the current app did in its own window had no way through the protocol: the search of "@" over the files of the folder, the branch and the use of the context in the row under the box, who a message of a group chat or "@Bot text" is for, and reading what is attached from the disk. A message sent from the Rune app in a group chat would have gone to the chat's own agent.

## Decision

1. "@" is one additive read, `FindMentions { session_id, query }`: the Host searches with the rule of the current app and answers at most 50 names (bots and files; projects and the Fujoshi in a group chat). `Composer` gains the optional fields `branch` and `context`. `context` is all the panel of the ring shows: the tokens and what takes them, the idle compaction, the limits of the plan and the cost, turns and time of the session.

2. The Host decides who a message of the person is for, in `deliver_planned`: with nothing attached, everything written in a group chat goes to the project it calls or answers, or to the Fujoshi (`Host::group_send`), and "@Bot text" goes to the bot. Both apps use it. What a participant cannot take now stays in the chat with the note, and a conversation that is not in memory refuses the message; words are never dropped in silence.

3. What both apps follow is in moe-core and is not copied: `slash`, `mention`, `suggest`, `attach` (the path rules of ADR 0098 and 0103 and the limits) and the answers of a permission.

4. In the Rune app an attachment is read by `moe_core::attach` on a thread of its own, never by the view. A Host on the same computer gets the path; one on another computer gets the bytes, uploaded when the message is sent. The window keeps the bytes until the message is taken, and a `Send` waits for its uploads and for the `Send` before it in the same session. The draft is kept by connection and session; whatever is not sent comes back to it.

## Options considered

- List folder by folder with the reads that exist: "@main" would not find `src/main.rs`, as it does today, without the client walking the whole tree.
- Route the group chat in each client: the rule would be copied and an old client would send to the wrong agent.
- Upload as soon as something is attached: the Host hands out a stashed image once, so a message that fails or is taken back would lose it, and what is taken out of the box would have been sent for nothing.
- Refuse a message whose participant is busy instead of leaving it in the chat: with several projects called, some of them would already have been asked.

## Consequences

An old Host answers `FindMentions` with an unknown command, and the list says that the search failed. A client that sends "@Bot text" with `Send` reaches the bot and not the agent. A new rule of the box goes to moe-core or to the Host. The bytes of what is attached cost memory in the window while a draft or a message on its way holds them (at most 16 MB of files for each message).
