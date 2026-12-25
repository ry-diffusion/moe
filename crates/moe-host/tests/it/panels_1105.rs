//! Card MOE-1105: every command of the side panels through a real client of the hub, once done and once refused with its reason. The rig is
//! stage 2's. Who may send which command is the daemon's policy (`moe-daemon/tests/it/writes_634.rs`).

use std::path::Path;
use std::process::Command as Process;
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_core::tasks::record::State;
use moe_host::run_task;
use moe_proto::{Command, ErrorCode, ProjectTasksReply, Reason, Reply, TermScreen, TermTabView};

use crate::stage2_1124::{Rig, rig, s};

const NOBODY: (ErrorCode, Reason) = (ErrorCode::NotFound, Reason::SessionNotFound);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Process::new("git").current_dir(dir).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// `<rig>/proj-a` as a repository on `main` with one commit.
fn repo(r: &Rig) -> std::path::PathBuf {
    let dir = r.dir.join("proj-a");
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["config", "user.name", "t"]);
    git(&dir, &["config", "user.email", "t@example.com"]);
    git(&dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "start"]);
    dir
}

fn open(r: &mut Rig, cmd: Command) -> String {
    match r.ask(cmd) {
        Ok(Reply::TermOpened(t)) => t.tab,
        other => panic!("{other:?}"),
    }
}

fn tabs(r: &mut Rig, key: &str) -> Vec<TermTabView> {
    match r.ask(Command::ListTermTabs { session_id: s(key) }) {
        Ok(Reply::TermTabs(t)) => t.tabs,
        other => panic!("{other:?}"),
    }
}

fn read(r: &mut Rig, tab: &str, since: Option<u64>, wait_ms: Option<u32>) -> TermScreen {
    match r.ask(Command::ReadTerm { tab: s(tab), since, wait_ms }) {
        Ok(Reply::TermScreen(t)) => t,
        other => panic!("{other:?}"),
    }
}

fn typed(tab: &str, text: &str) -> Command {
    Command::TermInput { tab: s(tab), data: base64::engine::general_purpose::STANDARD.encode(text) }
}

