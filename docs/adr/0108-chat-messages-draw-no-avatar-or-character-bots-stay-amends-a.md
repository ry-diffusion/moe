# Chat messages draw no avatar or character; bots stay (amends ADR 0083 and ADR 0090)

Status: accepted (amended by [ADR 0164](0164-no-character-is-drawn-anywhere-the-group-chat-shows-an-initi.md))
Date: 2026-12-19
Card: #734

## Context

ADR 0083 (point 3) draws a bot's reply "with the bot's name and avatar", and card #626 put a drawn character beside every answer of the conversation's own agent. ADR 0090 (point 7) gives the group chat a channel look with a round avatar per message. On 2026-12-18 the user asked for the chat of a session (the Code tab) to read like the approved design frames "Chat" and "Chat com pergunta": a reading column where the answer is plain text and the user's message is a bubble at the right, with no face anywhere in a message. The character took a column of its own beside each answer, which the reading column does not have.

## Decision

1. In a session's transcript (the Code tab) no message draws an avatar or a character: the agent's answer starts at the left edge of the reading column, and a bot's reply (Item::BotReply) shows the bot's name as a quiet label over its text, without a badge, letter, emoji or drawn face.
2. Bots themselves do not change: the `bots` setting, the helper sessions, the hand-over chain, the role check and `Item::BotReply` (with its optional `avatar` field, still read and written) stay exactly as ADR 0083 and ADR 0090 say. Nothing stored changes.
3. This amends only the drawing part of ADR 0083 point 3 ("drawn with the bot's name and avatar") and, for a session's transcript, ADR 0090 point 7. The group chat of the Chat tab (the channel look, the members list, the sidebar's small avatars) is outside this card and keeps ADR 0090 until its own card decides.
4. A rollback switch stays until the user approves the new look: `MOE_CHAT_LOOK=0` (or `off`/`false`) draws the transcript as before this card, avatars included. It leaves in a later card.

## Options considered

- Keeping the character beside the newest answer only: rejected by the user, who asked for none.
- Superseding ADR 0083: rejected, everything but the drawing of a reply stays in force, so it is amended.
- Deleting the avatar code (the stage, the art, the voice sync): deferred; the rollback switch and the group chat still use it.
- Removing the avatars of the Chat tab's group chat too: not asked for in this card, and it would contradict ADR 0090 without a decision of its own.

## Consequences

- Easier: the answer uses the whole reading column and its first line aligns with the tool lines and the thoughts; no per-frame character work in a session's transcript.
- Harder: in a session, who wrote a bot's reply is told by its name only.
- The avatar modules stay compiled for the group chat and the rollback; a later card removes the switch and what only it uses.
- Tests that looked for a face beside an answer now assert there is none (and that the switch brings it back).
