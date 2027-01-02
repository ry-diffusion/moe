//! Card #1150: every conversation and composer command through a real client of the hub, once done and once refused with its reason. The
//! rig is stage 2's. Who may send which command is the daemon's policy (`moe-daemon/tests/it/writes_634.rs`).

use std::process::Command as Process;

use moe_core::orchestrator::{Decision, Next};
use moe_core::tasks::record::State;
use moe_core::{Artifact, Img, Item};
use moe_host::run_task;
use moe_host::session::PendingMessage;
use moe_proto::{Command, Composer, Draft, ErrorCode, Places, QueuedAction, Reason, Reply};

use crate::stage2_1124::{Rig, rig, s};

const NOBODY: (ErrorCode, Reason) = (ErrorCode::NotFound, Reason::SessionNotFound);

fn composer(r: &mut Rig, key: &str) -> Composer {
    match r.ask(Command::GetComposer { session_id: s(key) }) {
        Ok(Reply::Composer(c)) => c,
        other => panic!("{other:?}"),
    }
}

fn draft(r: &mut Rig, cmd: Command) -> Draft {
    match r.ask(cmd) {
        Ok(Reply::Draft(d)) => d,
        other => panic!("{other:?}"),
    }
}

/// The first session of the rig; a fork made since comes before it in the list.
fn one(h: &mut moe_host::host::Host) -> &mut moe_host::session::Session {
    h.sessions.iter_mut().find(|s| s.key.ends_with("-1")).unwrap()
}

/// The first session of the rig, changed on the actor.
fn first(r: &Rig, f: impl FnOnce(&mut moe_host::session::Session) + Send + 'static) {
    r.host(move |h| f(one(h)));
}

/// How many items the first session's conversation has.
fn talked(r: &Rig) -> usize {
    r.host(|h| one(h).t.items.len())
}

/// The agent sleeps, so what is sent waits in the queue and no agent starts.
fn sleep(r: &Rig) {
    r.host(|h| h.sleeps.put(&moe_core::sleep::key("claude", None), i64::MAX / 2));
}

fn git(dir: &std::path::Path, args: &[&str]) {
    assert!(Process::new("git").current_dir(dir).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).status().unwrap().success(), "{args:?}");
}

#[test]
fn find_fork_edit_and_retry_a_message() {
    for window in [true, false] {
        let name = if window { "1150-msg-w" } else { "1150-msg-d" };
        let mut r = rig(name, window);
        let key = format!("{name}-1");
        let k = || key.clone();
        sleep(&r);

        let find = |key: String, q: &str| Command::FindInSession { session_id: key, query: s(q) };
        assert!(matches!(r.ask(find(k(), " HI ")), Ok(Reply::FoundItems(f)) if f.indexes == [1]));
        assert!(matches!(r.ask(find(k(), " ")), Ok(Reply::FoundItems(f)) if f.indexes.is_empty()));
        r.refused(find(s("nobody"), "hi"), NOBODY.0, NOBODY.1);

        let fork = r.started(Command::ForkSessionAt { session_id: k(), index: 0 });
        assert_eq!(r.host(move |h| h.sessions.iter().find(|s| s.key == fork).map(|s| (s.t.items.len(), s.fork_context))), Some((1, true)));
        r.refused(Command::ForkSessionAt { session_id: k(), index: 9 }, ErrorCode::NotFound, Reason::MessageNotFound);
        r.refused(Command::ForkSessionAt { session_id: s("nobody"), index: 0 }, NOBODY.0, NOBODY.1);

        first(&r, |s| s.t.push_user("look".into(), vec![Img::new("image/png", vec![1, 2, 3])]));
        let d = draft(&mut r, Command::EditMessage { session_id: k(), index: 2 });
        assert_eq!((d.text.as_str(), d.images.len()), ("look", 1));
        let sha = d.images[0].sha256.clone();
        assert!(matches!(r.ask(Command::GetBlob { sha256: sha, session_id: None, path: None }), Ok(Reply::Blob(_))), "the image waits for the send");
        r.refused(Command::EditMessage { session_id: k(), index: 1 }, ErrorCode::NotFound, Reason::MessageNotFound);
        r.refused(Command::EditMessage { session_id: s("nobody"), index: 0 }, NOBODY.0, NOBODY.1);

        let retry = |index| Command::RetryMessage { session_id: format!("{name}-1"), index };
        first(&r, |s| s.running = true);
        r.refused(retry(0), ErrorCode::Conflict, Reason::TurnRunning);
        first(&r, |s| s.running = false);
        r.refused(retry(1), ErrorCode::NotFound, Reason::MessageNotFound);
        r.ok(retry(0));
        assert_eq!(composer(&mut r, &key).queued.iter().map(|q| q.text.clone()).collect::<Vec<_>>(), ["hello"], "it waits for the sleeping agent");
        assert_eq!(talked(&r), 3, "the conversation is as it was");
    }
}

