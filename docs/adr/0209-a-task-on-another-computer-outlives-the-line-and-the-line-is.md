# A task on another computer outlives the line, and the line is taken up again

Status: accepted
Date: 2026-12-28
Card: MOE-1035

## Context

ADR 0124, item 6, ties the command on the other machine to the stdin of one ssh: when that closes, by a cancel, a dead runner or a lost link, the group is killed there. It leaves nothing behind, and it also ends an hour of tests when the line falls for two seconds (seen on 2026-12-23, exit 255). Since ADR 0206 a computer of the account is reached over Moe's own line, which falls each time Moe starts again here. The person asked for a run that goes on, and named tmux.

## Decision

The command starts there in a process group of its own, with its output, its exit code and its process number in files (~/.cache/moe/runs/<project>[-<slot>]), and the ssh that started it leaves. Another one follows the output from a byte onwards. When it falls, the script here asks whether the run is over and follows again from the first byte that did not come, so nothing is lost or said twice; it gives up after 10 minutes with no answer. This replaces item 6 of ADR 0124; the rest of it stands.
A run is still never left alone for long: a cancel, or nobody holding the script's stdin, stops it at once while there is a line; the machine stops by itself one that nobody followed for 180 seconds; and a new run in the same slot first stops what is there.
The states are in docs/state-machines/remote-run.md.

## Options considered

tmux or screen: one more program that each machine must have, and a terminal in the middle, which rewrites the output the progress is read from. systemd-run: only Linux, and only with a user session. ssh with ControlPersist: the master falls with the network too. The daemon of Moe there: not every machine has one, and the way must be the same for ssh and for the line of the account.
Kill it at once when the line falls, as before, and run it again: the hour is lost, and a gate says nothing about the code.

## Consequences

Three connections for a run instead of one (start, follow, ask), some tenths of a second each. The output is kept twice while the run goes on: there until the next run of the slot, here in a temporary folder.
A gate that is killed with SIGKILL has nobody left to stop its run there, which goes on for up to 180 seconds, or until the next one in its slot.
Tried on 2026-12-28 with a machine in a data centre: the line was killed twice in the middle, and all 40 lines came once.
