# Bots: @Moe, @Fujoshi or a custom bot answer inside any conversation

Status: accepted (amended by [ADR 0090](0090-the-chat-tab-is-a-group-chat-the-fujoshi-and-the-projects-me.md))
Date: 2026-12-14
Card: #616

Builds on [ADR 0007](0007-only-the-orchestrator-creates-cards.md) (it stays in force), [ADR 0006](0006-orchestrator-mode.md), [ADR 0018](0018-multi-account-agent-profiles.md), [ADR 0053](0053-the-host-owns-mcp-plugins-settings-projects-read-write-and-perm-the-shell-is-the-native-window-amends-adr-0050.md) and [ADR 0058](0058-every-command-has-a-typed-reply-ids-and-settings-are-typed-a.md).

## Context

The user wants bots like Grok's: in a chat about a new feature you write "@Moe implementa isso" and the bot answers right there, without leaving the conversation. This replaces the larger design of #494 (modules, workspaces, helpers), which stays out of scope here. ADR 0007 says only the orchestrator decides which cards exist, and the rails of ADR 0006 and 0067 (WIP limit, lease, gates, reviewer, serial integrate) apply to every card. A bot must not become a second door onto the board.

## Decision

1. **A bot** is a name, an avatar (a letter or an emoji; animated avatars come with #626), an agent profile (engine and account, ADR 0018; none = the conversation's own), its own instructions and a tool set. They are stored as the typed setting `bots` (a JSON list, ADR 0058; the snapshot publishes it). At most 12 custom bots; names are unique, without spaces. Settings (⌘,) lists each bot with the engine and account its replies spend.
2. **Two bots are built in** and cannot be edited: **Moe** (code and orchestrator; the default, first in the popup) and **Fujoshi** (conversation only). A bot the user creates talks only, unless the user turns on "orchestrator access".
3. **"@Bot text" at the start of a message** in any conversation (a normal chat or a harness session) makes the bot answer in that conversation. The Host runs a hidden helper session for the bot (role `side`, reused per conversation and bot), gives it the conversation so far (`transcript_context`, cut at the #566 limit) and the bot's instructions, and when its turn ends puts its words in the conversation as `Item::BotReply { bot, name, avatar?, text }`, drawn with the bot's name and avatar. A message without "@", or with attachments, goes to the conversation's own agent as before; nothing existing changes.
4. **Moe hands implementation to the orchestrator.** Moe's helper never creates a card: told "implement X", it sends the project's orchestrator session (`send_message`, session "orchestrator") a title and a spec drawn from the conversation, and the orchestrator files the card (ADR 0007, then the rails of ADR 0006 and 0067 as for any card).
5. **Tools go through the existing role check** (`check_role`, ADR 0053). A helper's MCP role is `bot` (Fujoshi and custom bots: no board tool, no `send_message`) or `bot-board` (Moe: `send_message` allowed). Both refuse `board_add`, `board_move`, `spawn_worker`, `start_session` and the other tools that write the board, other sessions or the app. The conversation's own roles are unchanged.
6. **Bots talk to each other.** A reply with a line starting "@Other ..." asks that bot, at most 3 hand-overs after one message of the user, and never the same ask three times (the loop guard of #560, `LoopGuard`). The chain ends with a note in the conversation.
7. **Storage is additive:** `Item::BotReply` is a new transcript variant (golden fixture for it only); the avatar is optional with a serde default. No field of an existing variant changes.

## Options

- The bot as a role of the conversation's own session: rejected, one agent process has one engine, account and tool set, and the answer would pollute the agent's context.
- A new sidebar session per "@": rejected, the answer must appear in the same conversation.
- The Moe bot filing cards itself (superseding ADR 0007): rejected, it would open a second door to the board next to the orchestrator that triages, merges and splits requests.
- "@" anywhere in the text: deferred; only the start of a message is a call, so an e-mail or a path is never a bot.

## Consequences

- Easier: asking for work from inside a conversation; a persona per task. The card still has one author, the orchestrator.
- Harder: each "@" spends a second agent's quota (shown in Settings); a helper is one more hidden session to keep out of lists; with no orchestrator open for the project, Moe can only say so.
- Not done: the daemon's `/v1` wire has no typed command for "@" yet (the desktop shell posts it), and the daemon does not fold agent events for helper sessions yet.
- Before merging, the owner of #494 agrees to the overlap (the bot model); this card sits after #612's mirror-based chat.
