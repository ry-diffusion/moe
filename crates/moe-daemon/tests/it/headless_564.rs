//! Card #564 (closes the series of #541; ADR 0062, 0074, 0075, and the amendment ADR 0076): a daemon with no window takes a card from the inbox to
//! validating on its own, and the gates run. The pieces are the daemon's own: a headless Host (`host.headless`, as `moe_daemon::run` sets it),
//! Autopilot turned on by the explicit per-project setting, the daemon's MCP handler (`moe_daemon::mcp::handle`) for the worker's `board_move`, a fake
//! agent (a shell script that speaks ACP) and a fake gate script. What it checks is the DATABASE (the lane, the card's events, the gate runs the
//! script recorded), not the daemon's `board_list`: the board cache of a daemon goes stale after `board_dirty` (card #602, known, not this card's).
//!
//! The Host writes its worktrees under the data directory, which follows `HOME`. A test must never touch the user's, so the test re-runs itself
//! as a child process with a disposable `HOME` (and the plausible "autopilot" variables set, to prove none of them turns it on), and the child
//! refuses to start unless its data directory is under that `HOME`. The store is the in-memory one (`test_db.rs`), never `moe.db`. Every wait has
//! a ceiling and fails with a message; nothing sleeps for a guess.
#![cfg(unix)] // the fake agent is a shell script and the data dir follows HOME only on unix; on Windows it would refuse (or touch the real one)

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use moe_daemon::mcp::handle;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{AgentCommand, Change, Host};
use moe_host::orchestra::project_key;
use serde_json::json;

const CHILD: &str = "MOE_TEST_564_CHILD";
const TEST: &str = "autopilot_takes_a_card_from_inbox_to_validating_with_no_window";
/// The whole scenario's ceiling; each wait below has its own, smaller one.
const CEILING: Duration = Duration::from_secs(150);
const STEP: Duration = Duration::from_secs(40);

fn git(d: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(d)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// The parent: starts the child on a disposable HOME and waits for it, with a ceiling.
#[test]
fn autopilot_takes_a_card_from_inbox_to_validating_with_no_window() {
    if std::env::var_os(CHILD).is_some() {
        scenario();
        return;
    }
    let home = moe_tmp::TempPath::new("m564", "");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let exe = std::env::current_exe().unwrap();
    let mut cmd = Command::new(exe);
    cmd.args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env(CHILD, &*home)
        .env("HOME", &*home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for var in [
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
    ] {
        cmd.env_remove(var);
    }
    // No environment variable turns Autopilot on, whatever it is called.
    for var in [
        "MOE_AUTOPILOT",
        "AUTOPILOT",
        "MOE_DAEMON_AUTOPILOT",
        "MOE_AUTOPILOT_ON",
        "MOE_DAEMON_AUTOPILOT_ENABLED",
    ] {
        cmd.env(var, "1");
    }
    let mut child = cmd.spawn().expect("start the child test process");
    let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let drain = |mut pipe: Box<dyn std::io::Read + Send>| {
        std::thread::Builder::new().name("moe-test-pipe".into()).spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        }).unwrap()
    };
    let readers = [drain(Box::new(out)), drain(Box::new(err))];
    let started = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break Some(s);
        }
        if started.elapsed() > CEILING + Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut logs = readers.into_iter().map(|r| r.join().unwrap_or_default());
    let (stdout, stderr) = (
        logs.next().unwrap_or_default(),
        logs.next().unwrap_or_default(),
    );
    let _ = std::fs::remove_dir_all(&home);
    let status = status.unwrap_or_else(|| panic!("the child scenario hung past its ceiling and was killed\n--- stdout\n{stdout}\n--- stderr\n{stderr}"));
    assert!(
        status.success(),
        "the child scenario failed ({status})\n--- stdout\n{stdout}\n--- stderr\n{stderr}"
    );
}

/// What is left on the card after each step, for a failure message.
fn dump(card: i64) -> String {
    let (c, ev) = moe_host::store::with("test: dump", move |db| {
        Ok((db.card(card)?, db.events(card)?))
    })
    .unwrap();
    let lines: Vec<String> = ev
        .iter()
        .map(|e| {
            format!(
                "  [{}] {}",
                e.kind,
                e.text.chars().take(160).collect::<String>()
            )
        })
        .collect();
    format!(
        "card #{card} in {} (session {:?}, epoch {})\n{}",
        c.lane,
        c.session_key,
        c.lease_epoch,
        lines.join("\n")
    )
}

