# Moe's own build uses the project's environment: a task may need another one first and bring files back (supersedes ADR 0147; amends ADR 0124, 0132 and 0134)

Status: accepted
Date: 2026-12-24
Card: MOE-1174

## Context

The user chooses per project the machine its tasks run on (ADR 0134). Moe's own repository went around it: a script of its own did ssh, git push and rsync (ADR 0132), a task named the machine in its command, and Autopilot read that name from the task and ran the bundle outside the queues (ADR 0147). The missing pieces were that nothing a remote task writes came back (ADR 0124), and that one command could not be half remote and half here.

## Decision

1. `outputs` in .moe/tasks.toml lists files and folders that are copied back, by rsync over the same ssh, after a run that ended well on another machine. They come from the folder of the slot the run held (ADR 0148). They are relative to the checkout, without `..`, and only letters, digits, `_ - . /`; symbolic links are not copied. A missing output fails the run. On this computer nothing happens. The build also learns the checkout it goes back to (`MOE_LOCAL_TOP`, `MOE_GIT`), because there the commit has no history.
2. `needs = "<task>"` runs that task first, with the same args, as a run of its own that goes where that task goes; one step only. The Host resolves both when the run is asked for, so environment, hosts and permission rules apply to both and a refusal is immediate. The needed run holds its own queues, the one that needs it holds none meanwhile; it fails or is cancelled with it. The command then starts with `MOE_PREBUILT=1`.
3. Moe's `mac-build` task has no `on`: it follows the project's environment, and scripts/mac-build.sh is a plain cargo build on a Mac or the cross build of ADR 0132 on Linux. It leaves the binaries in target/mac-build. `bundle` needs it, is `on = "local"`, and assembles, signs and swaps the app as before (ADR 0147). No machine name is in the repository. `bundle-remote` stays as an alias for one cycle.
4. Autopilot's rebuild is the `bundle` task in the `run_task` queues: it is in the status, and a run with no session and no card is listed in every tasks item, where it can be cancelled. With `run_task` off, or without the task, it runs the script here.
5. A machine chosen for the project and not listed refuses the run, as for any task (ADR 0134): the rebuild fails and says so, and the previous app keeps working.

## Options considered

The bundle script calling run_task itself: there is no command line for it, and the run would be hidden inside another. One task that compiles remotely and assembles here: `on` is per run, and the split is what keeps signing on the Mac. tar over ssh for the outputs: sends the whole binary every time, rsync sends the difference.

## Consequences

Other projects can bring build results back with one line. The machine needs rsync, and what ADR 0132 lists. Its cargo target is now the project's task folder, so the first build after this is cold, and ~/.cache/moe/mac-cross/src and out can be deleted (the patch folder is still used). The rebuild waits in the queues at a worker's priority, no longer ahead as an integrate. A Moe from before this change ignores `needs` and compiles here, because `MOE_PREBUILT` is not set.
