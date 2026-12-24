# Stage 2 commands of the Rune app: one Host path, a reason on every refusal, settings and deletes only on the host

Status: accepted
Date: 2026-12-24
Card: #1124

## Context

The Rune app speaks only `moe-proto` (ADR 0135, ADR 0138). The lines of section 1 of `docs/research/moe-actions-map.md` marked stage 2 (sessions, projects, notices) had no command: the current app calls the Host directly, and three rules (promote and stop an orchestrator, switch a branch) lived in the window. A refusal carried only a code and an English text, which a screen cannot translate.

## Decision

**Commands.** Eighteen commands and three replies (`markdown`, `branches`, `notices`) join protocol v1. All of it is additive: `PROTOCOL` stays 1 and every older fixture keeps its JSON and its bytes (only the `Debug` snapshots of three show the new empty fields).

| Map line | Command | Answer | Scope |
|---|---|---|---|
| S7 | `rename_session` | `ack` | control |
| S8 | `fork_session` | `session_started` | control |
| S9 | `export_session` | `markdown` | read |
| S11, S12 | `delete_sessions` | `ack` | host only |
| S16 | `promote_orchestrator` | `ack` | control |
| S18 | `open_folder` | `ack` | host only |
| S19 | `add_project` | `ack` | host only |
| S20 | `new_project` | `session_started` | host only |
| S21 | `start_orchestrator` | `session_started` | control |
| S23 | `edit_project` | `ack` | host only |
| S24 | `remove_project` | `ack` | host only |
| S25 | `list_branches` | `branches` | read |
| S25 | `switch_branch` | `ack` | control |
| S28, S29, S30 | `edit_sidebar` | `ack` | host only |
| S30 | `move_session` | `ack` | host only |
| M3 | `list_notices` | `notices` | read |
| M3 | `dismiss_notice`, `act_notice` | `ack` | control |

**Scopes.** ADR 0064 stays in force and is not amended. "Host only" is `Need::LocalOnly`: refused to every paired device, whatever its scope. It covers what is a setting (the project list, names, icons, groups, order), a folder outside the listed projects, the host's own screen, and deleting for good. Opening one of them to a device needs a new ADR.

**Refusals.** `ProtoError` gains an optional `reason`, a closed list (`Reason`) a screen turns into its own words. `code` still says the kind of refusal and `message` keeps the detail (git's own words, for example). An answer is therefore: done, refused with a `code` and a `reason`, or `not_available`.

**One path.** `serve_hub` hands these commands to `client_write.rs` in the Host, in the app's process and in the daemon alike; none goes to the window. Each ends in the function the current app uses. The rules that lived in the window (promote and stop an orchestrator, `git switch`) moved to the Host and the window calls them. Git runs off the actor's thread. The Host saves the project keys itself, replacing only those keys of the stored settings on the writer thread, so it works with no window and loses nothing the window saved.

**Guards.** `delete_sessions` takes full keys only and deletes nothing when one is unknown. A project is named by its exact listed folder. `switch_branch` runs only with a branch git lists, so a client's text is never an option of git. `open_folder` opens only the apps the menu offers. `act_notice` presses only a button the open notice has.

**Notices.** The window tells the Host what is on screen; the Host keeps that and what passed, up to fifty. A client's dismissal or press goes back to the window, which does what its own toast does.

## Options considered

- **A `LayoutRefusal` or refusal type per command**: more types for the same screen code; one closed list is enough, and an unknown reason reads as `unknown`.
- **A new reply `refused`**: every client already handles `error`; a second refusal channel would have to be handled everywhere.
- **Deleting with the control scope**: control is the default on pairing, so a lost phone could erase conversations. Archiving stays available from afar.
- **Serving the commands in the window, as the older writes are**: the daemon would need a second implementation.
- **Moving the creation of an orchestrator out of the window too**: the window shows the new session before the Host answers and applies the model being picked, which must not change now. Both share `coordinator_role`; the two paths become one when the window goes.

## Consequences

- The Rune screens of stage 2 have every command they need, and can say why something was refused.
- No event says that the project list or the notices changed: a client reads them again after its own write. An event can be added later without breaking anything.
- Notices are raised by the window until stage 8, so a daemon with no window lists none, and a press on one of the app's own answers `not_available`.
- A sidebar group is named by its position, as in the current app: two clients editing at once can hit the wrong group. A client reads the layout again after each edit.
- The app version is raised by whoever integrates (CONTRIBUTING.md, ADR 0016): this is a `patch`.
