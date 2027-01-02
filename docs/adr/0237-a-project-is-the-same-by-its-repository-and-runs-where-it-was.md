# A project is the same by its repository, and runs where it was chosen last

Status: accepted
Date: 2027-01-01
Card: MOE-1609

## Context

A window is on every machine of the person at once (ADR 0233). A project that is on two of them had two rows, and a new conversation started on the machine of the row that was pressed. The person asked for one Moe: each project in its place, and new conversations born there. A project was only the path of its folder, which is another on each computer.

## Decision

**What a project is.** Two projects of two machines are the same when the address of their `origin` is: `server/owner/name`, with no scheme, port, user, password or `.git`. Each Host says it in `ProjectsReply.repositories`. With no address, with another one, or with two copies on one machine, they are never joined, whatever their names and folders are.

**Whose the choice is.** The machine that was chosen keeps it: `RunProjectHere { project, at }` stores when the person chose it, and `ProjectsReply.chosen` says it. The newest among the machines with that repository holds. So there is one write, to one machine, and no machine has to know how another one is called; a phone and a window that see the same machines see the same place. A window that does not reach the chosen one goes by the newest choice it ever saw, which it keeps between runs; one that never saw it goes by what it does reach. The one who chooses writes a time after every other it knows, because two clocks do not agree. With no choice, it is the computer of the window.

**What it changes.** Only where new conversations start. The ones there are stay, and say where they run. The board, the documents and the orchestrator are still of each machine: the row opens the ones of the machine where the project runs.

**Where the tasks run** (`SetTaskPlace`) needs no change: it is a setting of each machine for its own copy, and by default it is that machine. So the tasks of a conversation follow the project, until the person picks another place for them there.

**A machine that is off.** What the person asks for waits in the window, and starts when the machine is back. It never changes machine by itself: "Run here" is there when another connected machine has the project, and it does not move the project. What may have started is not sent again without the person.

## Consequences

- The choice is for who has the control scope, not only for the computer itself: it comes from a window on another computer, and who may start a conversation there may say that it is there they start.
- Who chooses tells the other windows with `AccountChanged`, which already meant "ask for `ListProjects` again". A time more than a day ahead is refused, or it would be the newest for good.
- What waits is kept by the window where it was written; in a browser, in its `localStorage`, which keeps nothing else of Moe's. Another window does not see it, and it does not leave while that window is closed.
- An address changed by `insteadOf`, or in a file that the config includes, is not followed.
- The states are in [project-place](../state-machines/project-place.md).
