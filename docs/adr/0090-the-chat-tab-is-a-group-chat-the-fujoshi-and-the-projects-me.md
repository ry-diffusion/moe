# The Chat tab is a group chat: the Fujoshi and the projects mentioned are participants, each project with its own linked session (amends ADR 0083)

Status: accepted
Date: 2026-12-14
Card: #647

## Context

The user asked for the main screen to be a chat, with two tabs like the Claude app (Chat and Code), and then for each chat to be a group chat like a Discord channel: you, a conversation companion and the coding projects you call with "@Project do this". ADR 0083 (card #616) gave bots (@Moe, @Fujoshi, custom ones) that answer inside any conversation through a hidden helper session, an Item::BotReply in the transcript and the hand-over chain with a hop limit and the loop guard. That path is what a participant needs, but the fixed bots are the wrong model: the Moe bot is the app itself, and a project is a participant the user names by its own name (with spaces), not a bot in Settings. Data must not be lost: old BotReply items, the stored `bots` setting and old bot sessions stay readable.

## Decision

1. **Two tabs**, Chat and Code, at the top of the sidebar. Code is the Moe of before. The tab is the setting `main_tab`, written when it changes and read at launch; each tab remembers the screen it last showed, and opening a screen moves the tab to its owner. `MOE_CHAT_TAB=0` turns the tabs off (always Code, no switcher, the "talk to a bot" menus back); it is a rollback switch and leaves in a later card, once the user approves.
2. **A chat of the Chat tab** is an ordinary session (role `chat`) whose folder is the chats home (`<data dir>/chats`). No schema change: the folder says which tab owns it. It never runs its own agent; it is the transcript of the participants.
3. **Participants.** The user; the **Fujoshi**, always present, who answers a message that calls no one; and the **projects mentioned**. "@Projeto A do this" (the longest known project name wins, names may have spaces, several mentions in one message are several participants) brings that project into the same chat. A project participant is a normal session in the project's folder, a child of the chat (`parent` = the chat), created on the first mention and continued by the next ones; after a restart the Host finds it again as the chat's child session in that folder. It is told the chat so far on the first ask and what the chat did since on the next. Its words come back into the chat as `Item::BotReply` whose `bot` is `project:<path>`; the Fujoshi's is `fujoshi`. An unknown "@name" at the start of a message, or a mention with no request, is a localized note in the chat and nobody is asked. A message that calls a project is not answered by the Fujoshi.
4. **Participants talk** through the path of ADR 0083: a participant's reply that starts a line with "@Fujoshi ..." or "@Project ..." hands the chat over, at most 3 hand-overs after a message of the user, and never the same ask three times (`LoopGuard`). The fixed bots stay in the Host for the rollback screen; the Moe bot is gone from the UI of the tabs window.
5. **Code shows the project's session too**, marked "from chat X"; opening it shows the same conversation. A reply message has "open in Code".
6. **Storage is additive.** `Item::BotReply` gains `at` (unix seconds) and `tools` (tool calls folded under the reply), both with serde defaults and skipped when zero, so the wire bytes of every earlier reply are unchanged. The quote of a reply is written as the first line of the user's text ("> ↪ Name: start"), read back by the view; no field. Nothing is deleted: old BotReply items keep drawing, and the `bots` setting is still read, with no UI.
7. **The look** is a channel, not a column: every message on the left with a round avatar, the name in bold in the participant's colour and the hour; runs of one author under five minutes share one avatar and name; hover shows a bar (copy, reply, open in Code); a reply shows a thin quote line; tool calls fold into one line; "Name is typing…" under the composer; the members list at the right, collapsible, with a dot per member (green free, amber working); the sidebar lists chats as channels with the small avatars of who is in them. Colours are the theme's. A participant's reply that arrives while the chat is open is revealed like a streamed answer (card #621); an old one is drawn whole.

## Options considered

- Opening another conversation per "@Project" (the first idea of the card): rejected by the user, who wants everything in one chat.
- A new role or a column for group chats: rejected, the chats home says it with no migration, and every check on role `chat` keeps working.
- A project as a custom bot (ADR 0083 point 1): rejected, bots are fixed names without spaces stored in Settings; a project is named by the system at run time and needs a session in its own folder, with its own tools, which a hidden helper does not have.
- Superseding ADR 0083: rejected, the helper path, the hop limit, the loop guard, the role check and the BotReply item are reused as they are; only the model on top changes, so 0083 is amended.
- Removing the bot code now: deferred behind the rollback switch until the user approves the tabs.

## Consequences

- Easier: asking a project for work from a conversation, several projects in one chat, and the same transcript in Chat and Code.
- Harder: a project's session may also answer from Code, and its next turn there is echoed into the chat (the chat follows the session's turns); a chat's participants cost the quota of each project's account.
- The notes the Host writes for a refused hand-over use the Host's language (`i18n`), like the rest of the chat.
- Not done: the daemon's `/v1` wire has no typed command for a group message yet (the desktop shell posts it); the `MOE_CHAT_TAB` switch, the Moe bot and the Settings bots page leave in a later card; reply quotes are text, so a reply to a quote of a quote nests as text.
