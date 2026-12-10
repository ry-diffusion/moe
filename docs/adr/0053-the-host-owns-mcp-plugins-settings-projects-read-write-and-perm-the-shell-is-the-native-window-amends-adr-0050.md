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

## Options considered

Add `Change` variants for projects, plugins and permission rules now: rejected, as in ADR 0051, no listener needs them before the host is an actor (#454). Move the MCP socket and `McpStep` to the host: rejected, they are async steps that spawn and wait; they move with #454. Keep the re-exports until #454: rejected, the card says the shell is only the shell after this change, and a `moe_host::` path says where code lives.

## Consequences

`moe-host` owns the decisions and their tests; a daemon can reuse them. The shell's `app/{mcp,plugins,projects,perm,read,write,settings}.rs` shrink to spawn-and-show code. A new module in the host is reached by its own path, so a reader can tell the layer from the import.

## Measurements

The worker did not restart the user's Moe and did not run a second instance (single data dir), so it measured nothing at runtime. The orchestrator records the numbers after the restart. Required levels: startup screen about 0.9 s, idle CPU about 1% with an agent working, quit under 0.5 s.

| | Startup | Idle CPU (agent working) | Quit |
|---|---|---|---|
| Before (ADR 0050 baseline) | ___ | ___ | ___ |
| After (#453) | ___ | ___ | ___ |
