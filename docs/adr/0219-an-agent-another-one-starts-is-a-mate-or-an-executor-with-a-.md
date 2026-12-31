# An agent another one starts is a Mate or an Executor, with a person's name and a contract that Moe holds

Status: accepted
Date: 2026-12-31
Card: MOE-1522

## Context

ADR 0218 made what an agent hands to another a session of Moe with a name, which was its task. ADR 0046 gave the worker of a card a persona, out of five. Two things were missing. A person could not tell who is who at a glance, nor call them. And "change only what you were asked to" was a sentence in a brief: the agent had all the permissions of who started it, in a folder it shares.
The whole of it is in docs/specs/2026-12-31-executors-and-mates.md.

## Decision

Moe has two kinds of agents that another one starts. An Executor carries out one card, in its own copy and branch. A Mate does a part of the work of who made it, in the same folder. The roles in the database stay `worker` and `helper`. Both have a person's name, drawn from a list, that nobody alive in the project has.
Each has a contract: `files`, the files and folders it may change, and `never`, rules of what it never does. A Mate with nothing said may change no file; an Executor may change all of its copy. Moe holds the contract at each step, before the permission mode and the rules of the person, in bypassPermissions too. Two Mates of a folder never have the same file at work. A Mate gets at most what who made it has. Only who made it and the person change it; a message gives nothing.
What Moe cannot hold it says it only tells, on the screen and to the agent. On a Linux with no bubblewrap the shell is refused to who has a contract, and does not run open. The branch of an Executor is compared with its contract before the card goes to validating, whatever engine wrote it.

## Options considered

A Mate that starts with all of the folder: it is what there was, and nobody writes the files down when nothing asks for them.
A reading of the command instead of a sandbox: a script kept in a file says nothing of what it writes.
Running the shell open on a Linux with no bubblewrap, with a warning: the contract would be worth nothing there and look as if it were.
The task list, the lead and the shared permissions of Claude Code's agent teams: the board is that list already, and shared permissions are what the contract is for.
A tool `contract` of its own: `agent({name, files})` with no prompt does the same.

## Consequences

Scripts that call `agent` for something to be changed now have to say `files`. An agy has its own tools, so its contract is only told until it hands over. It stops mistakes and shortcuts and is no wall against a program that wants out. The shell is held by MOE-1537, which is not done: until then its line says "only told".
