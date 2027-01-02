# Where the new conversations of a project start

MOE-1609 and [ADR 0237](../adr/0237-a-project-is-the-same-by-its-repository-and-runs-where-it-was.md). In the code: `moe_core::changes::repository` (the address of a repository with no secret in it), `moe-host/src/repository.rs` (what each computer says of its projects, and when the person chose it), `moe-ui/src/twins.rs` (the groups, the choice and what waits).

## A project

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| alone | the lists of two machines come | joined | each has one project of the same repository | one row, in the list of the machine where it runs, with the conversations of both |
| joined | a machine leaves the window, or the address of its repository changes | alone | no other machine has it | each has its own row |
| joined | the person picks another machine | joined | that machine is connected | the row goes to its list; new conversations start there; the ones there are stay |

A project with no repository, or with two copies on one machine, is always alone. With no choice it runs on the computer of the window.

## A conversation asked of a machine that is off

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| none | the person starts a conversation | writing | the machine of the project is not connected | the form says which machine is off and asks what for |
| none | the person starts a conversation | started | it is connected | as always |
| writing | Wait | waiting | there are words | it is in the list, under its project, and is kept between runs |
| writing | Run here | started | another connected machine has the project | it starts there; where the project runs stays as it was |
| writing | the form closes | none, or waiting when it was waiting | | nothing starts |
| writing | something else opens over it | writing | | the words are there when the person asks for the same project again |
| waiting | the machine is connected and lists the project | sent | the person is not looking at it | the conversation starts there with the words |
| waiting | a press on it | writing | | with its words |
| sent | the machine says it started | started | | a notice says so; the person stays where they are |
| sent | a press on it | sent | | nothing: what left is not changed |
| waiting, sent | the machine leaves the account | waiting, failed | | it stays in the list of the window's own computer, by the name the machine had |
| sent | it is refused, or the connection falls before the answer | failed | | it stays with its words, and does not try again by itself |
| sent | the window closes | failed | | it may have started: the person says whether it goes again |
| failed | Try again | waiting | | |
| waiting, failed | Discard | none | | |

The window keeps what waits, a browser too, and the newest choice it ever saw of each repository. So when Moe opens with that machine already off, a new conversation still waits for it, and the project has its row where it is known until the machine is back.

It never goes to another machine by itself. An event that is not here changes nothing.
