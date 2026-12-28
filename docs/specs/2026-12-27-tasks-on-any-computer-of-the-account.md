# Tasks on any computer of the account

Status: asked for on 2026-12-27. Card MOE-1385. It builds on [the central server](2026-12-27-a-central-server.md), on [ADR 0124](../adr/0124-a-run-task-task-can-run-on-another-machine-over-ssh-on-hosts.md) (a task on another machine) and on [ADR 0078](../adr/0078-streams-on-the-websocket-are-multiplexed-with-per-stream-cre.md) (streams).

## The problem

A person's computers are in two lists. One is of their account: a Moe that signed in, which opens on all of their devices. The other is of the tasks: names with an address of `ssh`, typed by hand in `task-hosts.toml`. The same computer is in both, one can say that it is off while the other works, and a computer that is only in the account cannot run a test. In the person's words: "não faz sentido separar os dois agora, porque ainda sim vai rodar o moed", and "o sistema de Devbox vai usar o sistema de remote do Moe".

## What it does

- Every other computer of the account can run the tasks and the tests of a project, with nothing to type and no key of `ssh`: it is chosen where the project says where its tasks run.
- A computer has one name everywhere (asked for on 2026-12-28, cards MOE-1411 and MOE-1415). The person writes it as they like, on the page of the devices or in their account, and the account keeps it: every device and every Moe of theirs shows it. Until they do, it is the one of the list of this computer, or else what the computer calls itself. The tasks, the limits and the place of each project know it by another one, short and with no spaces, which does not change with it (`on=devbox`). Of a machine in no account the name is kept on this computer.
- The menu under the box has two parts, of the same computers (asked for on 2026-12-28, card MOE-1411). "Session owner" is the one whose agent the conversation is: it stays where it began, and another computer opens its own conversations. "Tasks and builds" is where the builds and the tests of the whole project run; with agents at work in it, the change is asked about first, as in the settings of the project.
- The task goes as it does today: the working tree by git, the command there, what it leaves back. Only what carries it is another: a stream of Moe's own line, of the kind `exec`.
- A computer with an address in `task-hosts.toml` keeps it. That way is direct, and the line of the account goes through the server: slower for what a build brings back, and paid by the gigabyte.
- Nothing changes computer by itself: a project stays where it is until the person picks another place.

## What it does not do

- It gives nobody a new right. Who may control a computer already opens a terminal on it; `exec` asks for the same scope, and an orchestrator or a worker still only reaches the computers its project was given.
- It does not deploy or migrate anywhere else: those stay on this computer (ADR 0124).
- A run over this line does not outlive Moe: when Moe starts again here, or the server does, the run fails and says that the line fell. By `ssh` it goes on, as before.
- It does not find the direct way by itself when both computers are on one network. That is for later.

## How anybody checks it

1. Two Moes of one account, with no `ssh` on either: a task of a project runs on the other one, its output arrives as it is written, and its exit code is the one of the command.
2. A megabyte of bytes of every value goes there and comes back the same, on standard output, with something else on standard error.
3. The run is cancelled, or the line falls: the command there ends with everything it started.
4. A device that may only read is refused, and the refusal is in the list of what devices did.
5. The computer leaves the account: it is not in the list any more, and a project that pointed at it says so and runs nothing there.

## Still open

- Whether what a build brings back should wait for a direct way when it is larger than some size.