#[test]
fn a_rewind_cuts_the_conversation_only_when_the_files_went_back() {
    let mut r = rig("1150-rew", false);
    let dir = r.dir.join("proj-a");
    git(&dir, &["init", "-q"]);
    // The copy of the files is a commit, and the machine may have no git identity.
    git(&dir, &["config", "user.name", "t"]);
    git(&dir, &["config", "user.email", "t@example.com"]);
    std::fs::write(dir.join("a.txt"), "before").unwrap();
    first(&r, |s| s.t.push_user("change it".into(), vec![]));
    moe_host::checkpoint::capture(&dir, &moe_host::checkpoint::ref_name("1150-rew-1", 2)).unwrap();
    std::fs::write(dir.join("a.txt"), "after").unwrap();
    std::fs::write(dir.join("new.txt"), "x").unwrap();
    let back = |index, files| Command::RewindSession { session_id: s("1150-rew-1"), index, files };

    r.refused(back(1, true), ErrorCode::NotFound, Reason::MessageNotFound);
    r.refused(back(0, true), ErrorCode::NotFound, Reason::CheckpointMissing);
    r.refused(Command::RewindSession { session_id: s("nobody"), index: 0, files: false }, NOBODY.0, NOBODY.1);
    // Git cannot write its index: no file goes back, so nothing of the conversation goes either.
    std::fs::write(dir.join(".git/index.lock"), "").unwrap();
    r.refused(back(2, true), ErrorCode::Conflict, Reason::FilesNotRestored);
    assert_eq!(talked(&r), 3);
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "after");
    assert!(dir.join("new.txt").exists());
    std::fs::remove_file(dir.join(".git/index.lock")).unwrap();

    assert_eq!(draft(&mut r, back(2, true)).text, "change it");
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "before");
    assert!(!dir.join("new.txt").exists());
    assert_eq!(talked(&r), 2);
    assert_eq!(draft(&mut r, back(0, false)).text, "hello");
    assert_eq!(talked(&r), 0);
}

/// What is sent while the files go back waits: it starts no agent to write over them, it is not cut with the conversation, and it goes
/// after. Git's checkout is held by its hook until the test lets it go.
#[cfg(unix)]
#[test]
fn a_message_sent_while_the_files_go_back_waits_and_is_not_lost() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut r = rig("1150-hold", false);
    let dir = r.dir.join("proj-a");
    let log = r.dir.join("prompts.txt");
    let agent = r.dir.join("agent.sh");
    let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read l; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
while read l; do echo "$l" >> "LOG"; done"#;
    std::fs::write(&agent, script.replace("LOG", &log.display().to_string())).unwrap();
    let command = moe_host::host::AgentCommand { bin: "/bin/sh".into(), args: vec![agent.display().to_string()] };
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.name", "t"]);
    git(&dir, &["config", "user.email", "t@example.com"]);
    let hook = dir.join(".git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\n: > .git/held\nwhile [ ! -e .git/go ]; do sleep 0.02; done\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("a.txt"), "before").unwrap();
    moe_host::checkpoint::capture(&dir, &moe_host::checkpoint::ref_name("1150-hold-1", 2)).unwrap();
    std::fs::write(dir.join("a.txt"), "after").unwrap();
    first(&r, |s| s.t.push_user("change it".into(), vec![]));
    let wait = |what: &str, ok: &dyn Fn() -> bool| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !ok() {
            assert!(std::time::Instant::now() < end, "{what}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };

    let (tx, rx) = std::sync::mpsc::channel();
    r.host(move |h| {
        h.agent_command = Some(command);
        let sid = one(h).id;
        h.rewind(sid, 2, true, move |_, done| tx.send(done.map(|m| m.0)).unwrap());
    });
    wait("the checkout never started", &|| dir.join(".git/held").exists());
    r.host(|h| {
        let sid = one(h).id;
        h.send_prompt(sid, "and now this".into(), vec![], vec![], None);
    });
    assert_eq!(r.host(|h| (one(h).connecting, one(h).t.items.len(), one(h).queued.len())), (false, 3, 1), "it waits and no agent starts");
    r.refused(Command::RewindSession { session_id: s("1150-hold-1"), index: 0, files: false }, ErrorCode::Conflict, Reason::FilesNotRestored);

    std::fs::write(dir.join(".git/go"), "").unwrap();
    assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap(), Ok(s("change it")));
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "before");
    wait("the message never reached the agent", &|| std::fs::read_to_string(&log).is_ok_and(|l| l.contains("and now this")));
    let text = r.host(|h| (one(h).t.items.len(), moe_host::sessions::user_message(&one(h).t, 2).map(|m| m.0), one(h).queued.len()));
    assert_eq!(text, (3, Some(s("and now this")), 0), "in the place of the message that went back");
    r.host(|h| {
        let sid = one(h).id;
        h.halt_session(sid);
    });
}

/// A stored conversation that is not in memory has no turns to see: it is read before its engine may change.
#[test]
fn the_engine_of_a_stored_conversation_does_not_change() {
    let mut r = rig("1150-stored", false);
    r.host(|h| {
        one(h).t.usage.turns = 1;
        let sid = one(h).id;
        h.save(sid);
    });
    moe_host::store::flush();
    first(&r, |s| {
        s.t = Default::default();
        s.transcript_loaded = false;
    });
    let set = Command::SetSessionModel { session_id: s("1150-stored-1"), agent: Some(s("codex")), model: None, effort: None, script: None, stop: false };
    r.refused(set, ErrorCode::Conflict, Reason::AlreadyStarted);
    assert_eq!((composer(&mut r, "1150-stored-1").agent, talked(&r)), (s("claude"), 2));
}

