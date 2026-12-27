//! Card MOE-1105: every command of the side panels through a real client of the hub, once done and once refused with its reason. The rig is
//! stage 2's. Who may send which command is the daemon's policy (`moe-daemon/tests/it/writes_634.rs`).

use std::path::Path;
use std::process::Command as Process;
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_core::tasks::record::State;
use moe_host::run_task;
use moe_proto::{Changes, Design, PluginColor, Command, ErrorCode, LineComment, MachineUse, OwnerKind, OwnerUse, ProjectTasksReply, Reason, Reply, TermScreen, TermTabView};

use crate::board_1125::{add, load, to_lane};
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

/// The terminals of the test run nobody's own shell: what they are given is not all valid in fish.
#[cfg(unix)]
fn plain_shell() {
    // SAFETY: nextest runs each test in its own process, and nothing else reads the environment yet.
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("SHELL", "/bin/sh");
    }
}

#[cfg(unix)]
#[test]
fn a_terminal_tab_opens_takes_keys_shows_its_screen_and_closes() {
    plain_shell();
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

fn changes(r: &mut Rig, key: &str) -> Changes {
    match r.ask(Command::GetChanges { session_id: s(key) }) {
        Ok(Reply::Changes(c)) => c,
        other => panic!("{other:?}"),
    }
}

#[test]
fn changes_are_seen_staged_and_committed() {
    for window in [true, false] {
        let name = if window { "1105-chg-w" } else { "1105-chg-d" };
        let mut r = rig(name, window);
        let key = format!("{name}-1");
        let id = || key.clone();
        r.refused(Command::GetChanges { session_id: id() }, ErrorCode::NotFound, Reason::NotARepository);
        let dir = repo(&r);
        git(&dir, &["checkout", "-q", "-b", "fix/parser"]);
        std::fs::write(dir.join("a.txt"), "one\nTWO\n").unwrap();
        std::fs::write(dir.join("não.txt"), "new\n").unwrap();

        let c = changes(&mut r, &key);
        assert_eq!((c.branch.as_str(), c.on_base, c.has_upstream, c.site), ("fix/parser", false, false, None));
        assert_eq!(c.files.iter().map(|f| (f.path.as_str(), f.added, f.removed, f.staged, f.untracked)).collect::<Vec<_>>(), [("a.txt", 1, 1, false, false), ("não.txt", 0, 0, false, true)]);

        for (path, line) in [("a.txt", "+TWO"), ("não.txt", "+new")] {
            match r.ask(Command::GetFileDiff { session_id: id(), path: s(path) }) {
                Ok(Reply::FileDiff(d)) => assert!(d.text.contains(line) && !d.truncated, "{path}: {}", d.text),
                other => panic!("{other:?}"),
            }
        }
        // Only what changed in this checkout has a name here.
        for path in ["../../secret", "/etc/hosts", ".git/config", "b.txt"] {
            r.refused(Command::GetFileDiff { session_id: id(), path: s(path) }, ErrorCode::NotFound, Reason::FileUnchanged);
            r.refused(Command::StageChanges { session_id: id(), paths: vec![s(path)], staged: true }, ErrorCode::NotFound, Reason::FileUnchanged);
        }

        let commit = |message: &str, confirm: Option<&str>| Command::CommitChanges { session_id: format!("{name}-1"), message: s(message), confirm: confirm.map(s) };
        r.refused(commit("m", None), ErrorCode::Conflict, Reason::NothingStaged);
        let stage = |paths: &[&str], staged| Command::StageChanges { session_id: format!("{name}-1"), paths: paths.iter().map(|p| s(p)).collect(), staged };
        r.ok(stage(&[], true));
        assert!(changes(&mut r, &key).files.iter().all(|f| f.staged));
        r.ok(stage(&["não.txt"], false));
        assert_eq!(changes(&mut r, &key).files.iter().map(|f| f.staged).collect::<Vec<_>>(), [true, false]);
        r.refused(commit("  ", None), ErrorCode::BadRequest, Reason::EmptyMessage);
        assert!(matches!(r.ask(commit("Shout", None)), Ok(Reply::Message(m)) if m.message.contains("Shout")));
        assert_eq!(git(&dir, &["log", "--format=%s"]), "Shout\nstart\n");
        assert_eq!(changes(&mut r, &key).files.len(), 1, "what was not staged stays");

        // On a base branch the yes is for that very branch.
        git(&dir, &["checkout", "-q", "main"]);
        r.ok(stage(&["não.txt"], true));
        assert!(changes(&mut r, &key).on_base);
        r.refused(commit("m", None), ErrorCode::Conflict, Reason::ConfirmBase);
        r.refused(commit("m", Some("develop")), ErrorCode::Conflict, Reason::ConfirmBase);
        r.host(|h| h.integrating = Some(1));
        r.refused(commit("m", Some("main")), ErrorCode::Conflict, Reason::IntegrateBusy);
        r.refused(stage(&[], false), ErrorCode::Conflict, Reason::IntegrateBusy);
        r.host(|h| h.integrating = None);
        assert_eq!(git(&dir, &["log", "--format=%s"]), "start\n", "a refusal commits nothing");
        std::fs::write(dir.join(".git/index.lock"), "").unwrap();
        r.refused(stage(&[], false), ErrorCode::Conflict, Reason::GitRefused);
        std::fs::remove_file(dir.join(".git/index.lock")).unwrap();
        assert!(matches!(r.ask(commit("m", Some("main"))), Ok(Reply::Message(_))));

        for cmd in [Command::GetChanges { session_id: s("nobody") }, Command::GetFileDiff { session_id: s("nobody"), path: s("a.txt") }, Command::StageChanges { session_id: s("nobody"), paths: vec![], staged: true }, Command::CommitChanges { session_id: s("nobody"), message: s("m"), confirm: None }, Command::PushChanges { session_id: s("nobody") }, Command::GetPullRequestPage { session_id: s("nobody") }, Command::GetBlastRadius { session_id: s("nobody") }] {
            r.refused(cmd, NOBODY.0, NOBODY.1);
        }
    }
}

#[test]
fn a_branch_is_pushed_and_gets_the_page_of_its_pull_request() {
    let mut r = rig("1105-push", false);
    let dir = repo(&r);
    let push = || Command::PushChanges { session_id: s("1105-push-1") };
    let page = || Command::GetPullRequestPage { session_id: s("1105-push-1") };
    git(&dir, &["checkout", "-q", "-b", "fix/parser"]);
    r.refused(push(), ErrorCode::Conflict, Reason::GitRefused);
    r.refused(page(), ErrorCode::NotAvailable, Reason::SiteUnknown);
    let far = r.dir.join("far.git");
    git(&r.dir, &["init", "-q", "--bare", far.to_str().unwrap()]);
    git(&dir, &["remote", "add", "origin", "https://user:token@github.com/owner/repo.git"]);
    r.refused(page(), ErrorCode::Conflict, Reason::NotPushed);
    git(&dir, &["remote", "set-url", "--push", "origin", far.to_str().unwrap()]);
    assert!(matches!(r.ask(push()), Ok(Reply::Message(_))));
    assert_eq!(git(&far, &["log", "--format=%s", "fix/parser"]), "start\n");
    let c = changes(&mut r, "1105-push-1");
    assert_eq!((c.has_upstream, c.site.as_deref()), (true, Some("github")));
    match r.ask(page()) {
        Ok(Reply::PullRequestPage(p)) => assert!(p.url.starts_with("https://github.com/owner/repo/compare/") && p.url.ends_with("fix/parser?expand=1"), "{}", p.url),
        other => panic!("{other:?}"),
    }
    git(&dir, &["checkout", "-q", "--detach"]);
    r.refused(push(), ErrorCode::Conflict, Reason::NoBranch);
    r.refused(page(), ErrorCode::Conflict, Reason::NoBranch);
}

#[test]
fn a_review_goes_to_the_agent_and_the_blast_radius_has_a_switch() {
    let mut r = rig("1105-rev", false);
    let dir = repo(&r);
    r.host(|h| h.sleeps.put(&moe_core::sleep::key("claude", None), i64::MAX / 2));
    let note = |comment: &str| LineComment { path: s("a.txt"), line: 2, removed: true, text: s("two"), comment: s(comment) };
    let review = |key: &str, comments| Command::ReviewChanges { session_id: s(key), comments };
    r.refused(review("nobody", vec![note("why?")]), NOBODY.0, NOBODY.1);
    r.refused(review("1105-rev-1", vec![]), ErrorCode::BadRequest, Reason::EmptyMessage);
    r.refused(review("1105-rev-1", vec![note(" ")]), ErrorCode::BadRequest, Reason::EmptyMessage);
    assert!(matches!(r.ask(review("1105-rev-1", vec![note("why?")])), Ok(Reply::Delivered(_))));
    // The agent sleeps, so the message waits in the queue.
    match r.ask(Command::GetComposer { session_id: s("1105-rev-1") }) {
        Ok(Reply::Composer(c)) => assert!(c.queued[0].text.contains("a.txt:2 (removed line, old-file number)\n```\ntwo\n```\nwhy?"), "{}", c.queued[0].text),
        other => panic!("{other:?}"),
    }

    std::fs::write(dir.join("a.rs"), "pub fn parse_it() {}\n").unwrap();
    let blast = || Command::GetBlastRadius { session_id: s("1105-rev-1") };
    match r.ask(blast()) {
        Ok(Reply::BlastRadius(b)) => assert_eq!(b.nodes.iter().map(|n| (n.path.as_str(), n.symbols.clone())).collect::<Vec<_>>(), [("a.rs", vec![s("parse_it")])]),
        other => panic!("{other:?}"),
    }
    r.ok(Command::SetBlastRadius { on: false });
    r.refused(blast(), ErrorCode::NotAvailable, Reason::BlastOff);
    assert!(!changes(&mut r, "1105-rev-1").blast_radius);
    r.ok(Command::SetBlastRadius { on: true });
}

fn machine(r: &mut Rig) -> MachineUse {
    match r.ask(Command::GetMachineUse) {
        Ok(Reply::MachineUse(m)) => m,
        other => panic!("{other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn a_process_is_ended_only_below_its_owner() {
    plain_shell();
    let mut r = rig("1105-proc", false);
    let tab = open(&mut r, Command::TermOpen { session_id: Some(s("1105-proc-1")), cwd: None, title: None });
    // The name of a process is read once, so one seen between its fork and its exec keeps the shell's: the list is asked for after that.
    r.ok(typed(&tab, "sleep 987 & until ps -o comm= -p $! | grep -q sleep; do :; done; echo up-$((40+2))\r"));
    until(&mut r, &tab, "up-42");
    let end = Instant::now() + Duration::from_secs(20);
    let shell: OwnerUse = loop {
        let found = machine(&mut r).owners.into_iter().find(|o| o.kind == OwnerKind::Terminal && o.tab.as_deref() == Some(tab.as_str()));
        if let Some(o) = found.as_ref().filter(|o| o.processes.iter().any(|p| p.name == "sleep")) {
            break o.clone();
        }
        assert!(Instant::now() < end, "the tab's processes never showed: {found:?}");
    };
    assert_eq!(shell.session_id.as_deref(), Some("1105-proc-1"));
    let root = &shell.processes[0];
    let sleep = shell.processes.iter().find(|p| p.name == "sleep").unwrap();
    assert_eq!((root.can_end, sleep.can_end), (false, true));

    let ask = |pid, name: &str| Command::EndProcess { pid, name: s(name) };
    r.refused(ask(root.pid, &root.name), ErrorCode::Forbidden, Reason::ProcessNotOurs);
    r.refused(ask(sleep.pid, "another"), ErrorCode::NotFound, Reason::ProcessGone);
    // A program of this computer that is not Moe's.
    r.refused(ask(1, "launchd"), ErrorCode::NotFound, Reason::ProcessGone);
    match r.ask(ask(sleep.pid, "sleep")) {
        Ok(Reply::ProcessEnded(e)) => assert_eq!((e.ended, e.of), (1, 1)),
        other => panic!("{other:?}"),
    }
    r.ok(typed(&tab, "echo still-$((40+2))\r"));
    until(&mut r, &tab, "still-42");
    r.ok(Command::TermClose { tab });
}

#[test]
fn a_checkout_goes_only_when_its_card_is_done_and_nothing_is_unsaved() {
    let mut r = rig("1105-tree", false);
    let dir = repo(&r);
    let p = r.path("proj-a");
    let (card, bare) = (add(&p, "a"), add(&p, "b"));
    let tree = r.dir.join("tree");
    git(&dir, &["worktree", "add", "-q", "-b", "moe/a", tree.to_str().unwrap()]);
    let t = tree.clone();
    r.host(move |h| {
        let s = h.sessions.iter_mut().find(|s| s.key == "1105-tree-1").unwrap();
        (s.worktree, s.card_id) = (Some(t), Some(card));
    });
    load(&r, &p);
    let remove = |card| Command::RemoveWorktree { card };
    r.refused(remove(9_999_999), ErrorCode::NotFound, Reason::CardNotFound);
    r.refused(remove(bare), ErrorCode::NotFound, Reason::WorktreeMissing);
    r.refused(remove(card), ErrorCode::Conflict, Reason::CardNotDone);
    to_lane(card, "done");
    load(&r, &p);
    let seen = machine(&mut r).worktrees;
    assert_eq!((seen.len(), seen[0].card, seen[0].done), (1, card, true));

    // An edit and a file git does not know: both are work nobody saved.
    for f in ["a.txt", "new.txt"] {
        std::fs::write(tree.join(f), "work\n").unwrap();
        r.refused(remove(card), ErrorCode::Conflict, Reason::WorktreeDirty);
        assert_eq!(std::fs::read_to_string(tree.join(f)).unwrap(), "work\n");
        git(&tree, &["add", "-A"]);
        git(&tree, &["commit", "-q", "-m", f]);
    }
    std::fs::create_dir_all(dir.join("target/debug")).unwrap();
    std::fs::write(dir.join("target/CACHEDIR.TAG"), "x").unwrap();
    match r.ask(Command::MeasureDisk) {
        Ok(Reply::DiskSizes(d)) => assert!(d.worktrees.len() == 1 && d.worktrees[0].card == card && d.worktrees[0].bytes > 0, "{d:?}"),
        other => panic!("{other:?}"),
    }
    r.ok(remove(card));
    assert!(!tree.exists());
    assert!(git(&dir, &["log", "--format=%s", "moe/a"]).contains("new.txt"), "the branch keeps the work");
    r.refused(remove(card), ErrorCode::NotFound, Reason::WorktreeMissing);
}

/// A `FigCraft` that answers like the app's control socket: one document, "3", with one comment. `dir` is its control folder.
fn figcraft(dir: &Path, big: bool) -> std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>> {
    use std::io::{BufRead as _, Write as _};
    std::fs::create_dir_all(dir).unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::fs::write(dir.join(format!("{port}.token")), "t").unwrap();
    std::fs::write(dir.join(format!("{port}.pid")), std::process::id().to_string()).unwrap();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let log = asked.clone();
    std::thread::Builder::new()
        .name("fake-figcraft".into())
        .spawn(move || {
            for c in l.incoming().map_while(Result::ok) {
                let log = log.clone();
                std::thread::Builder::new()
                    .name("fake-figcraft-conn".into())
                    .spawn(move || {
                        let mut w = c.try_clone().unwrap();
                        for line in std::io::BufReader::new(c).lines().map_while(Result::ok) {
                            let v: serde_json::Value = serde_json::from_str(&line).unwrap();
                            let p = &v["params"];
                            let result = match (v["method"].as_str().unwrap(), p["command"].as_str().unwrap_or_default()) {
                                (_, "doc.list") => serde_json::json!([{"id": 3, "name": "App", "path": "/work/app.figcraft", "active": true}]),
                                ("document.inspect", _) => serde_json::json!({"currentPage": 1, "pages": [{"id": 1, "name": "Screens", "children": [{"id": 12, "name": "Home", "width": 390, "height": 844}]}]}),
                                (_, "comment.list") => serde_json::json!({"comments": [{"id": 5, "text": "Bigger", "author": "Ana", "created": 7, "frame": 12, "x": 1.5, "y": 2, "replies": []}]}),
                                ("ui.render", _) => {
                                    // As big as the scale asks for, when `big`.
                                    let side = p["scale"].as_f64().unwrap() * 1000.;
                                    let n = if big { (side * side * 4.) as usize } else { 8 };
                                    serde_json::json!({"data": base64::engine::general_purpose::STANDARD.encode(vec![7u8; n])})
                                }
                                ("node.get", _) => serde_json::json!({"id": 12, "name": "Home", "type": "FRAME", "width": 390, "height": 844, "absoluteBounds": {"x": 0, "y": 0, "width": 390, "height": 844}}),
                                _ => serde_json::Value::Null,
                            };
                            let id = v["id"].clone();
                            log.lock().unwrap().push(v);
                            writeln!(w, "{}", serde_json::json!({"id": id, "ok": true, "result": result})).unwrap();
                        }
                    })
                    .unwrap();
            }
        })
        .unwrap();
    asked
}

fn control_dir(dir: &Path) {
    // SAFETY: nextest runs each test in its own process, and nothing else reads the environment yet.
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("FIGCRAFT_CONTROL_DIR", dir);
    }
}

fn design(r: &mut Rig, project: &str, doc: Option<&str>) -> Design {
    match r.ask(Command::GetDesign { project: s(project), doc: doc.map(s) }) {
        Ok(Reply::Design(d)) => d,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_design_is_seen_compared_and_commented() {
    let dir = moe_tmp::TempPath::new("moe-1105-fig", "");
    control_dir(&dir);
    let mut r = rig("1105-fig", false);
    let p = r.path("proj-a");
    let doc = || s("3");
    r.refused(Command::GetDesign { project: p.clone(), doc: None }, ErrorCode::NotAvailable, Reason::DesignUnavailable);
    let asked = figcraft(&dir, true);
    let d = design(&mut r, &p, None);
    assert_eq!((d.doc.as_str(), d.live, d.pages[0].frames[0].id, d.comments[0].at), ("3", true, 12, Some((1.5, 2.))));
    // A card's link names the document by its file.
    assert_eq!(design(&mut r, &p, Some("/work/app.figcraft")).doc, "3");

    let size = |r: &mut Rig, scale| match r.ask(Command::RenderDesign { project: p.clone(), doc: s("3"), frame: 12, scale }) {
        Ok(Reply::DesignImage(i)) => (i.data.len(), i.scale),
        other => panic!("{other:?}"),
    };
    assert_eq!(size(&mut r, 0.1).1, 0.1);
    let (len, scale) = size(&mut r, 2.);
    assert!(len < 1024 * 1024 && scale < 2., "a large picture is made smaller to fit in a frame: {len} at {scale}");

    match r.ask(Command::GetDesignLayers { project: p.clone(), doc: doc(), frame: 12 }) {
        Ok(Reply::DesignLayers(l)) => assert_eq!((l.layers.len(), l.layers[0].kind.as_str(), l.truncated), (1, "FRAME", false)),
        other => panic!("{other:?}"),
    }
    match r.ask(Command::PickDesignLayer { project: p.clone(), doc: doc(), layer: 12 }) {
        Ok(Reply::Message(m)) => assert!(m.message.contains("390×844"), "{}", m.message),
        other => panic!("{other:?}"),
    }
    let reply = |text: &str| Command::ReplyDesignComment { project: p.clone(), doc: s("3"), comment: 5, text: s(text) };
    let add = |text: &str| Command::AddDesignComment { project: p.clone(), doc: s("3"), page: 1, frame: 12, x: 4., y: 5., text: s(text) };
    for cmd in [reply("ok"), add("here"), Command::ResolveDesignComment { project: p.clone(), doc: doc(), comment: 5, resolved: true }] {
        assert!(matches!(r.ask(cmd), Ok(Reply::DesignComments(c)) if c.comments.len() == 1));
    }
    r.ok(Command::PreviewDesign { project: p.clone(), doc: doc() });
    let sent: Vec<(String, serde_json::Value)> = asked.lock().unwrap().iter().filter_map(|v| Some((v["params"]["command"].as_str()?.to_string(), v["params"].clone()))).collect();
    let got = |c: &str| sent.iter().find(|(n, _)| n == c).unwrap_or_else(|| panic!("no {c}")).1.clone();
    assert_eq!(got("comment.reply")["params"], serde_json::json!({"id": 5, "text": "ok"}));
    assert!(got("comment.reply").get("agent").is_none(), "the user's own words are not signed by an agent");
    assert_eq!(got("comment.resolve")["params"]["resolved"], true);
    assert_eq!(got("comment.add")["params"]["anchor"], 12);
    got("select.set");
    got("proto.preview");

    r.refused(reply("  "), ErrorCode::BadRequest, Reason::EmptyMessage);
    r.refused(add(""), ErrorCode::BadRequest, Reason::EmptyMessage);
    // A path of the client's own never reaches the app.
    let before = asked.lock().unwrap().len();
    let other = || s("/etc/passwd");
    for cmd in [
        Command::GetDesign { project: p.clone(), doc: Some(other()) },
        Command::RenderDesign { project: p.clone(), doc: other(), frame: 1, scale: 1. },
        Command::GetDesignLayers { project: p.clone(), doc: other(), frame: 1 },
        Command::PickDesignLayer { project: p.clone(), doc: other(), layer: 1 },
        Command::AddDesignComment { project: p.clone(), doc: other(), page: 1, frame: 1, x: 0., y: 0., text: s("t") },
        Command::ReplyDesignComment { project: p.clone(), doc: other(), comment: 1, text: s("t") },
        Command::ResolveDesignComment { project: p.clone(), doc: other(), comment: 1, resolved: true },
        Command::PreviewDesign { project: p.clone(), doc: other() },
    ] {
        r.refused(cmd, ErrorCode::NotFound, Reason::DocumentNotFound);
    }
    assert!(asked.lock().unwrap()[before..].iter().all(|v| v["params"]["command"] == "doc.list"), "only the list of documents was asked");
    r.refused(Command::GetDesign { project: s("/nobody"), doc: None }, ErrorCode::NotFound, Reason::ProjectNotFound);
}

#[test]
fn what_plugins_draw_is_read_and_only_that_can_be_pressed() {
    use moe_plugins::wit_ui as wit;
    let mut r = rig("1105-plug", false);
    let key = s("1105-plug-1");
    let button = |action: &str, disabled| wit::ViewButton { label: s("Go"), action: s(action), style: wit::ButtonStyle::Danger, icon: None, disabled };
    let view = wit::View {
        title: s("Deploys"),
        subtitle: None,
        icon: None,
        badge: Some(wit::Badge { text: s("live"), color: wit::Color::Green }),
        header_actions: vec![button("refresh", false), button("off", true)],
        sections: vec![wit::Section { title: None, meta: None, blocks: vec![wit::Block::Code(wit::CodeBlock { title: None, text: "é".repeat(400_000) }), wit::Block::Text(s("after"))] }],
    };
    let band = wit::Band { chips: vec![wit::Chip { label: s("Lite"), on: true, action: s("lite") }], buttons: vec![], metrics: vec![wit::Metric { label: s("cost"), value: s("1"), sub: None }], notice: None };
    let k = key.clone();
    r.host(move |h| {
        // The search for plugins, which finds none, ends by writing the list.
        assert!(h.plugins.wait_ready(Duration::from_secs(60)));
        {
            let mut sh = h.plugins.shared.lock().unwrap();
            sh.bands.insert((s("deploys"), s("b")), band);
            for x in &h.sessions {
                let only = wit::Band { chips: vec![wit::Chip { label: x.key.clone(), on: true, action: format!("of-{}", x.key) }], buttons: vec![], metrics: vec![], notice: None };
                sh.bands.insert((s("deploys"), format!("session:{}", x.id)), only);
            }
            sh.views.insert((s("deploys"), s("v")), view);
            sh.plugins.push(moe_plugins::Manifest { name: s("deploys"), version: s("1.0.0"), description: String::new(), permissions: vec![s("ui")], every: 0, api: None, icon: None, builtin: true, dir: None, enabled: true, error: None });
        }
        let x = h.sessions.iter_mut().find(|x| x.key == k).unwrap();
        x.t.above_prompt = Some(std::sync::Arc::new(serde_json::json!({"type": "Box", "children": [{"type": "Button", "press": {"plugin": "stats", "handle": 7}}]})));
    });
    match r.ask(Command::GetPluginUi { session_id: Some(key.clone()) }) {
        Ok(Reply::PluginUi(u)) => {
            assert_eq!((u.bands[0].chips[0].action.as_str(), u.bands[0].metrics[0].label.as_str(), u.views[0].title.as_str()), ("lite", "cost", "Deploys"));
            // The one of this conversation is here, and the one of another is not.
            assert_eq!(u.bands[1..].iter().map(|b| b.chips[0].label.as_str()).collect::<Vec<_>>(), [key.as_str()]);
            let tree: serde_json::Value = serde_json::from_str(&u.agent_band.unwrap()).unwrap();
            assert_eq!(tree["children"][0]["press"]["handle"], 7);
        }
        other => panic!("{other:?}"),
    }
    match r.ask(Command::GetPluginView { plugin: s("deploys"), id: s("v") }) {
        Ok(Reply::PluginView(v)) => {
            assert_eq!(v.info.badge.as_ref().unwrap().color, PluginColor::Green);
            assert!(v.truncated && serde_json::to_string(&v).unwrap().len() < 1024 * 1024, "a long log still fits in a frame");
        }
        other => panic!("{other:?}"),
    }
    let act = |plugin: &str, action: &str| Command::RunPluginAction { session_id: Some(s("1105-plug-1")), plugin: s(plugin), action: s(action) };
    r.refused(act("deploys", "delete-everything"), ErrorCode::Conflict, Reason::PluginActionGone);
    r.refused(act("deploys", "off"), ErrorCode::Conflict, Reason::PluginActionGone);
    r.refused(act("deploys", "of-1105-plug-2"), ErrorCode::Conflict, Reason::PluginActionGone);
    let (id, told) = r.host(|h| (h.sessions.iter().find(|x| x.key == "1105-plug-1").unwrap().id, h.plugin_focus));
    assert_eq!(told, Some(id), "the plugins were told what is open");
    r.refused(act("nobody", "lite"), ErrorCode::NotAvailable, Reason::PluginStopped);
    // On the screen, but its worker is not there: the press says so instead of nothing.
    r.refused(act("deploys", "lite"), ErrorCode::NotAvailable, Reason::PluginStopped);
    r.refused(Command::GetPluginView { plugin: s("deploys"), id: s("x") }, ErrorCode::NotFound, Reason::ViewNotFound);
    r.refused(Command::GetPluginUi { session_id: Some(s("nobody")) }, NOBODY.0, NOBODY.1);
    let press = |key: &str, handle| Command::PressAgentBand { session_id: s(key), plugin: s("stats"), handle };
    r.refused(press("nobody", 7), NOBODY.0, NOBODY.1);
    r.refused(press(&key, 8), ErrorCode::Conflict, Reason::PluginActionGone);
    r.refused(press(&key, 7), ErrorCode::Conflict, Reason::AgentStopped);
}

#[test]
fn the_side_chat_is_one_quiet_session_beside_the_main_one() {
    let mut r = rig("1105-side", false);
    r.host(|h| {
        h.sleeps.put(&moe_core::sleep::key("claude", None), i64::MAX / 2);
        h.sessions.iter_mut().find(|x| x.key == "1105-side-1").unwrap().t.push_user("the main question".into(), vec![]);
    });
    let get = |key: &str| Command::GetSideChat { session_id: s(key) };
    let send = |key: &str, m: &str| Command::SendSideChat { session_id: s(key), message: s(m) };
    let side = |r: &mut Rig, cmd| match r.ask(cmd) {
        Ok(Reply::SideChat(c)) => c.session_id,
        other => panic!("{other:?}"),
    };
    assert_eq!(side(&mut r, get("1105-side-1")), None);
    r.refused(send("1105-side-1", " "), ErrorCode::BadRequest, Reason::EmptyMessage);
    r.refused(send("nobody", "hi"), NOBODY.0, NOBODY.1);
    r.refused(get("nobody"), NOBODY.0, NOBODY.1);
    let key = side(&mut r, send("1105-side-1", "what is this?")).unwrap();
    assert_eq!(side(&mut r, get("1105-side-1")).as_deref(), Some(key.as_str()));
    let k = key.clone();
    let (role, title, mode, parent) = r.host(move |h| {
        let main = h.sessions.iter().find(|x| x.key == "1105-side-1").unwrap().id;
        let x = h.sessions.iter().find(|x| x.key == k).unwrap();
        (x.role.clone(), x.title.clone(), x.perm_mode.clone(), x.parent == Some(main))
    });
    assert!(role == "side" && title.starts_with('↳') && parent && !matches!(mode.as_str(), "auto" | "bypassPermissions"), "{role} {title} {mode}");
    assert_eq!(side(&mut r, send("1105-side-1", "and this?")).as_deref(), Some(key.as_str()), "the second message goes to the same one");
    let k = key.clone();
    r.host(move |h| h.sessions.iter_mut().find(|x| x.key == k).unwrap().running = true);
    r.refused(send("1105-side-1", "more"), ErrorCode::Conflict, Reason::SideChatBusy);
}
