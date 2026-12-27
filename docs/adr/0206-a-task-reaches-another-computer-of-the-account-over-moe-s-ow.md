# A task reaches another computer of the account over Moe's own line, and by ssh only where the person gave an address

Status: accepted
Date: 2026-12-27
Card: MOE-1385

## Context

ADR 0124 runs a task on another machine over the system ssh, to names the person typed in task-hosts.toml. Since MOE-1378 the same computers are in the person's account and Moe already has an authenticated line to each of them, with multiplexed streams, credit and scopes (ADR 0078). The two lists disagree: one says a computer is off while the other uses it, and a computer that is only in the account runs nothing. The line of an account goes through the central server, which is billed by the gigabyte and is an ocean away; a build brings back about a hundred megabytes.

## Decision

We add the stream kind exec: a command, its input, its output and its errors apart, and its exit code. It needs the control scope, the same as a terminal. The program Moe runs itself with gets a subcommand that is called as ssh is (options, target, command); it connects to the local channel of the running Moe, which opens the stream on the other computer. run_task and the gates use it when the target is a computer of the account, and the system ssh when the computer has an address in task-hosts.toml. The list of places of a project is the two lists as one, and a computer that is in both is there once, with its address.

## Options considered

1. Tunnel ssh through a forwarded port of the line: nothing new in the protocol, but it still needs sshd and a key on every computer, so it helps only the machines that already work. 2. A protocol of tasks of its own (send a tree, run, fetch): cleaner on paper, and a second copy of what git, rsync and the script of ADR 0124 already do. 3. A stream of the kind exec and a small program that takes the arguments of ssh and puts the command on it: the script stays as it is, for git and rsync too. 4. Move every task to the line at once: the devbox of today would get slower for no gain.

## Consequences

A computer of the account runs tasks with nothing to configure, also with no ssh server and away from the private network. No device gains a right it lacked. Large results over the account's line are slower and are paid for, so the direct way stays the first choice where there is one; finding it automatically is later work. The exec stream must kill what it started when the stream ends for any reason, and must keep output and errors apart, or git and rsync break. Deploys and migrations still never leave this computer.
