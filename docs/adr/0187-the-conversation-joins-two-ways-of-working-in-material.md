# 0187. The conversation reads like a page, and what the agent delivers is reviewed beside it

Status: accepted (2026-12-26). Card MOE-1287. Builds on 0183 (Material 3 Expressive) and 0184 (one interface for every width).

## Context

The interface had one look and two habits: a conversation to read, and pieces the agent makes that opened in a pane like any other. The person asked for the calm of Claude's conversation and for the way Antigravity treats what an agent delivers, with one identity: Material 3 Expressive in the colours of Oxocarbon.

## Decision

- The box has the words over the whole width, and one row under them with what is pressed: attach, model, mode, how full the window is, stop and send. Where the conversation runs stays under the box. A phone shows only the sign of the mode.
- The panes beside a conversation are sheets: rounded, on a tone of their own, with the page showing between them. Their tabs are pills.
- A deliverable has its own box under it. A comment goes to the agent with the name of the deliverable before it, and "Go ahead" says that it is approved, with what was written if there is any. Both are messages of the conversation, so any engine understands them and the history has them.
- When a turn ends, one line says how many files it changed, how many lines came and went, and opens the changes.

## Options

- Comments on a line of a deliverable, as in a document: it needs a place for each comment and an answer to each; the box comes first.
- An approval that the engine knows as such: each engine has its own, and none has it for every kind of deliverable.

## Consequences

Both references were looked at only in public pages and pictures; no name, mark or drawing of theirs is here. The previous interface does not get any of this.
