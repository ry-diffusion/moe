# The Host owns the MCP rules, plugins, settings, projects, read, write and permissions; the shell is the native window (amends ADR 0050)

Status: accepted
Date: 2026-12-10
Card: #453

## Context

ADR 0050 split the code into `moe-ui`, `moe-host` and the shell `moe`, and left almost all logic as `impl Moe` over `Context<Moe>`. Cards #450 to #452 (ADR 0051, 0052) moved sessions, cards, leases, integrate, Autopilot, the council, the coordinator and the consequences gate to sync `impl Host` methods that return outcome values. Card #453 is the last step of that move: the sessions MCP, plugins, settings, projects, the read and write commands and the permission rules. It also drops the temporary re-exports that let the shell keep writing `crate::store::read`. As in #451 and #452, the orchestrator decided that sync decisions return values, no `Change` variants are added for them, and async stays on `cx.spawn` until card #454 moves it to the Runtime.

## Decision

1. **Decisions live on `Host` and are sync.**
   - `perm`: `load_rules`/`save_rules`, `rule_answer`, `auto_answer`, `answer_permission_by_council`, `Host::rule_check`, `apply_rule_answer`, `set_perm_rules`. The permission rules keep the `perm_rules` key and format.
   - `projects`: `Host::{projects, worktrees, project_icons}`, `add_project`, `remove_project`, `plan_new_project` (`NewProjectAction`), `rename_project`, `set_project_icon`, `project_name`, `project_icon_file`, `icon_begin`/`icon_found`, `worktrees_found`, and the git facts (`resolve_icon`, `list_worktrees`, `git_changes`, `local_branches`).
   - `mcp`: `authenticate_call`, `check_role`, `is_deferred_tool`, `project_of`, `session_info`, `resolve_session`, `list_sessions_data`, `session_data`, `may_dismiss`, `publish_artifact`, `transcript_tool` (`update_plan`, `mark_chapter`, `wrap_up`). The role guard and the token check are the same code as before.
   - `write`: `delivery_how`, `sender_label`, `stop_target`, `start_target`, `name_new_session`, `apply_new_session_choices`, `answer_plan` (`AnswerPlan`), the image stash (`stash_image`, `take_stashed`), and the mapping of refusals to protocol codes. The sessions MCP and `Command` share them, so one door cannot drift from the other (#347, #348).
   - `read`: `read_command`, `unloaded_target`, `card_view_of`.
   - `plugin_glue`: `plugin_tick`, `plugin_send_ok`, `plugin_action`, `set_plugin_enabled` (enabling is still the approval of the permissions the card lists, ADR 0015), `card_target`, `decision_text`.
   - `board`: the board snapshot (`build_board_snapshot`), `apply_board_snapshot` (returns what the hub must publish), the plan limits cache (`limits_for`, `limits_begin`, `fetch_limits`, `apply_limits`).
   - `settings`: `keep_awake_tick`, `set_perm_mode`, `set_choice`, `set_level`, `set_agent_unstarted`, and the checks of the settings write commands.
2. **The shell keeps what needs GPUI:** `cx.spawn`, the MCP socket listener and its background steps, repaint, saving the UI settings, toasts, dialogs and the settings window. `Moe` now only reads and writes the fields that are view state.
3. **The re-exports are gone.** `main.rs` no longer declares `use moe_host::{store, session, ...}`; `crate::platform` and `crate::orchestra` no longer glob-export the host's items; `app` no longer re-exports plugin, queue, snapshot or session helpers. The shell names `moe_host::...` explicitly.
4. **Behavior is unchanged.** The #343 tests, `host_runs_without_gpui`, the no-gpui tree test, the #347/#348 MCP-versus-Command parity tests and the lease round trip pass on every commit. One test follows the code: `session_info_is_session_json` in `moe-proto` reads `moe-host/src/mcp.rs` now, because `session_info` moved. It checks the same invariant.

## Final layout

| Part | Holds |
|---|---|
| `moe-host` | `Host` (the state: sessions, cards, plugins, rules, projects, settings, keep-awake, limits), `Runtime` (the executor thread), `Changes`/`Change` (change notifications), every `impl Host` above, the store on moe-io, the orchestra (gates, integrate, leases, autopilot, council, coordinator, consequences), and the OS glue. No `gpui` (proved by `tests/no_gpui.rs`). |
| `moe-ui` | The wasm-safe views' building blocks and the platform trait. |
| `moe` (shell) | The window, tray, menus, keep-awake wiring, notifications, terminal and design panels, the views, the settings window, and the `Moe` entity with the view state. It reaches the host in process, through `Transport::InProcess` and the `Hub`. |

What is still `impl Moe` and why: the code that spawns on `cx`, waits for a task and then applies a result (`orchestra/*`, `app/send.rs`, `app/connect.rs`, the MCP listener, the pickers). Each of them calls a sync `Host` method for its decision. Card #454 moves those `cx.spawn` sites onto the Runtime. `app/sleep.rs` (the sleeping agents) was not on this card's list and stays in the shell, except the two lookups `keep_awake` needs.

## Settings keys added later

| Key | Card | Holds | Default |
|---|---|---|---|
| `sidebar_layout` | #735 | How the sidebar groups and orders the projects: `pinned` (+ `pinned_folded`), `groups` (each `name`, `projects`, `folded`), `ungrouped` (the order of the rest, + `ungrouped_folded`) and `opened` (projects with no recent session that the user opened by hand). Projects are named by the folder string the Host stores. | Absent or malformed: the flat list of before. An untouched layout is not written, so the saved bytes of older files do not change. |

The Host keeps it (`Host::sidebar_layout`, published in the snapshot) and saves it with the other settings; the shell only sends `LayoutOp` edits (`ShellActions::edit_layout`). A remote client reads it from the additive, optional `layout` field of `ProjectsReply` (left out when untouched; golden `reply_projects_layout`), so both see the same organisation. `collapsed` keeps meaning "folded by the user"; a project with no recent session starts folded unless it is in `opened`.

## Options considered

Add `Change` variants for projects, plugins and permission rules now: rejected, as in ADR 0051, no listener needs them before the host is an actor (#454). Move the MCP socket and `McpStep` to the host: rejected, they are async steps that spawn and wait; they move with #454. Keep the re-exports until #454: rejected, the card says the shell is only the shell after this change, and a `moe_host::` path says where code lives.

## Consequences

`moe-host` owns the decisions and their tests; a daemon can reuse them. The shell's `app/{mcp,plugins,projects,perm,read,write,settings}.rs` shrink to spawn-and-show code. A new module in the host is reached by its own path, so a reader can tell the layer from the import.

## Measurements

Measured by the worker on debug builds, never touching the user's running Moe: each run is a separate process with `HOME` and `MOE_SOCK` pointed at a throw-away directory (its own data dir, empty database, no sessions, no projects), launched one at a time. "Before" is the develop head `164ddd4` built in its own folder; "after" is this card's head. Startup is the time from launch to the `startup screen done` log line; idle CPU is the process's CPU time over 30 s starting 10 s after that line; quit is the time from SIGTERM to exit (the menu's Quit was not driven, so this is the signal path). Three runs each, listed in order; the first run of each is cold (first launch of a fresh data dir and of a fresh binary).

| | Startup (s) | Idle CPU, no agent (%) | Quit (s) |
|---|---|---|---|
| Before (`164ddd4`) | 3.26, 1.36, 1.30 | 0.53, 0.23, 1.27 | 0.02, 0.01, 0.03 |
| After (#453) | 2.66, 1.20, 1.27 | 1.33, 1.30, 0.43 | 0.02, 0.02, 0.02 |

Reading: warm startup is about 1.2 to 1.4 s in a debug build on both sides (the 0.9 s target is the release build's beat, and the splash holds at least 900 ms by design); idle CPU is around 1% on both and the spread between runs is as large as the difference between them; quit is far under 0.5 s. The move shows no regression within that noise. Not measured: a release build, a populated database, and an agent working (that needs real sessions and the user's accounts, which a throw-away data dir cannot have).
