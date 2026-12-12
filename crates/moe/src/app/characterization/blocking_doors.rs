//! Card #502, conditions of the orchestrator: the shell's door to the Host waits for the actor's mailbox in a handler
//! (`hcall`/`hread`, timeout and a warning past 16 ms). Every door method that waits is a place the UI thread depends on the
//! actor's latency, so the number only goes down; card #505 (the continuations in the actor, Events in the mirrors) takes it to 0.
//! The reads a frame needs are not counted: they come from the snapshot the actor published.

use std::path::Path;

/// Door methods that wait for the mailbox, as of the last commit. Lower it when a commit removes one.
/// History: 230 (#502) -> 181 (#505, posts) -> 172 (#507: the UI's actions await in a spawn; what is left is the lifecycle and the
/// orchestration of #508, the Commands that answer in the same call, and the reads of startup and the ticks).
// #508a: 172 -> 169 (retry and retry_tick on the actor) -> 167 (reattach on the actor).
// #514: 167 -> 166 (models discovered post to the Host) -> 163 (connect on the actor) -> 159 (migrate on the actor).
// #509a: 159 -> 144 (sleep, quota limits and the probe on the actor).
// #509b: 144 -> 134 (startup, ticks, the settings refresh and the mirror on the actor; Done is taken without the mailbox).
// #510a: 134 -> 130 (the minute pass and the lease tick on the actor).
// #510b: 130 -> 127 (the user's move, the resumed worker and the fenced landing are one actor message each; the pick of a session is posted).
// #511a: 127 -> 124 (the council runs whole on the actor: admit, finished and the resume plan; the model calls run off it).
// #511b: 124 -> 119 (consequences on the actor: begin, checked, computed, the unreported notice and the gate, which now answers when the actor has it).
// #511c: 119 -> 114 (integrate on the actor: request, the end, the ADR commits, the cleanup and the running flag, which is read from the snapshot; the result arrives by Done and a toast).
// #512a: 114 -> 110 (the coordinator's notices run whole on the actor: hold_routine, routine_due, take_notices and the queue ids are no door any more; a
// message's delivery (send_system, the images, the prompt) and a migration's end are the Host's, posted, never awaited).
// #533a: 110 -> 104 (the end of a tick runs whole on the actor: the batch toast, bundle.sh, the announce and the restart are decided on the Host; what
// needs the window comes back as UiEffects, and the window's half of "quiet" is posted).
// #533b: 104 -> 103 (spawn_worker runs whole on the actor: the refusals, the gate, the session, the lease, the worktree and the brief; the worker's session reaches the sidebar through the snapshot).
// #533c: 103 -> 93 (the Autopilot tick runs whole on the actor: soon, begin and end, the probes, the decisions per project, the integrate and the spawn;
// the window posts the trigger and shows the UiEffects).
// #534: 93 -> 84 (the reviewer's spawn is the Host's too; the end of a turn runs whole on the actor: turn_done, send_queued and orchestra_turn_end are Host code, so the eight reads and calls the shell
// made in them are no door any more; an orphan turn end from a replay ends on the Host; what the Host connects or reattaches it flushes itself).
// #513a: 84 -> 77 (the plain reads come from the snapshot: role, card, key, projects, limit mode, profiles; the ADR commit is the Host's decision, posted).
// #535a: 77 -> 68 (watch_pr is one Host message and its reply an McpStep::Actor; the check results and their delivery are decided on the Host).
// #535b: 68 -> 65 (the board refresh loop awaits its three messages in the spawn: request, edits, landed).
// #535c: 65 -> 63 (the project's cards come from the snapshot, display only; the board list builds its cards view off the UI thread with the snapshot's sessions).
// #535d: 63 -> 62 (a changed card's board view is built and recorded on the Host, posted).
// #540a: 62 -> 61 (the board snapshot is applied on the Host by the refresh loop, awaited in the spawn; the sync refresh_board is gone).
// #540b: 61 -> 60 (spawn_coordinator and promote_to_orchestrator read the board on moe-io and build its JSON on the Host, answered by a future; start_orchestrator selects the new id when it lands).
// #540c: 60 -> 58 (board_command answers by a future: the user move and the fenced landing are messages awaited in a spawn; the snapshot is checked and applied in one message).
// #540d: 58 -> 57 (cached_card is gone: the gates, the resume, the council and the design tools ask the Host as a message and decide on the answer; board_list reads its cards and WIP off the UI thread).
// #540e: 57 -> 56 (/clear on a coordinator reads the board on moe-io and builds its briefing on the Host, awaited in a spawn).
// #536a: 56 -> 55 (in_worktree is read from the snapshot's worktrees).
// #536b: 55 -> 54 (rename is optimistic: shown at once over the snapshot, posted, taken back if the Host refuses).
// #536c: 54 -> 52 (archive and delete are optimistic: hidden or archived at once over the snapshot, posted, taken back if the Host refuses; the traces of a delete go when it answers).
// #536d: 52 -> 51 (halt is posted).
// #536e: 51 -> 50 (rewind is posted; the composer is filled from the snapshot copy of the message).
// #536f: 50 -> 49 (the side chat reads its fork source from the snapshot).
// #536g: 49 -> 48 (the drag-reorder is posted; the sidebar takes the order from the snapshot).
// #536h: 48 -> 47 (a fork's seed is cut from the snapshot's session).
// #536i: 47 -> 46 (planting a fork's conversation is posted).
// #537 (g3), the doors of this card, counted in host_door.rs (46 wait today; the spec said ~15, they are 21):
//   permissions: door_permission_question, door_apply_rule_answer, door_answer_plan;
//   overturn:    door_overturn_check, door_overturned;
//   agent:       door_is_current_connection, door_observe_agent_event, door_take_agent_event;
//   MCP:         door_read_command, door_delivery_how, door_sender_label, door_start_target, door_stop_target, door_resolve_session,
//                door_list_sessions_data, door_session_data, door_authenticate_call, door_may_dismiss, door_publish_artifact,
//                door_transcript_tool, door_subscribe_changes.
// Not this card: door_edit and door_insert_session (#538), and the 23 that are the lifecycle, the startup reads, plugins, keep-awake and profiles.
// #537a: 46 -> 45 (the council for a worker's permission prompt is one posted message; the question is built on the Host).
// #537b: 45 -> 43 (overturn: the check and the plan are messages awaited in the command's spawn).
// #537c: 43 -> 41 (AnswerPermission is one Host message that decides the plan and applies it, answered by a future; the rule persists on the Host).
// #537d: 41 -> 38 (an agent event is one Host message, awaited by its consumer's task: the connection check, the Host's half and the fold).
// #537e: 38 -> 37 (the change channel is subscribed by a message awaited in the listener's task).
// #537f: 37 -> 31 (a sessions-MCP call is prepared by one Host message in the listener's task: the caller, the role guard, the target, and list_sessions, get_session and the dismiss check;
// artifact, update_plan, mark_chapter and wrap_up are Host messages answered by a future, and the Host saves the session).
// #538 (g4), reordered with #545: of the 31, ten are #545's (read_command, delivery_how, sender_label, start_target, stop_target, resolve_session,
// stash_image, take_stashed, name_new_session, apply_new_session_choices); the 21 of this card, which take the ratchet from 31 to 10:
//   door_edit, door_insert_session, door_apply_loaded, door_save_all, door_auto_unarchive, door_chat_cwd, door_reviewer_live,
//   door_workers_to_nudge, door_unbriefed_workers, door_recent_head, door_recent_data_free, door_take_plugin_notes, door_auto_continue,
//   door_plugin_manifests, door_take_lid_warning, door_keep_awake_bridge, door_council_decisions, door_profile_label,
//   door_add_agent_profile, door_refresh_search_snapshots, door_stop_finished_agents.
// #538a: 31 -> 27 (chat_cwd, reviewer_live, workers_to_nudge and unbriefed_workers read the snapshot: the launch resume and the promotion decide on the last published state).
// #538b: 27 -> 23 (profile_label and the search snapshots read the snapshot; adding an account and stopping the finished agents are posted).
// #538c: 23 -> 20 (auto_continue is in the snapshot; the keep-awake bridge is posted and drained by the barrier before the restart; the lid warning is asked by a future in the tick's spawn).
// #538d: 20 -> 12 (council decisions, plugin notes and manifests read the snapshot; auto_unarchive is posted; apply_loaded is awaited in a spawn; recent_head and
// recent_data_free are futures awaited by the MCP job off the UI thread; save_all is the quit's own wait, `block_on` of a future, not a door). Left: the ten of #545,
// door_edit and door_insert_session.
// #552a: 12 -> 11 (insert_session is optimistic: `Opt::Insert` shows the new session at once, the Host adopts it in the mailbox's order, a refusal takes it back and the focus goes to the session before).
// #554: 11 -> 10 (door_edit is gone: an edit nobody reads is posted, one with an answer is awaited in a spawn; Enqueue checks the session on the snapshot). Left: the ten of #545.
// #545a: 10 -> 9 (a read command is a future: the Host answers in the mailbox's order, the hub's reply is sent by the task).
// #545b: 9 -> 3 (Send, Steer, Cancel, Stop and Archive are one Host message that plans them, answered by a future and applied by a queue in the order they were issued:
// the session, the stash, the delivery, the sender and the stop target are no door any more; the stash upload is posted). Left: start_target, name_new_session, apply_new_session_choices.
// #545d: the handle has no `call`, `read` or `call_quiet` (the tests have `test_call`, `test_read`, `test_call_quiet`), `hcall`/`hread` are gone, and the one `unsafe` of the actor with them.
// #545c: 3 -> 0 (NewSession: the target is decided from the snapshot's parent, the title and the choices are posted after the optimistic insert). The ratchet is at the floor.
const BASELINE: usize = 0;

