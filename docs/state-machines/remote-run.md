# A run on another computer

Card MOE-1035, [ADR 0209](../adr/0209-a-task-on-another-computer-outlives-the-line-and-the-line-is.md). The code is `script`, `starts`, `FOLLOWS`, `ENDS` and `STOPS` in `crates/moe-host/src/run_task/remote.rs`. A task (`run_task`) and a gate on another machine are both one of these. The line is `ssh`, or Moe's own to a computer of the account (`run_task/line.rs`); neither changes anything here.

What the run is, is kept at the other computer, in `~/.cache/moe/runs/<project>[-<slot>]`: `pid`, `out` (all it said), `exit` (once it is over) and `seen` (when somebody followed it last).

## The run, at the other computer

| State | Event | Next | Condition | Effect |
|---|---|---|---|---|
| none | this computer starts one | runs | | what is still there of the run before is stopped, then the commit is checked out and the command starts in a process group of its own |
| none | this computer starts one | none | the checkout fails | the run fails with what git said |
| runs | the command ends | over | | its code goes to `exit`, and what it left running in its group is killed |
| runs | it is followed | runs | | `seen` is now, every few seconds |
| runs | nobody follows it for 180 s (`GRACE`) | over | | stopped; `exit` says `gone`, and `out` says why |
| runs | a cancel here, or nobody holds the script's stdin any more | over | the line is there | stopped at once, with no `exit` |
| runs | the computer restarts, or something kills it | over | | no `exit`, and nobody with that `pid`: `gone` |
| over | this computer starts another | runs | | the files of this one are deleted |

## Who follows it, here

| State | Event | Next | Condition | Effect |
|---|---|---|---|---|
| follows | something is said there | follows | | it goes to the log, and is counted |
| follows | it is over there | ended | all it said has come | its exit code is the run's |
| follows | the line falls | asks | | "the line fell" goes to the log, the first time only |
| asks | it still runs | follows | | from the byte after the last that came |
| asks | it is over | follows | | the same, for what was left to come |
| asks | `gone` | ended | | 255: the code was not judged |
| asks | no answer | asks | for less than 600 s (`GIVES_UP`) | again after 5 s |
| asks | no answer | ended | for longer | 255 |
| any | the run is cancelled | ended | | the other computer is told to stop it |

A gate that is killed with its whole process group (`gate_holder::kill_group`) has nobody left to say so: its run goes on there until `GRACE`, or until the next one in the same slot.
