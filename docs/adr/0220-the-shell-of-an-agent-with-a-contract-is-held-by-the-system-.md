# The shell of an agent with a contract is held by the system's sandbox, and refused where there is none

Status: accepted
Date: 2026-12-31
Card: MOE-1537

## Context

A contract (ADR 0219) says which files an agent may change. Moe holds edit() and write() itself, but a command of the shell can change any file, and what it changes cannot be known by reading it: a script kept in a file says nothing of what it writes.

## Decision

The same `bash -c` of an agent that has a contract is started by `sandbox-exec` on macOS and by bubblewrap on Linux. All writing is closed, and then the files of the contract, the temporary folders and the caches of cargo and npm are opened. Reading stays free. `.git` is closed to a Mate. The worker of a card may write what a commit on its own branch needs; hooks and the configuration of git stay closed. Where the system cannot hold it, a Linux with no bubblewrap or one that refuses user namespaces, and Windows, the shell is refused with the reason and what to install. The arguments of a task are plain words for who has a contract, in every permission mode. Who has no contract runs as before.

## Options considered

Reading the text of the command: any script hides what it does. An open shell with a warning where there is no sandbox: the contract would look held and not be. A setting that turns it off: it would be that open shell; who has no contract is the way back. A container: too slow to start for each command, and it has none of the person's tools.

## Consequences

What a task of the project does is still not held, nor a program that was already running. The folder of the branches of the cards is one, so a worker can write the branch of another card. With one file in the contract and not its folder, `sed -i` fails and edit() works. A worker with a part of the files cannot merge or rebase when that changes other files. Apple calls `sandbox-exec` deprecated: when it goes, the shell is refused on a Mac until there is another way.