#[test]
fn the_queue_is_read_and_changed() {
    let mut r = rig("1150-que", false);
    sleep(&r);
    let ids: Vec<u64> = r.host(|h| {
        h.sessions[0].queued = ["one", "two", "three"].map(|t| PendingMessage::new(t.into(), vec![], None)).to_vec();
        h.sessions[0].queued.iter().map(|m| m.id).collect()
    });
    let act = |message, action| Command::ActOnQueued { session_id: s("1150-que-1"), message, action };
    let left = |r: &mut Rig| composer(r, "1150-que-1").queued.into_iter().map(|q| q.text).collect::<Vec<_>>();
    r.ok(act(ids[2], QueuedAction::SendNow));
    assert_eq!(left(&mut r), ["three", "one", "two"]);
    assert_eq!(draft(&mut r, act(ids[0], QueuedAction::Edit)).text, "one");
    r.ok(act(ids[1], QueuedAction::Remove));
    assert_eq!(left(&mut r), ["three"]);
    r.refused(act(ids[1], QueuedAction::Remove), ErrorCode::Conflict, Reason::QueuedGone);
    r.refused(Command::ActOnQueued { session_id: s("nobody"), message: 1, action: QueuedAction::Edit }, NOBODY.0, NOBODY.1);
}

#[test]
fn engine_model_effort_and_mode_of_one_session() {
    let mut r = rig("1150-mod", false);
    let set = |agent: Option<&str>, model: Option<&str>, effort: Option<&str>| Command::SetSessionModel { session_id: s("1150-mod-1"), agent: agent.map(s), model: model.map(s), effort: effort.map(s), script: None, stop: false };
    let now = |r: &mut Rig| {
        let c = composer(r, "1150-mod-1");
        (c.agent, c.model, c.effort)
    };
    r.ok(set(None, Some("opus"), Some("high")));
    assert_eq!(now(&mut r), (s("claude"), Some(s("opus")), Some(s("high"))));
    r.ok(set(None, None, Some("low")));
    assert_eq!(now(&mut r), (s("claude"), Some(s("opus")), Some(s("low"))), "what is not given stays");
    r.ok(set(None, Some("haiku"), None));
    assert_eq!(now(&mut r), (s("claude"), Some(s("haiku")), None), "an effort the model does not take goes");
    r.refused(set(None, Some("nope"), None), ErrorCode::NotFound, Reason::ModelNotFound);
    r.refused(set(None, None, Some("high")), ErrorCode::BadRequest, Reason::EffortNotFound);
    r.refused(set(Some("nope"), None, None), ErrorCode::BadRequest, Reason::EngineUnknown);
    r.refused(Command::SetSessionModel { session_id: s("nobody"), agent: None, model: None, effort: None, script: None, stop: false }, NOBODY.0, NOBODY.1);
    r.ok(set(Some("codex"), None, None));
    assert_eq!(now(&mut r), (s("codex"), None, None));
    first(&r, |s| s.t.usage.turns = 1);
    r.refused(set(Some("claude"), None, None), ErrorCode::Conflict, Reason::AlreadyStarted);

    let mode = |key: &str, m: &str| Command::SetPermMode { session_id: s(key), mode: s(m) };
    r.ok(mode("1150-mod-1", "plan"));
    assert_eq!(composer(&mut r, "1150-mod-1").perm_mode, "plan");
    assert_eq!(composer(&mut r, "1150-mod-2").perm_mode, "default", "only this session");
    r.refused(mode("1150-mod-1", "yolo"), ErrorCode::BadRequest, Reason::ModeNotFound);
    r.refused(mode("nobody", "plan"), NOBODY.0, NOBODY.1);
}

/// MOE-1472: one that began with Claude's own tools goes on with only the script, and back, with its history and what it resumes.
#[test]
fn a_conversation_that_exists_passes_to_the_script_and_back() {
    let mut r = rig("1472-scr", false);
    let change = |on, stop| Command::SetSessionModel { session_id: s("1472-scr-1"), agent: None, model: None, effort: None, script: Some(on), stop };
    let set = |on| change(on, false);
    let said = |r: &Rig| {
        r.host(|h| {
            let s = one(h);
            let lines = s.t.items.iter().filter(|i| matches!(i, Item::Chapter { .. })).count();
            (s.t.items.len(), lines, s.t.resume.clone())
        })
    };
    let script = |r: &mut Rig| composer(r, "1472-scr-1").script;
    first(&r, |s| {
        s.t.resume = Some("tok".into());
        s.t.usage.turns = 1;
        s.running = true;
    });
    let (all, lines, _) = said(&r);
    assert_eq!((script(&mut r), lines), (Some(false), 0));
    r.refused(set(true), ErrorCode::Conflict, Reason::TurnRunning);
    first(&r, |s| {
        s.running = false;
        s.acp_id = Some("acp".into());
    });
    r.ok(set(true));
    assert_eq!((script(&mut r), said(&r)), (Some(true), (all + 1, 1, Some("tok".into()))));
    assert!(r.host(|h| one(h).acp_id.is_none()), "the agent of before stopped");
    r.ok(set(true));
    assert_eq!(said(&r).1, 1, "it is there already");
    r.ok(set(false));
    assert_eq!((script(&mut r), said(&r)), (Some(false), (all + 2, 2, Some("tok".into()))));

    // MOE-1475: what it left in the background is named first, and stops only after a yes.
    first(&r, |s| {
        s.preamble = Some("rules".into());
        let live = serde_json::json!([{"id": "t1", "title": "wait for the CI"}, {"id": "t2", "title": "a server\nof tests"}]);
        s.t.apply(&serde_json::json!({"update": {"sessionUpdate": "session_info_update", "_meta": {"moe": {"tasks": live}}}}));
    });
    let refused = r.ask(set(true)).unwrap_err();
    assert_eq!((refused.reason, refused.message.as_str()), (Some(Reason::WorkInBackground), "wait for the CI\na server"));
    assert_eq!((script(&mut r), said(&r).1), (Some(false), 2), "nothing changed");
    r.ok(set(false));
    assert!(r.host(|h| one(h).t.tasks_running()), "nothing to change, nothing to stop");
    r.ok(change(true, true));
    assert_eq!((script(&mut r), said(&r).1), (Some(true), 3));
    r.host(|h| {
        let s = one(h);
        assert!(!s.t.tasks_running());
        assert!(matches!(s.t.items.last(), Some(Item::Chapter { title }) if title.contains("wait for the CI, a server")));
        assert!(s.preamble.as_deref().is_some_and(|p| p.starts_with("rules\n\n[Moe]") && p.contains("wait for the CI, a server")), "the agent is told");
    });
    first(&r, |s| s.running = true);
    r.refused(change(false, true), ErrorCode::Conflict, Reason::TurnRunning);
    first(&r, |s| s.running = false);

    first(&r, |s| s.agent = moe_acp::AgentKind::Codex);
    r.ok(set(false));
    assert_eq!(script(&mut r), Some(false), "Codex has it too (MOE-1480)");
    // One of Antigravity keeps the tools it began with (MOE-1550).
    first(&r, |s| s.agent = moe_acp::AgentKind::Agy);
    assert_eq!(script(&mut r), None);
    r.refused(set(true), ErrorCode::Conflict, Reason::AlreadyStarted);
    r.ok(set(false));
}

