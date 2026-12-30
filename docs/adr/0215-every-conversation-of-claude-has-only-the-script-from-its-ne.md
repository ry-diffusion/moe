# Every conversation of Claude has only the script, from its next message

Status: accepted
Date: 2026-12-30
Card: MOE-1479

## Context

ADR 0214 left a conversation from before the script with Claude's own tools until the person changed it in its menu. The person then asked for the script to be the main engine of every session. A trial with the real Claude Code had shown that a history full of calls to other tools does no harm (docs/logbook/2026-12-30-a-code-mode-of-our-own.md).

The same day the change was refused to the person with "the agent is working", because something waited in the background. While the question that takes its place was written, a trial showed that what Claude leaves in the background survived every stop of its agent: it leads a process group of its own.

## Decision

This changes two points of ADR 0214; the rest of it holds.

- A conversation of Claude of which nothing was kept passes to the script when a message goes to it (`Host::pass_to_script`), with the line that says so. It waits while the agent works or something of it runs in the background. What the person chose in the menu of a conversation stays, and the setting turned off changes nothing.
- A change with something in the background is refused with its own reason, `WorkInBackground`, and the names. The window asks, and the same command with `stop` goes on. The agent is told in its next message what stopped.
- An agent is ended with every process that descends from it, and not only its group (`ProcessGroup::kill_tree`).

## Options considered

- Change all of them when Moe starts: each would lose its agent and its cache at once, also the ones nobody opens again.
- Change them when their agent starts again by itself: an agent in use may stay for days, and the person would see both kinds without knowing why.
- Keep the refusal and only say the true reason: the person has no way to end what an agent left running.

## Consequences

- The next message to each old conversation reads its history whole, once.
- An old conversation that used a connector of the internet or of the claude.ai account loses it; its menu takes its tools back.
- What left the tree of the agent on purpose (`nohup … &` in a shell that ended) goes on, as before. When the agent dies by itself, what it left has no parent and is not found.
- Codex still has its own tools (MOE-1480).
