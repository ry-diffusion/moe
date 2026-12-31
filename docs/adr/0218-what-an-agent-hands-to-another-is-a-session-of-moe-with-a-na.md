# What an agent hands to another is a session of Moe with a name, and not a subagent of its own

Status: accepted
Date: 2026-12-31
Card: MOE-1510

## Context

With only the script (ADR 0213) Claude lost its own subagents, and Codex kept its own ones, which nobody sees. An orchestrator could start sessions, but got no answer from them and had to ask again; a worker of a card could start none. The person asked for one thing in the place of two: what an agent hands over is a worker of Moe with no card, and has a name, since the card is told by its pill already.

## Decision

The tool agent, and agent({name, prompt, model}) in a script. The Host makes a session with the role helper: no card, the folder, the branch, the permissions and the engine of who started it, and a name it must have. Its last message is the answer, and the script waits for it by asking once a second; if the script ends first the agent goes on, and its parent is told when it ends. When its turn ends its process goes, and the same name with another prompt takes the conversation up again. It is in the list of the workers, under the one that started it and with the pill of its card. The orchestrator, a chat and the worker of a card may start up to 8 at a time each; a helper may start none, and touches neither the board nor other sessions. When who started them is stopped, they stop. The worker of a card shows its own name before the title, and the code only in the pill.

## Options considered

Keep Claude's own subagents beside the script: they need its tools back, and their work is only a line in the conversation of who started them. start_session with a wait: it is for work of its own, which the person may take over, and a worker may not start it. A worktree for each helper: most of them read, and the ones that write are told which files; work that needs a branch of its own has the board. A tool that answers only when the agent has ended: a call that is open for minutes, through three processes, and nothing to say if one of them stops.

## Consequences

Each helper is a process of its own while it works, about 300 MB, so the limit is low. Two of them in one folder can write over each other: they are told not to, and an edit by exact text refuses what changed. Codex keeps its own subagents too, until it is told to use this one. A helper has the person's connectors, as who started it has.
