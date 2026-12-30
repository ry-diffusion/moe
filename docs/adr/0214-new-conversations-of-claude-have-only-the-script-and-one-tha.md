# New conversations of Claude have only the script, and one that exists can pass to it

Status: accepted
Date: 2026-12-30
Card: MOE-1472

## Context

ADR 0213 gave Claude `script` as its only tool, behind a setting that was off, and a conversation kept the tools it began with to its end. The person asked for it to be on from the start, and for a way to take a conversation that exists to it.

The doubt was the history: it is full of calls to tools that are gone. Tried with the real Claude Code on Opus and Sonnet, resuming with only the script and then back: both used the tools they had at that moment, at the first try, and remembered the conversation (docs/logbook/2026-12-30-a-code-mode-of-our-own.md).

## Decision

This changes two points of ADR 0213; the rest of it holds.

- The setting is on for whoever never touched it. Who turned it off stays off.
- What a conversation has is its own, kept under its key (`script_only::keep`): a new one takes it from the setting, and one from before the setting has Claude's own tools. The person changes that one in its menu, both ways.
- The change is a field of `SetSessionModel` (`script`), so who may change the model of a conversation, here or from a phone, may change this. The idle agent stops with its history kept, and the next message starts it with the other tools. It is refused while the agent works or has something running in the background.
- The conversation says where the tools changed, with a line of its own (`Item::Chapter`).

## Options considered

- Pass all the old conversations at once: the one that uses a connector of the internet would lose it with no warning, and each would read its history again.
- A new command of the protocol: the same rules as `SetSessionModel` in the policy, the Host and the window, written once more.
- `Item::Migrated` for the line: a later change of engine reads it as the point before which the history is another agent's, and would leave it out of the handoff.

## Consequences

- A new conversation does not reach connectors of the internet, of the claude.ai account or inside of Claude plugins, nor Claude's own subagents, until the person turns the setting off or passes that conversation back.
- The first message after a change reads the whole history again, once: the tools come first in what the model reads, so nothing of it is in the cache.
- Workers and orchestrators that are Claude begin with the script too.