fn text(t: &TermScreen) -> String {
    t.rows.iter().flatten().map(|r| r.iter().map(|x| x.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// Reads as a client does, each time after what it saw, until the screen has `what`.
fn until(r: &mut Rig, tab: &str, what: &str) -> TermScreen {
    let end = Instant::now() + Duration::from_secs(20);
    let mut since = None;
    loop {
        let t = read(r, tab, since, Some(500));
        if text(&t).contains(what) {
            return t;
        }
        assert!(Instant::now() < end, "{what:?} never came: {}", text(&t));
        since = Some(t.revision);
    }
}

#[cfg(unix)]
#[test]
fn a_terminal_tab_opens_takes_keys_shows_its_screen_and_closes() {
    for window in [true, false] {
        let name = if window { "1105-term-w" } else { "1105-term-d" };
        let mut r = rig(name, window);
        let key = format!("{name}-1");
        let new = |session: Option<&str>, cwd: Option<String>| Command::TermOpen { session_id: session.map(s), cwd, title: None };
        let sub = r.dir.join("proj-a/sub");
        std::fs::create_dir_all(&sub).unwrap();

        let tab = open(&mut r, new(Some(&key), Some(s("sub"))));
        r.ok(Command::TermResize { tab: tab.clone(), cols: 100, rows: 20 });
        r.ok(typed(&tab, "printf '\\033[1;31mred-%s\\033[0m\\n' $((40+2))\r"));
        let seen = until(&mut r, &tab, "red-42");
        assert_eq!(seen.rows.as_ref().map(Vec::len), Some(20));
        assert!(seen.rows.iter().flatten().flatten().any(|x| x.text == "red-42" && x.bold && x.fg.is_some()), "the look goes with the text: {seen:?}");
        assert!(seen.running);

        let view = tabs(&mut r, &key);
        assert_eq!((view.len(), view[0].tab.as_str(), view[0].by_agent, view[0].running), (1, tab.as_str(), false, true));
        assert_eq!(Path::new(&view[0].cwd), sub.canonicalize().unwrap());
        let other = format!("{name}-2");
        assert!(tabs(&mut r, &other).is_empty(), "a tab is of its session");

        // The window draws the very same tabs.
        let k = key.clone();
        assert_eq!(r.host(move |h| { let sid = h.sessions.iter().find(|s| s.key == k).unwrap().id; h.terminals.lock().of[&sid].len() }), 1);

        r.refused(new(None, None), ErrorCode::BadRequest, Reason::SessionNotFound);
        r.refused(new(Some("nobody"), None), NOBODY.0, NOBODY.1);
        r.refused(new(Some(&key), Some(s("/"))), ErrorCode::Forbidden, Reason::OutsideSession);
        r.refused(new(Some(&key), Some(s(".."))), ErrorCode::Forbidden, Reason::OutsideSession);
        r.refused(new(Some(&key), Some(s("gone"))), ErrorCode::NotFound, Reason::FolderMissing);
        r.refused(Command::ListTermTabs { session_id: s("nobody") }, NOBODY.0, NOBODY.1);
        r.refused(Command::TermResize { tab: tab.clone(), cols: 0, rows: 20 }, ErrorCode::BadRequest, Reason::LimitInvalid);
        r.refused(Command::TermResize { tab: tab.clone(), cols: 100, rows: 9999 }, ErrorCode::BadRequest, Reason::LimitInvalid);

        r.ok(typed(&tab, "exit\r"));
        let end = Instant::now() + Duration::from_secs(20);
        while read(&mut r, &tab, None, None).running {
            assert!(Instant::now() < end, "the shell never ended");
        }
        r.refused(typed(&tab, "x"), ErrorCode::Conflict, Reason::TabEnded);
        r.ok(Command::TermClose { tab: tab.clone() });
        for gone in [typed(&tab, "x"), Command::TermResize { tab: tab.clone(), cols: 80, rows: 20 }, Command::TermClose { tab: tab.clone() }, Command::ReadTerm { tab: tab.clone(), since: None, wait_ms: None }] {
            r.refused(gone, ErrorCode::NotFound, Reason::TabNotFound);
        }
    }
}

#[cfg(unix)]
#[test]
fn a_screen_that_does_not_change_is_not_sent_again() {
    let mut r = rig("1105-idle", false);
    let tab = open(&mut r, Command::TermOpen { session_id: Some(s("1105-idle-1")), cwd: None, title: Some(s("quiet")) });
    // The shell's own start may still write.
    let mut at = read(&mut r, &tab, None, None).revision;
    let end = Instant::now() + Duration::from_secs(20);
    let same = loop {
        let t = read(&mut r, &tab, Some(at), Some(700));
        if t.rows.is_none() {
            break t;
        }
        assert!(Instant::now() < end, "the screen never settled");
        at = t.revision;
    };
    assert_eq!(same.revision, at);
}

#[test]
fn a_session_holds_only_so_many_tabs() {
    let r = rig("1105-many", false);
    let (terms, dir) = (r.host(|h| h.terminals.clone()), r.dir.join("proj-a"));
    let new = || moe_host::terminals::NewTab { cwd: &dir, title: s("t"), by_agent: false, rows: 5, cols: 20 };
    for _ in 0..moe_host::terminals::MAX_TABS {
        moe_host::terminals::open(&terms, 1, new()).unwrap();
    }
    assert!(matches!(moe_host::terminals::open(&terms, 1, new()), Err(moe_host::terminals::OpenError::TooMany)));
    // The shells go with their session.
    r.host(|h| h.delete_sessions(vec![1]));
    assert!(!terms.lock().of.contains_key(&1));
}

const TASKS: &str = "[[task]]\nname = \"greet\"\ncmd = \"echo hi ${args}\"\nqueue = \"test\"\n\n[[task]]\nname = \"ship\"\ncmd = \"echo ship\"\nqueue = \"deploy\"\n";

fn project_tasks(r: &mut Rig, project: &str) -> ProjectTasksReply {
    match r.ask(Command::ListProjectTasks { project: s(project) }) {
        Ok(Reply::ProjectTasks(t)) => t,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_tasks_of_a_project_are_read_and_written() {
    let mut r = rig("1105-toml", false);
    let dir = repo(&r);
    let project = r.path("proj-a");
    let set = |text: &str| Command::SetProjectTasks { project: project.clone(), text: s(text) };
    assert_eq!(project_tasks(&mut r, &project), ProjectTasksReply { tasks: vec![], text: String::new(), error: None });

    r.ok(set(TASKS));
    let got = project_tasks(&mut r, &project);
    assert_eq!(got.tasks.iter().map(|t| (t.name.as_str(), t.confirm)).collect::<Vec<_>>(), [("greet", false), ("ship", true)]);
    assert_eq!((got.text.as_str(), got.error), (TASKS, None));
    assert_eq!(git(&dir, &["status", "--porcelain"]), "", "committed: a change left there would hold every integrate");

    r.refused(set("[[task]]\nname = 3"), ErrorCode::BadRequest, Reason::TasksInvalid);
    std::fs::write(dir.join("a.txt"), "mine").unwrap();
    r.refused(set(""), ErrorCode::Conflict, Reason::CheckoutNotReady);
    git(&dir, &["checkout", "-q", "a.txt"]);
    r.host(|h| h.integrating = Some(1));
    r.refused(set(""), ErrorCode::Conflict, Reason::IntegrateBusy);
    assert_eq!(project_tasks(&mut r, &project).text, TASKS, "a refusal changes nothing");
    r.refused(Command::SetProjectTasks { project: s("/nowhere"), text: s("") }, ErrorCode::NotFound, Reason::ProjectNotFound);
    r.refused(Command::ListProjectTasks { project: s("/nowhere") }, ErrorCode::NotFound, Reason::ProjectNotFound);
    std::fs::write(dir.join(".moe/tasks.toml"), "[[task").unwrap();
    assert!(project_tasks(&mut r, &project).error.is_some());
}

/// The runner is the app's own binary, which a test has not: what is refused before it starts is told apart here.
#[test]
fn a_run_is_refused_with_its_reason_before_anything_starts() {
    let mut r = rig("1105-run", false);
    let dir = r.dir.join("proj-a");
    std::fs::create_dir_all(dir.join(".moe")).unwrap();
    std::fs::write(dir.join(".moe/tasks.toml"), TASKS).unwrap();
    // The session's own bypass is the agent's: it lets nothing more through here.
    r.host(|h| h.sessions[0].perm_mode = s("bypassPermissions"));
    let run = |key: &str, name: &str, args: &str| Command::RunTask { session_id: s(key), name: s(name), args: s(args), on: None, approved: false };
    r.refused(run("nobody", "greet", ""), NOBODY.0, NOBODY.1);
    r.refused(run("1105-run-1", "nothing", ""), ErrorCode::NotFound, Reason::TaskUnknown);
    r.refused(run("1105-run-1", "ship", ""), ErrorCode::Conflict, Reason::TaskNeedsApproval);
    r.refused(run("1105-run-1", "greet", "a; rm b"), ErrorCode::BadRequest, Reason::Refused);
    r.refused(run("1105-run-1", "greet", "a\nb"), ErrorCode::BadRequest, Reason::Refused);

    let ask = |mode: &str| run_task::Ask { name: s("ship"), args: s(""), cwd: dir.clone(), session: None, card: None, perm_mode: s(mode), on: None };
    assert!(run_task::prepare(&ask("default"), &[]).is_err());
    assert!(run_task::prepare(&ask(run_task::APPROVED), &[]).is_ok(), "the user's yes is enough");
}

#[cfg(unix)]
#[test]
fn a_task_opens_in_one_tab_that_goes_when_it_ends() {
    let mut r = rig("1105-tab", false);
    let dir = r.dir.join("proj-a");
    std::fs::create_dir_all(dir.join(".moe")).unwrap();
    std::fs::write(dir.join(".moe/tasks.toml"), TASKS).unwrap();
    let key = "1105-tab-1";
    let ask = run_task::Ask { name: s("greet"), args: s(""), cwd: dir, session: Some(s(key)), card: None, perm_mode: s("default"), on: None };
    let mut run = run_task::prepare(&ask, &[]).unwrap();
    run_task::write_record(&run).unwrap();
    run_task::adopt_from_disk(moe_db::now());

    let follow = |key: &str, task: &str| Command::OpenTaskTerminal { session_id: s(key), task: s(task) };
    r.refused(follow("nobody", &run.id), NOBODY.0, NOBODY.1);
    r.refused(follow(key, "nothing"), ErrorCode::NotFound, Reason::TaskNotFound);
    r.refused(follow("1105-tab-2", &run.id), ErrorCode::NotFound, Reason::TaskNotFound);
    let tab = open(&mut r, follow(key, &run.id));
    assert_eq!(open(&mut r, follow(key, &run.id)), tab, "one tab per task");
    let v = tabs(&mut r, key);
    assert_eq!((v.len(), v[0].task.as_deref(), v[0].by_agent), (1, Some(run.id.as_str()), true));

    let own = open(&mut r, Command::TermOpen { session_id: Some(s(key)), cwd: None, title: None });
    run.state = State::Done;
    run.ended = Some(moe_db::now());
    run_task::write_record(&run).unwrap();
    run_task::poll(moe_db::now());
    assert_eq!(tabs(&mut r, key).iter().map(|t| t.tab.clone()).collect::<Vec<_>>(), [own], "the task ended: its shell goes, the user's stays");
}