/// MOE-1479: a conversation from before the script passes to it with its next message, and not while something of its agent runs, nor when the
/// person chose for it or turned the script off.
#[test]
fn a_conversation_from_before_passes_to_the_script_with_its_next_message() {
    let r = rig("1479-scr", false);
    r.host(|h| h.agent_command = Some(moe_host::host::AgentCommand { bin: "/bin/cat".into(), args: vec![] }));
    let send = |key: &'static str, before: fn(&mut moe_host::session::Session)| {
        r.host(move |h| {
            let s = one(h);
            s.key = key.into();
            s.t = moe_core::Transcript::default();
            s.t.resume = Some("tok".into());
            s.t.usage.turns = 1;
            before(s);
            let sid = s.id;
            h.send_prompt(sid, "go on".into(), vec![], vec![], None);
            let s = one(h);
            let said: Vec<bool> = s.t.items.iter().map(|i| matches!(i, Item::Chapter { .. })).collect();
            s.halt_agent();
            (moe_host::script_only::kept(key), said)
        })
    };
    assert_eq!(send("1479-a-1", |_| {}), (Some(true), vec![true, false]), "the line, and then the message");
    let left = |s: &mut moe_host::session::Session| s.t.apply(&serde_json::json!({"update": {"sessionUpdate": "session_info_update", "_meta": {"moe": {"tasks": [{"id": "t", "title": "a server"}]}}}}));
    assert_eq!(send("1479-b-1", left), (None, vec![false]));
    assert_eq!(send("1479-c-1", |s| s.agent = moe_acp::AgentKind::Codex), (Some(true), vec![true, false]), "Codex too (MOE-1480)");
    assert_eq!(send("1480-c-1", |s| s.agent = moe_acp::AgentKind::Agy), (None, vec![false]), "it cannot change (MOE-1550)");
    moe_host::script_only::keep("1479-d-1", false);
    assert_eq!(send("1479-d-1", |s| s.agent = moe_acp::AgentKind::Claude), (Some(false), vec![false]));
    moe_host::script_only::set_enabled(false);
    assert_eq!(send("1479-e-1", |_| {}), (None, vec![false]));
    moe_host::script_only::set_enabled(true);
}

/// MOE-1536: an agent of an older Moe starts again with the next message when its history is read again anyway, and at once when the person
/// asks; what it had is not lost, and the message goes once.
#[test]
fn an_agent_of_an_older_moe_starts_again_when_it_costs_nothing_or_is_asked_to() {
    let r = rig("1536-old", false);
    r.host(|h| h.agent_command = Some(moe_host::host::AgentCommand { bin: "/bin/cat".into(), args: vec![] }));
    let prepare = |r: &Rig, key: &'static str, hours: u64, before: fn(&mut moe_host::session::Session)| {
        moe_host::script_only::keep(key, true);
        r.host(move |h| {
            let s = one(h);
            s.key = key.into();
            s.t = moe_core::Transcript::default();
            s.t.resume = Some("tok".into());
            s.t.usage.turns = 1;
            s.agent_from = Some("2026.12.305.0".into());
            s.last_activity = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600);
            before(s);
        });
    };
    let send = |r: &Rig| {
        r.host(|h| {
            let sid = one(h).id;
            h.send_prompt(sid, "go on".into(), vec![], vec![], None);
            let s = one(h);
            let said: Vec<bool> = s.t.items.iter().map(|i| matches!(i, Item::Chapter { .. })).collect();
            let old = s.agent_from.is_some();
            s.halt_agent();
            (old, said)
        })
    };
    prepare(&r, "1536-a-1", 2, |_| {});
    assert_eq!(send(&r), (false, vec![true, false]), "the line, and then the message, once");
    prepare(&r, "1536-b-1", 0, |_| {});
    assert_eq!(send(&r).1, [false], "its history is still kept: starting again would read it twice");
    let left = |s: &mut moe_host::session::Session| s.t.apply(&serde_json::json!({"update": {"sessionUpdate": "session_info_update", "_meta": {"moe": {"tasks": [{"id": "t", "title": "a server"}]}}}}));
    prepare(&r, "1536-c-1", 2, left);
    assert_eq!(send(&r).1, [false], "something of it runs");
    // The person asks: with the tools it has. Where no agent was started, or its start would be work.
    drop(r);
    let mut r = rig("1536-ask", false);
    let set = |key: &str| Command::SetSessionModel { session_id: s(key), agent: None, model: None, effort: None, script: Some(true), stop: false };
    prepare(&r, "1536-d-1", 0, left);
    r.refused(set("1536-d-1"), ErrorCode::Conflict, Reason::WorkInBackground);
    prepare(&r, "1536-e-1", 0, |_| {});
    r.ok(set("1536-e-1"));
    assert_eq!(r.host(|h| (one(h).agent_from.is_some(), one(h).t.items.len())), (false, 1));
    r.ok(set("1536-e-1"));
    assert_eq!(talked(&r), 1, "it is of this Moe already");
}

