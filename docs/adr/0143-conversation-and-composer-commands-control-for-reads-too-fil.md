# Conversation and composer commands: control for reads too, files before conversation, folders only inside a session

Status: accepted
Date: 2026-12-24
Card: MOE-1150

## Context

Stages 3 and 4 of the Rune app need 22 commands the protocol did not have (card #1150, docs/research/moe-actions-map.md rows C4 to C19, P5 to P18 and S15), and `list_dir`, which was in v1 and nobody answered. ADR 0141 set the mold for stage 2: one Host path for the window's process and the daemon, a typed reason on every refusal. ADR 0064 gives a paired device control by default and keeps settings local. Several rules still lived in the current app's window: what a queue action does, `/clear`, a retry, a rewind. The rewind went on with the conversation when the files failed, and only the log said so. The map left open whether `/remember` may come from a device.

## Decision

1. The commands live in `moe-host/src/client_talk.rs`, beside `client_write.rs`, and end in the functions the current app ends in. The queue action, `/clear`, the retry, the suggestion and the rewind moved from the window to the Host; the window calls the same functions.
2. Every new command needs `control`, the reads too, and `list_dir` goes from `read` to `control`: they show folder names, logs, accounts and machine names a `--read` device never saw. The change of `list_dir` takes nothing away, because it only ever answered `not_available`.
3. Only on the host itself: `set_task_place` (a project setting), `remember_rule` (it writes the project's memory, which every later agent obeys) and `open_artifact` (it opens on the host's screen, like `open_folder`).
4. `rewind_session` with files: the checkpoint must exist, the agent stops, the files go back, and only then is the conversation cut. A failed restore checks the safety backup out again, answers `files_not_restored` and leaves the conversation as it was. The agent stays stopped; the next message resumes it. What is sent while the files go back waits in the queue and goes after, and a second rewind meanwhile is refused.
5. `list_dir` lists only inside the folder of a session the Host holds. The path is absolute, has no `..` and no `.git`, and its canonical form must be the same relative place under the canonical root, so any link below the root is refused, even one that leads back inside. Entries are names, without what git ignores; a link shows as a file.
6. `get_composer` is one read for what the composer shows of a session: queue, engines, models, accounts, mode, "/" commands, suggestion, sleep and waits. `edit_message`, `rewind_session` and `act_on_queued` with `edit` share one answer, `draft`, whose images the Host keeps for the `send` that names them.
7. `list_places` has no write for the session's place: a session runs on the Host that gets `new_session`, so choosing the place is choosing the connection. Only the tasks' machine is stored.
8. A task is read and cancelled through the session that started it; another session's task is `task_not_found`, and Moe's own checks are not cancelled here.

## Options considered

Optional fields on the existing commands (`fork_session` with an index, `new_session` for the model): an older Host ignores a field it does not know and would fork the whole conversation, or do nothing, and say it was done. A new command is refused as unknown instead.
Reads open to `--read` devices, as in stage 2: they carry more than the conversation, and widening later is easy while narrowing is not.
`list_dir` in listed projects without a session: a wider reach than the rule the card was given; a session is one command away.
Following links that end inside the root: safe at the moment of the check, but a second rule to get right for no use the composer has.
One read per part of the composer: seven round trips to draw one bar.

## Consequences

The Rune app can draw stages 3 and 4 through the protocol alone, and the current app tells the user when a rewind's files failed. A `--read` device cannot list tasks or search inside a conversation on the Host. The composer read is not pushed: a client asks again when the session changes. Known limits: a restore that fails half-way leaves in the folder a file that only the checkpoint had (the backup ref has everything else). A session's folder that is itself the user's home makes the home listable to a control device, which can already start a terminal there. Still missing: `new_session` with no window (stage 4), a task in a terminal tab (stage 6).