/// Waits until `check` holds, woken by the Host's changes, up to `STEP`; fails with `what` and the card's state.
fn until(
    changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>,
    card: i64,
    what: &str,
    mut check: impl FnMut() -> bool,
) {
    let end = Instant::now() + STEP;
    loop {
        moe_host::store::flush();
        if check() {
            return;
        }
        let left = end.saturating_duration_since(Instant::now());
        assert!(
            !left.is_zero(),
            "timed out after {STEP:?}: {what}\n{}",
            dump(card)
        );
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(left.min(Duration::from_millis(500))).await;
            Some(Change::Done)
        }));
        assert!(
            next.is_some(),
            "the Host's change channel closed while waiting: {what}"
        );
    }
}

fn scenario() {
    let started = Instant::now();
    // 0. Nothing here may touch the user's data: the child's data directory is under the disposable HOME.
    let home = PathBuf::from(std::env::var_os(CHILD).unwrap());
    let data = moe_db::data_dir();
    assert!(
        data.starts_with(&home),
        "the data dir {} is not under the disposable HOME {}",
        data.display(),
        home.display()
    );
    const { assert!(moe_host::IN_MEMORY_STORE, "this test runs on the in-memory store, never on moe.db") };

    // 1. A project (a git repo on main) whose gate is a fake script that records each run outside the worktree.
    let dir = home.join("proj");
    std::fs::create_dir_all(dir.join(".moe")).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    let runs = home.join("gate-runs.txt");
    std::fs::write(
        dir.join(".moe/worktree.toml"),
        "gates = 'sh gate.sh'\nmin_free_gb = 0\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("gate.sh"),
        format!("echo ran >> '{}'\n", runs.display()),
    )
    .unwrap();
    std::fs::write(dir.join("a"), "a").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "a"]);
    moe_host::orchestra::set_base_branch(&dir, "main");
    let project = project_key(&dir);

    // 2. A fake agent: speaks ACP, writes every prompt it gets to prompts.txt, ends each turn.
    let agent_dir = home.join("agent");
    std::fs::create_dir_all(&agent_dir).unwrap();
    let prompts = agent_dir.join("prompts.txt");
    let script = format!(
        r#"read l; echo '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1}}}}'
read l; echo '{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"s1"}}}}'
n=3
while read l; do
  echo "$l" >> "{}"
  echo '{{"jsonrpc":"2.0","id":'$n',"result":{{"stopReason":"end_turn"}}}}'
  n=$((n+1))
done"#,
        prompts.display()
    );
    std::fs::write(agent_dir.join("agent.sh"), script).unwrap();

    // 3. The headless Host, Autopilot OFF: no variable set by the parent (MOE_AUTOPILOT and the like) turned it on.
    let mut host = Host::new();
    host.headless = true;
    host.agent_command = Some(AgentCommand {
        bin: "/bin/sh".into(),
        args: vec![agent_dir.join("agent.sh").display().to_string()],
    });
    assert!(
        !host.autopilot_on(&dir),
        "Autopilot is off by default on a headless Host, whatever the environment says"
    );
    let actor = HostActor::start(host);
    let h: HostHandle = actor.handle();
    let hub = moe_host::hub::Hub::default();
    let mut changes = h
        .test_call("subscribe", |host| host.changes.subscribe())
        .unwrap();

    // 4. One inbox card with a spec (its brief) and its consequences report on file (the gate does not need the claude CLI).
    let id = moe_host::store::with("test: add card", |db| {
        db.add_card(&moe_db::NewCard {
            project: project.clone(),
            title: "headless card".into(),
            spec: "make the thing".into(),
            ..Default::default()
        })
    })
    .expect("card added");
    let card = moe_host::store::with("test: card", move |db| db.card(id)).unwrap();
    let (rev, json) = (
        moe_host::orchestra::consequences::spec_key(&card),
        serde_json::to_string(&moe_core::consequences::Report::default()).unwrap(),
    );
    moe_host::store::with("test: report", move |db| {
        db.set_consequences(id, "spec", &rev, &json)
    })
    .expect("report stored");
    let cached = card.clone();
    h.test_call("cache", move |host| host.put_card_in_cache(&cached))
        .unwrap();

    // 5. With the setting off, a tick starts nothing: the card stays in the inbox and nothing spawned.
    h.post(Host::autopilot_tick);
    h.test_read("barrier", |_| ()).unwrap();
    let probe = id;
    until(&mut changes, id, "the first tick to end", || {
        h.test_read("ticking", |host| !host.autopilot.ticking)
            .unwrap_or(false)
    });
    moe_host::store::flush();
    assert_eq!(
        moe_host::store::with("test: lane", move |db| db.card(probe))
            .unwrap()
            .lane,
        "inbox",
        "Autopilot is off: the card stays in the inbox"
    );

    // 6. The explicit setting turns it on (the same one the app's toggle writes), and the next tick starts a worker from the stored brief.
    moe_host::store::set_setting("test: autopilot on", &format!("autopilot:{project}"), "1");
    moe_host::store::flush();
    h.post(Host::autopilot_tick);
    until(
        &mut changes,
        id,
        "Autopilot to start a worker and move the card to building",
        || {
            moe_host::store::with("test: lane", move |db| db.card(id))
                .is_some_and(|c| c.lane == "building" && c.session_key.is_some())
        },
    );
    let (key, epoch) = moe_host::store::with("test: card", move |db| db.card(id))
        .map(|c| (c.session_key.unwrap(), c.lease_epoch))
        .unwrap();
    until(&mut changes, id, "the fake agent to get the brief", || {
        std::fs::read_to_string(&prompts).is_ok_and(|p| p.contains("make the thing"))
    });

    // 7. The worker does its work in its worktree and moves the card to validating, through the daemon's MCP handler.
    let worktree = moe_host::store::with("test: card", move |db| db.card(id))
        .unwrap()
        .worktree
        .map(PathBuf::from)
        .expect("the card has a worktree");
    let host_data = moe_host::settings::data_dir();
    assert!(
        worktree.starts_with(&host_data)
            && host_data.starts_with(std::env::temp_dir())
            && !host_data.starts_with(&data),
        "the worktree {} is not under the Host's temporary data dir",
        worktree.display()
    );
    std::fs::write(worktree.join("b"), "b").unwrap();
    git(&worktree, &["add", "."]);
    git(&worktree, &["commit", "-qm", "the work"]);
    let wk = key.clone();
    until(
        &mut changes,
        id,
        "the worker session to know its card",
        || {
            h.test_read("worker", {
                let wk = wk.clone();
                move |host| {
                    host.sessions
                        .iter()
                        .any(|s| s.key == wk && s.card_id == Some(id))
                }
            })
            .unwrap_or(false)
        },
    );
    // The worker's proof is the token Moe gave it (it travels in the agent's MCP config); read it from the store as the Host stored it.
    let token = moe_host::store::with("test: tokens", |db| db.session_tokens())
        .and_then(|t| t.into_iter().find(|(k, _)| *k == key).map(|(_, t)| t))
        .expect("the worker has a token");
    let said = handle(
        &h,
        &hub,
        &moe_mcp::Request {
            tool: "board_move".into(),
            args: json!({"card": id, "lane": "validating", "epoch": epoch, "note": "done, no decision"}),
            from: Some(key.clone()),
            token: Some(token),
        },
    );
    assert!(
        said.is_ok(),
        "board_move to validating: {said:?}\n{}",
        dump(id)
    );

    // 8. The gates run on the Host, with no window: the database says validating, the card's log has the gate's verdict, the script ran once.
    until(&mut changes, id, "the gates to pass", || {
        moe_host::store::with("test: events", move |db| db.events(id)).is_some_and(|ev| {
            ev.iter()
                .any(|e| e.kind == "gate" && e.text.starts_with("pass"))
        })
    });
    let (lane, events) = moe_host::store::with("test: end", move |db| {
        Ok((db.card(id)?.lane, db.events(id)?))
    })
    .unwrap();
    assert_eq!(
        lane,
        "validating",
        "the card waits in validating for its review\n{}",
        dump(id)
    );
    let moves: Vec<&str> = events
        .iter()
        .filter(|e| e.kind == "move")
        .map(|e| e.text.as_str())
        .collect();
    assert!(
        moves.iter().any(|m| m.contains("building"))
            && moves.iter().any(|m| m.contains("validating")),
        "the card's log shows inbox → building → validating: {moves:?}\n{}",
        dump(id)
    );
    let ran = std::fs::read_to_string(&runs).unwrap_or_default();
    assert_eq!(
        ran.lines().count(),
        1,
        "the fake gate ran exactly once, got {ran:?}\n{}",
        dump(id)
    );
    assert!(started.elapsed() < CEILING, "the scenario took too long");
    drop(actor);
}

/// Moe starts each agent from its own program. The daemon did not know these, so no agent ever opened on a computer with no window (2027-01-02).
#[test]
fn the_daemon_knows_what_an_agent_starts_it_with() {
    let home = moe_tmp::TempPath::dir("moe-daemon-children");
    for args in [&["hold"][..], &["acp", "nobody"], &["mcp"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_moe-daemon"))
            .args(args)
            .env("HOME", &*home)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!said.contains("usage: moe-daemon run"), "{args:?}: {said}");
    }
}

/// The help text no longer carries the warnings of before #541 and says Autopilot is off by default with no environment switch.
#[test]
fn the_usage_says_autopilot_is_off_by_default_and_drops_the_old_warnings() {
    let out = Command::new(env!("CARGO_BIN_EXE_moe-daemon"))
        .arg("--help")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        !text.contains("#541")
            && !text.contains("until card")
            && !text.contains("serves list_sessions"),
        "old warning still in USAGE:\n{text}"
    );
    assert!(
        text.contains("OFF by default") && text.contains("no environment variable"),
        "USAGE lacks the Autopilot default:\n{text}"
    );
}
