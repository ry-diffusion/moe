# 0187. The conversation reads like a page, and what the agent delivers is reviewed beside it

Status: accepted (2026-12-26). Card MOE-1287. Builds on 0183 (Material 3 Expressive) and 0184 (one interface for every width).

## Context

The interface had one look and two habits: a conversation to read, and pieces the agent makes that opened in a pane like any other. The person asked for the calm of Claude's conversation and for the way Antigravity treats what an agent delivers, with one identity: Material 3 Expressive in the colours of Oxocarbon.

## Decision

- The box is only for writing: what is attached, the words and what sends them. All the rest is in one row under it: where the conversation runs at its start, and what runs it (the model, the mode, how full the window is) at its end. Both references have those in the box, and the first version here had them too: with the row under it there were two bars for one thing, and the person asked for one.
- The panes beside a conversation are sheets: rounded, on a tone of their own, with the page showing between them. Their tabs are pills.
- A deliverable has its own box under it, as clean. A comment goes to the agent with the name of the deliverable before it, and "Go ahead" says that it is approved, with what was written if there is any. Both are messages of the conversation, so any engine understands them and the history has them.
- The top of a page is an app bar with two lines, what is on screen and what it is of, and floating toolbars at its end. Over a conversation the bar blurs what passes under it, and lets go of it little by little instead of at a line.
- Each plugin has its own button there, with the icon its manifest says (`icon` in `plugin.json`) or the first letter of its name. A press does the one thing it has, or shows all that it has.
- A message that waits shows its pictures: the Host names them in the queue, and gives them before they are in a conversation.
- When a turn ends, one line says how many files it changed, how many lines came and went, and opens the changes.

## Options

- Comments on a line of a deliverable, as in a document: it needs a place for each comment and an answer to each; the box comes first.
- An approval that the engine knows as such: each engine has its own, and none has it for every kind of deliverable.

## Consequences

Both references were looked at only in public pages and pictures; no name, mark or drawing of theirs is here. The previous interface does not get any of this.
