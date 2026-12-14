# Bots: @Moe, @Fujoshi or a custom bot answer inside any conversation (supersedes ADR 0007)

Status: accepted
Date: 2026-12-14
Supersedes: ADR 0007
Card: #616

## Context

ADR 0007 said only the orchestrator creates cards, so asking for work meant leaving the conversation you were having. The user wants bots like Grok's: in a chat about a new feature you write "@Moe implementa isso" and the bot answers right there. This replaces the larger design of #494 (modules, workspaces, helpers), which stays out of scope here. The rails of ADR 0006 and 0067 (WIP limit, lease, gates, reviewer, serial integrate) do not change. A card made from a conversation is an ordinary inbox card and goes through all of them. ADR 0018 already models engine plus account (agent profile), ADR 0058 types settings, ADR 0053 owns the sessions-MCP role check (`check_role`).

## Decision

1. A bot is a name, an avatar, an agent profile (engine and account, ADR 0018; none = the conversation's own), its own instructions and a tool set (`board` or `none`). Bots are stored as the typed setting `bots` (a JSON list of `Bot`, ADR 0058 style; the snapshot publishes it, no protocol command).
2. Two bots are built in and cannot be edited or deleted. **Moe**: code and orchestrator, today's behaviour with the board tools; it is the default (listed first in the popup). **Fujoshi**: conversation, without the orchestrator's tools. The user creates and edits others in Settings (⌘,); a custom bot has the tool set `none` unless the user picks `board`. At most 12 custom bots. Settings shows each bot's engine and account, because every reply spends that account's quota.
3. "@Bot text" at the start of a message in the composer makes the bot answer in the same conversation. The Host starts (and reuses) a hidden helper session for that bot, sends it the conversation so far (`transcript_context`, cut at the #566 limit) plus the request, and when its turn ends puts its text in the conversation as `Item::BotReply { bot, name, avatar, text }`, drawn with the bot's name and avatar. The conversation's own agent is never called by an @ message, and a message without @ goes to the agent as before; no existing conversation changes. An @ with attached images or files goes to the agent unchanged.
4. Tools go through the existing role check. A helper whose tool set is `none` is held to the role `bot`: `check_role` refuses the board tools (board_add, board_move, spawn_worker, start_session, integrate, set_base_branch, board_link_design, spawn_task, restart_app). Moe's helper keeps today's tools; "implement this" is the bot calling `board_add` with a spec drawn from the conversation, so the card enters the inbox like any other (ADR 0006, 0067). This supersedes ADR 0007: the orchestrator is no longer the only door, the rails are the same.
5. Storage is additive: `Item::BotReply` is a new transcript variant (golden fixture for it only); no field of an existing variant changes.

## Options considered

Make the bot a role of the conversation's own session: rejected, one agent process has one engine, account and tool set, and the bot's answer would pollute the agent's context. A new session shown in the sidebar per @: rejected, the user asked for the answer in the same conversation. Parsing @ anywhere in the text: deferred, only the start of a message is a call, so an email or a file mention is never a bot.

## Consequences

Easier: asking for work from inside a conversation; a persona per task without a new session. Harder: each @ spends a second agent's quota; a helper is one more hidden session (role `side`, reused per conversation and bot) to keep out of lists. To do next: remote clients (the daemon's `/v1` wire) have no typed command for @ yet, only the desktop shell calls it; the #494 owner must agree to the overlap before this merges.