/// A session made after the discovery has only the placeholder until its agent connects: it is offered, and takes, what was discovered.
#[test]
fn a_session_that_never_connected_picks_among_the_discovered_models() {
    let mut r = rig("1150-disc", false);
    r.host(|h| {
        let found = moe_proto::ModelOpt { id: "gpt-x".into(), name: "GPT X".into(), efforts: vec!["high".into()] };
        h.discovered_models.insert(moe_acp::AgentKind::Codex, vec![found]);
        let s = one(h);
        s.agent = moe_acp::AgentKind::Codex;
        s.models = moe_host::session::default_models(s.agent).into();
    });
    let c = composer(&mut r, "1150-disc-1");
    let codex = c.engines.iter().find(|e| e.agent == "codex").unwrap();
    assert_eq!(codex.models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["gpt-x"]);
    let set = |model: &str| Command::SetSessionModel { session_id: s("1150-disc-1"), agent: None, model: Some(s(model)), effort: Some(s("high")), script: None, stop: false };
    r.ok(set("gpt-x"));
    assert_eq!(composer(&mut r, "1150-disc-1").model.as_deref(), Some("gpt-x"));
    r.refused(set("nope"), ErrorCode::NotFound, Reason::ModelNotFound);
}

#[test]
fn a_session_migrates_only_to_what_exists() {
    let mut r = rig("1150-mig", false);
    let to = |agent: &str, account: Option<&str>, model: Option<&str>| Command::MigrateSession { session_id: s("1150-mig-1"), agent: s(agent), account: account.map(s), model: model.map(s) };
    r.ok(to("claude", None, Some("sonnet")));
    assert_eq!(composer(&mut r, "1150-mig-1").model.as_deref(), Some("sonnet"));
    r.refused(to("claude", None, Some("sonnet")), ErrorCode::Conflict, Reason::NothingToChange);
    r.refused(to("nope", None, None), ErrorCode::BadRequest, Reason::EngineUnknown);
    r.refused(to("codex", Some("nope"), None), ErrorCode::NotFound, Reason::AccountNotFound);
    r.refused(to("codex", None, Some("opus")), ErrorCode::NotFound, Reason::ModelNotFound);
    r.refused(Command::MigrateSession { session_id: s("nobody"), agent: s("codex"), account: None, model: None }, NOBODY.0, NOBODY.1);
}

