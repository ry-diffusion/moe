# A run_task task can run on another machine over SSH, on hosts the user listed (amends ADR 0116)

Status: accepted
Date: 2026-12-21
Card: #455

## Context

Card #455 asked for named project commands that run here or on a remote machine. ADR 0116 since made the named commands: declared tasks, queues, a detached runner, logs and notes. What is missing is the place. This Mac is short of CPU and disk (load over 80, 3 GB free) while a Linux box sits idle. The user's ~/.ssh/config also names production servers, so an SSH alias alone must not be enough to run there. Moe's repository is public: no host name or address may be committed.

## Decision

1. A task may say `on = "<name>"` in .moe/tasks.toml, and run_task takes `on` (a name, or "local" to force this machine). The caller's `on` wins over the task's.
2. A name counts only when the user listed it in `task-hosts.toml` in Moe's data directory (`devbox = "user@host"`). That file is the opt-in and holds the address; it is never in a repository. A name asked for by the caller that is not listed is refused; a name declared by the project that is not listed runs here, and the log says so, so a committed `on` works for people without that machine.
3. Deploys and migrations never run remotely. Permission rules are read for the command and also for `ssh <name> <command>`: a Deny on either refuses.
4. The code goes by git over the system ssh (BatchMode, no password): the runner writes the working tree (tracked and untracked files, not ignored ones) as a commit with no parent, through a temporary index, and pushes it to a repository under ~/.cache/moe/tasks/<project> on the host, which checks it out in place. The user's index, branches and hooks are not touched and the history is not sent. Unchanged files keep their times and ignored files stay, so the remote build stays warm.
5. One directory per project and host, and one run at a time in it: the run waits in the queue `remote-<host>-<project>` (cap 1) instead of the queue of its kind and the heavy queue, since it costs this machine nothing.
6. The remote command runs in a login shell in its own process group while the runner holds its stdin open. When stdin closes (a cancel, a dead runner, a lost link) the group is killed there.
7. Log, progress, summary, notes and the task card are the ones of ADR 0116; the record gains `host`.

## Options considered

Running through moe-daemon's /v1: needs the daemon installed and paired, and a new exec command in the protocol, for what ssh already does; it can become a second transport later. Any alias of ~/.ssh/config: rejected, it holds production hosts. rsync: does not delete files listed by --files-from and macOS ships openrsync; git sends exact deltas and handles deletions. Pushing HEAD with its history: 160 MB on the first run and it sends history nobody asked to send. One remote directory per card: a cold target of many GB each.

## Consequences

Builds and tests can leave this machine with one line. Limits: ignored files (.env, node_modules) do not go, so a project that needs them sets them up on the host; submodules and Git LFS files are not sent; the host needs git, bash and the project's toolchain; the remote runs one task per project at a time; files the task makes stay there. Gates still run here. Next: gates on a host, artifacts back, a Settings page for the hosts. Rollback: remove `on` and the hosts file; ~/.cache/moe/tasks on the host can be deleted.