fn door() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app/host_door.rs")).expect("host_door.rs")
}

#[test]
fn door_methods_that_wait_for_the_mailbox_only_go_down() {
    let text = door();
    let count = text.matches("self.hcall(\"").count() + text.matches("self.hread(\"").count();
    assert_eq!(count, BASELINE, "{count} door methods wait for the actor: lower BASELINE in {} to {count} (never raise it)", file!());
}

/// The shell has no way to wait for the mailbox (card #545): no `hcall`/`hread`, no `panic!` in the door, and none of the handle's blocking
/// methods called from anywhere but a test (`test_call`, `test_read`, `test_call_quiet`) or the quit's own `block_on` of a future.
#[test]
fn the_shell_has_no_wait_for_the_mailbox_and_no_panic_over_it() {
    let text = door();
    for gone in ["fn hcall(", "fn hread(", "fn hcall<", "fn hread<", "panic!(", ".unwrap_or_else(|| panic", "host.call(", "host.read(", "host.call_quiet("] {
        assert!(!text.contains(gone), "app/host_door.rs still has `{gone}`: a slow Host must delay the UI's answer, never drop the UI");
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bad = vec![];
    let mut stack = vec![src.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).expect("read dir").flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.to_string_lossy().contains("characterization") {
                let t = std::fs::read_to_string(&p).unwrap_or_default();
                // The test modules at the bottom of a file are cut: they set state up through `with_host`.
                let live = t.split("#[cfg(test)]").next().unwrap_or_default();
                if ["host.call(", "host.read(", "host.call_quiet(", "host.test_call(", "host.test_read(", "host.test_call_quiet("].iter().any(|w| live.contains(w)) {
                    bad.push(p.strip_prefix(&src).unwrap().to_path_buf());
                }
            }
        }
    }
    assert!(bad.is_empty(), "the shell must not wait for the Host's mailbox: {bad:?}");
}