#[test]
fn moes_own_commands_are_listed_and_done() {
    let mut r = rig("1150-cmd", false);
    let dir = r.dir.join("proj-a");
    first(&r, |s| {
        s.t.commands = vec![
            moe_core::Cmd {
                name: "clear".into(),
                ..Default::default()
            },
            moe_core::Cmd {
                name: "review".into(),
                description: "Reads the diff".into(),
                hint: String::new(),
            },
        ]
        .into()
    });
    let c = composer(&mut r, "1150-cmd-1").commands;
    assert_eq!(c.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["clear", "remember", "map", "review"]);
    assert!(c.iter().all(|c| !c.description.is_empty() && !c.description.starts_with("cmd-")), "{c:?}");
    r.refused(Command::GetComposer { session_id: s("nobody") }, NOBODY.0, NOBODY.1);

    let remember = |key: &str, rule: &str| Command::RememberRule { session_id: s(key), rule: s(rule) };
    r.ok(remember("1150-cmd-1", "Use tabs"));
    assert!(std::fs::read_to_string(dir.join(".moe/memory.md")).unwrap().contains("Use tabs"));
    r.refused(remember("1150-cmd-1", "use  tabs"), ErrorCode::Conflict, Reason::RuleExists);
    r.refused(remember("1150-cmd-1", " "), ErrorCode::BadRequest, Reason::EmptyRule);
    r.refused(remember("nobody", "x"), NOBODY.0, NOBODY.1);

    std::fs::write(dir.join("lib.rs"), "pub fn lantern() {}\n").unwrap();
    assert!(matches!(r.ask(Command::SymbolMap { session_id: s("1150-cmd-1") }), Ok(Reply::Markdown(m)) if m.markdown.contains("lantern")));
    r.refused(Command::SymbolMap { session_id: s("nobody") }, NOBODY.0, NOBODY.1);

    // "@" (MOE-1103): the bots and the files elsewhere, the participants in a group chat.
    let find = |key: &str, q: &str| Command::FindMentions { session_id: s(key), query: s(q) };
    let mut names = |cmd| match r.ask(cmd) {
        Ok(Reply::Mentions(m)) => m.items.into_iter().map(|c| c.name).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/mold.rs"), "").unwrap();
    assert_eq!(names(find("1150-cmd-1", "mo")), ["Moe", "src/mold.rs", ".moe/", ".moe/memory.md"]);
    assert_eq!(names(find("1150-cmd-1", "zzz")), Vec::<String>::new());
    r.refused(find("nobody", ""), NOBODY.0, NOBODY.1);
    let was = r.host(|h| {
        let chats = moe_host::settings::data_dir().join("chats");
        let one = one(h);
        (std::mem::replace(&mut one.cwd, chats), std::mem::replace(&mut one.role, "chat".into()))
    });
    let mut names = |cmd| match r.ask(cmd) {
        Ok(Reply::Mentions(m)) => m.items.into_iter().map(|c| c.name).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let all = names(find("1150-cmd-1", ""));
    assert!(all.contains(&s("proj-a")) && all.last() == Some(&s("Fujoshi")), "{all:?}");
    assert_eq!(names(find("1150-cmd-1", "FUJ")), ["Fujoshi"]);
    r.host(|h| (one(h).cwd, one(h).role) = was);

    r.ok(Command::ClearSession { session_id: s("1150-cmd-1") });
    assert_eq!(talked(&r), 0);
    r.refused(Command::ClearSession { session_id: s("nobody") }, NOBODY.0, NOBODY.1);
    // An orchestrator starts over with its instructions, and the notices held for it go.
    r.host(|h| {
        h.sessions[0].role = "coordinator".into();
        let id = h.sessions[0].id;
        h.coord_queue.insert(id, Default::default());
    });
    r.ok(Command::ClearSession { session_id: s("1150-cmd-1") });
    assert_eq!(r.host(|h| (h.sessions[0].preamble.is_some(), h.coord_queue.is_empty())), (true, true));
}

#[test]
fn folders_are_listed_only_inside_a_session() {
    let mut r = rig("1150-dir", false);
    let dir = r.dir.join("proj-a");
    std::fs::create_dir(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "").unwrap();
    std::fs::write(dir.join("a.txt"), "").unwrap();
    let list = |p: String| Command::ListDir { path: p };
    let Ok(Reply::DirListing(l)) = r.ask(list(r.path("proj-a"))) else { panic!("listing") };
    assert_eq!(l.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect::<Vec<_>>(), [("a.txt", false), ("src", true)]);
    for outside in [r.path(""), r.path("proj-a/.."), r.path("proj-a/../proj-a"), s("/"), s("src")] {
        r.refused(list(outside), ErrorCode::Forbidden, Reason::OutsideSession);
    }
    r.refused(list(r.path("proj-a/nope")), ErrorCode::NotFound, Reason::FolderMissing);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/", dir.join("leak")).unwrap();
        r.refused(list(r.path("proj-a/leak")), ErrorCode::Forbidden, Reason::OutsideSession);
        r.refused(list(r.path("proj-a/leak/etc")), ErrorCode::Forbidden, Reason::OutsideSession);
    }
}

#[test]
fn the_projects_tasks_go_to_a_listed_machine_or_here() {
    let mut r = rig("1150-plc", false);
    run_task::remote::set_known(vec![s("builder")]);
    let project = r.path("proj-a");
    let set = |p: &str, m: Option<&str>| Command::SetTaskPlace { project: s(p), machine: m.map(s) };
    let places = |r: &mut Rig| match r.ask(Command::ListPlaces { project: r.path("proj-a") }) {
        Ok(Reply::Places(p)) => p,
        other => panic!("{other:?}"),
    };
    assert_eq!(places(&mut r), Places { system: std::env::consts::OS.into(), machines: vec![s("builder")], task_machine: None });
    r.ok(set(&project, Some("builder")));
    assert_eq!(places(&mut r).task_machine.as_deref(), Some("builder"));
    r.refused(set(&project, Some("nope")), ErrorCode::NotFound, Reason::MachineNotFound);
    r.refused(set("/nonexistent/1150", None), ErrorCode::NotFound, Reason::ProjectNotFound);
    r.refused(Command::ListPlaces { project: s("/nonexistent/1150") }, ErrorCode::NotFound, Reason::ProjectNotFound);
    r.ok(set(&project, None));
    assert_eq!(places(&mut r).task_machine, None);
}

/// Card MOE-1609: the newest choice holds, so one that comes late changes nothing, and where the tasks run is another choice.
#[test]
fn where_new_conversations_start_is_kept_with_when_it_was_chosen() {
    let mut r = rig("1609-chs", false);
    let project = r.path("proj-a");
    let chosen = |r: &mut Rig| match r.ask(Command::ListProjects) {
        Ok(Reply::Projects(p)) => p.chosen.get(&r.path("proj-a")).copied(),
        other => panic!("{other:?}"),
    };
    let set = |p: &str, at| Command::RunProjectHere { project: s(p), at };
    assert_eq!(chosen(&mut r), None);
    r.ok(set(&project, 50));
    r.ok(set(&project, 40));
    assert_eq!(chosen(&mut r), Some(50));
    r.ok(set(&project, 60));
    assert_eq!(chosen(&mut r), Some(60));
    r.refused(set("/nonexistent/1609", 70), ErrorCode::NotFound, Reason::ProjectNotFound);
    // One from far ahead would be the newest for good.
    assert_eq!(r.ask(set(&project, i64::MAX)).unwrap_err().code, ErrorCode::BadRequest);
    assert_eq!(chosen(&mut r), Some(60));
    match r.ask(Command::ListPlaces { project }) {
        Ok(Reply::Places(p)) => assert_eq!(p.task_machine, None),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_suggestion_goes_once_and_a_sleeping_agent_wakes() {
    let mut r = rig("1150-sug", false);
    let wake = |key: &str| Command::WakeSession { session_id: s(key) };
    r.refused(wake("1150-sug-1"), ErrorCode::Conflict, Reason::NotAsleep);
    r.refused(wake("nobody"), NOBODY.0, NOBODY.1);
    first(&r, |s| {
        // Nothing connects: the message stays buffered behind this connection.
        s.connecting = true;
        s.t.suggestion = Some("Run the tests".into());
        s.t.items.push(Item::Orchestrator { decision: Decision::Continue(Next::Verify), sent: false });
    });
    assert_eq!(composer(&mut r, "1150-sug-1").suggestion.as_deref(), Some("Run the tests"));
    let send = |key: &str, index| Command::SendSuggestion { session_id: s(key), index };
    r.ok(send("1150-sug-1", 2));
    r.refused(send("1150-sug-1", 2), ErrorCode::NotFound, Reason::SuggestionGone);
    r.refused(send("1150-sug-1", 0), ErrorCode::NotFound, Reason::SuggestionGone);
    r.refused(send("nobody", 2), NOBODY.0, NOBODY.1);
    assert_eq!(r.host(|h| h.sessions[0].queue.len()), 1);

    sleep(&r);
    assert!(composer(&mut r, "1150-sug-1").asleep_until.is_some());
    r.ok(wake("1150-sug-1"));
    assert_eq!(composer(&mut r, "1150-sug-1").asleep_until, None);
}

#[test]
fn a_task_is_seen_read_and_cancelled_by_its_own_session() {
    let mut r = rig("1150-tsk", false);
    let dir = r.dir.join("proj-a");
    std::fs::create_dir_all(dir.join(".moe")).unwrap();
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".moe/tasks.toml"), "[[task]]\nname = \"greet\"\ncmd = \"echo hi\"\nqueue = \"test\"\n").unwrap();
    let ask = run_task::Ask { name: s("greet"), args: String::new(), cwd: dir, session: Some(s("1150-tsk-1")), card: None, perm_mode: s("default"), on: None };
    let run = run_task::prepare(&ask, &[]).unwrap();
    let mut ended = run_task::prepare(&ask, &[]).unwrap();
    (ended.state, ended.ended) = (State::Done, Some(moe_db::now()));
    run_task::write_record(&run).unwrap();
    run_task::write_record(&ended).unwrap();
    // Its last message went out already, so it is taken up as ended.
    std::fs::write(std::path::Path::new(&ended.log).with_file_name(format!("{}.delivered", ended.id)), "").unwrap();
    run_task::adopt_from_disk(moe_db::now());
    run_task::status::refresh(moe_db::now(), false);

    let Ok(Reply::SessionTasks(t)) = r.ask(Command::ListTasks { session_id: s("1150-tsk-1") }) else { panic!("tasks") };
    assert_eq!(t.mine.iter().map(|t| (t.id.as_str(), t.state.ended(), t.log.is_none())).collect::<Vec<_>>(), [(run.id.as_str(), false, true), (ended.id.as_str(), true, true)]);
    assert!(matches!(r.ask(Command::ListTasks { session_id: s("1150-tsk-2") }), Ok(Reply::SessionTasks(t)) if t.mine.is_empty() && t.others == 1));
    r.refused(Command::ListTasks { session_id: s("nobody") }, NOBODY.0, NOBODY.1);

    let read = |key: &str, id: &str| Command::ReadTaskOutput { session_id: s(key), task: s(id) };
    assert!(matches!(r.ask(read("1150-tsk-1", &run.id)), Ok(Reply::TaskOutput(o)) if o.text.is_empty()), "not written yet");
    std::fs::write(&run.log, format!("{}\nlast line\n", "x".repeat(300 * 1024))).unwrap();
    assert!(matches!(r.ask(read("1150-tsk-1", &run.id)), Ok(Reply::TaskOutput(o)) if o.text == "last line\n" && o.truncated));
    r.refused(read("1150-tsk-2", &run.id), ErrorCode::NotFound, Reason::TaskNotFound);

    let cancel = |key: &str, id: &str| Command::CancelTask { session_id: s(key), task: s(id) };
    r.refused(cancel("1150-tsk-2", &run.id), ErrorCode::NotFound, Reason::TaskNotFound);
    r.refused(cancel("1150-tsk-1", &ended.id), ErrorCode::Conflict, Reason::TaskNotCancellable);
    assert!(!run_task::cancel_path(&run).exists());
    r.ok(cancel("1150-tsk-1", &run.id));
    assert!(run_task::cancel_path(&run).exists(), "the runner is told to stop");
}

#[test]
fn an_artifact_opens_and_a_wait_is_cancelled() {
    let mut r = rig("1150-art", false);
    first(&r, |s| {
        for (id, kind, version) in [("page", "html", 1), ("page", "html", 2), ("notes", "markdown", 1)] {
            s.t.artifacts.push(Artifact { id: id.into(), kind: kind.into(), title: id.into(), content: "<p>1150</p>".into(), version });
        }
    });
    let open = |key: &str, id: &str, version| Command::OpenArtifact { session_id: s(key), artifact: s(id), version };
    // Test builds write the file and open nothing.
    r.ok(open("1150-art-1", "page", None));
    r.ok(open("1150-art-1", "page", Some(1)));
    r.refused(open("1150-art-1", "page", Some(3)), ErrorCode::NotFound, Reason::ArtifactNotFound);
    r.refused(open("1150-art-1", "notes", None), ErrorCode::BadRequest, Reason::ArtifactNotOpenable);
    r.refused(open("nobody", "page", None), NOBODY.0, NOBODY.1);

    r.host(|h| h.watch_pr(h.sessions[0].id, &serde_json::json!({"repo": "o/r", "pr": 7})).unwrap());
    let w = composer(&mut r, "1150-art-1").watches;
    assert_eq!(w.iter().map(|w| w.target.as_str()).collect::<Vec<_>>(), ["o/r#7"]);
    let cancel = |key: &str| Command::CancelWatch { session_id: s(key), watch: w[0].id.clone() };
    r.refused(cancel("1150-art-2"), ErrorCode::NotFound, Reason::WatcherNotFound);
    r.refused(cancel("nobody"), NOBODY.0, NOBODY.1);
    r.ok(cancel("1150-art-1"));
    assert!(composer(&mut r, "1150-art-1").watches.is_empty());
}

#[test]
fn the_composer_tells_what_the_panel_of_the_ring_shows() {
    let mut r = rig("1150-ctx", true);
    let empty = composer(&mut r, "1150-ctx-1").context.unwrap();
    assert_eq!((empty.size, empty.parts.len(), empty.limits.len()), (0, 0, 0), "the panel says what to do until the agent answers");
    r.host(|h| {
        use moe_host::limits::{LimitWindow, PlanLimits};
        let window = |utilization| Some(LimitWindow { utilization, resets_at: Some(1_780_000_000), status: None });
        let agent = one(h).agent;
        h.profile_limits.insert((agent, None), PlanLimits { five_hour: window(0.5), seven_day_opus: window(0.), ..Default::default() });
        let t = &mut one(h).t;
        t.context = Some(moe_core::transcript::ContextUsage { total: 50, max: 200, categories: vec![(s("Messages"), 50, s("used"))] });
        (t.usage.cost, t.usage.tokens, t.usage.turns, t.usage.agent_secs) = (Some((1.25, s("USD"))), 300, 2, 60);
    });
    let c = composer(&mut r, "1150-ctx-1").context.unwrap();
    assert_eq!((c.used, c.size, c.cost.clone(), c.tokens, c.turns), (50, 200, Some((1.25, s("USD"))), 300, 2));
    assert!(c.secs >= 60);
    assert_eq!(c.parts.iter().map(|p| (p.name.as_str(), p.tokens, p.kind.as_str())).collect::<Vec<_>>(), [("Messages", 50, "used")]);
    assert_eq!(c.limits.iter().map(|l| (l.window.as_str(), l.share, l.resets_at)).collect::<Vec<_>>(), [("5h", 0.5, Some(1_780_000_000))], "a model's own window shows once it is used");
}

/// Card MOE-1220: what the pane of the activity shows and the client has no other way to know.
#[test]
fn the_digest_tells_the_connectors_and_the_last_version_of_each_artifact() {
    let mut r = rig("1220-dig", false);
    first(&r, |s| {
        s.t.mcp = vec![moe_core::McpServer { name: "linear".into(), status: "needs-auth".into(), error: None }];
        for (id, version) in [("page", 1), ("notes", 1), ("page", 2)] {
            s.t.artifacts.push(Artifact { id: id.into(), kind: "html".into(), title: format!("{id} {version}"), content: String::new(), version });
            s.t.items.push(Item::Artifact { id: id.into(), version, plan: None });
        }
    });
    let Ok(Reply::SessionDigest(d)) = r.ask(Command::GetSessionDigest { session_id: s("1220-dig-1") }) else { panic!("no digest") };
    assert_eq!(d.connectors.iter().map(|m| (m.name.as_str(), m.status.as_str())).collect::<Vec<_>>(), [("linear", "needs-auth")]);
    assert_eq!(d.artifacts.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(), ["page 2", "notes 1"]);
    assert_eq!(d.artifacts[0].index + 1, d.total, "where it is in the conversation");
}

#[test]
fn what_is_sent_to_a_sleeping_agent_is_in_the_composer_queue() {
    let mut r = rig("1303-queue", false);
    let key = "1303-queue-1";
    sleep(&r);
    let before = talked(&r);
    let send = Command::Send { session_id: s(key), message: s("later"), priority: None, images: vec![], files: vec![], uploads: vec![] };
    r.ask(send).unwrap();
    let c = composer(&mut r, key);
    assert_eq!(c.queued.iter().map(|q| q.text.as_str()).collect::<Vec<_>>(), ["later"]);
    assert!(c.asleep_until.is_some());
    assert_eq!(talked(&r), before, "it is not in the conversation too");
}
